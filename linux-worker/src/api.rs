use crate::{
    media, monitor,
    store::{self, Store},
};
use anyhow::Context;
use axum::{
    Json,
    body::{Body, HttpBody},
    extract::State,
    http::{HeaderMap, HeaderValue, Method, Request, StatusCode, header},
    response::{IntoResponse, Response},
};
use chutey_linux::PROTOCOL;
use http_body_util::BodyExt;
use percent_encoding::percent_decode_str;
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{io::AsyncWriteExt, sync::Semaphore};
use uuid::Uuid;

const THUMB_MAX: u64 = 256 * 1024;

pub struct Api {
    pub store: Arc<Store>,
    pub port: u16,
    pub origin: String,
    pub max_upload: u64,
    pub transfers: Semaphore,
    pub metadata: Arc<Semaphore>,
    pub reserved: Mutex<u64>,
    pub nonce: String,
    pub counts: Arc<monitor::Operations>,
}

struct Reservation<'a>(&'a Mutex<u64>, u64);

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap() -= self.1;
    }
}

#[derive(Clone, Copy)]
struct Error(StatusCode, &'static str);

type ApiResult<T> = Result<T, Error>;
const INTERNAL: Error = Error(
    StatusCode::INTERNAL_SERVER_ERROR,
    "storage operation failed",
);
const BAD: Error = Error(StatusCode::BAD_REQUEST, "invalid request");
const FORBIDDEN: Error = Error(StatusCode::FORBIDDEN, "extension origin required");
const NOT_FOUND: Error = Error(StatusCode::NOT_FOUND, "not found");
const NO_SPACE: Error = Error(StatusCode::INSUFFICIENT_STORAGE, "storage reserve reached");
const BUSY: Error = Error(StatusCode::SERVICE_UNAVAILABLE, "transfer capacity reached");

fn storage_error(error: anyhow::Error) -> Error {
    store::log_storage_error("api_storage", &error);
    let (errno, sqlite_code) = store::storage_error_codes(&error);
    if error.is::<store::ReserveReached>()
        || errno == Some(rustix::io::Errno::NOSPC.raw_os_error())
        || errno == Some(rustix::io::Errno::DQUOT.raw_os_error())
        || sqlite_code.is_some_and(|code| code & 0xff == rusqlite::ffi::SQLITE_FULL)
    {
        NO_SPACE
    } else {
        INTERNAL
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| INTERNAL)?
        .map_err(storage_error)
}

fn json_response(status: StatusCode, json: impl serde::Serialize) -> Response {
    let mut response = (status, Json(json)).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
}

fn with_permit(response: Response, permit: tokio::sync::OwnedSemaphorePermit) -> Response {
    use futures_util::StreamExt;
    let (mut parts, body) = response.into_parts();
    if let Some(length) = body.size_hint().exact() {
        parts.headers.insert(
            header::CONTENT_LENGTH,
            HeaderValue::from_str(&length.to_string()).unwrap(),
        );
    }
    let stream = futures_util::stream::unfold(
        (body.into_data_stream(), permit),
        |(mut body, permit)| async move { body.next().await.map(|chunk| (chunk, (body, permit))) },
    );
    Response::from_parts(parts, Body::from_stream(stream))
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> ApiResult<Option<&'a str>> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BAD);
    }
    first
        .map(|value| value.to_str().map_err(|_| BAD))
        .transpose()
}

fn decode(value: &str) -> ApiResult<String> {
    for (index, byte) in value.bytes().enumerate() {
        if byte == b'%'
            && !value
                .as_bytes()
                .get(index + 1..index + 3)
                .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
        {
            return Err(BAD);
        }
    }
    percent_decode_str(value)
        .decode_utf8()
        .map(|s| s.into_owned())
        .map_err(|_| BAD)
}

fn upload_field(headers: &HeaderMap, key: &str, fallback: &str, limit: usize) -> ApiResult<String> {
    let value = decode(header_text(headers, key)?.unwrap_or(fallback))?;
    if value.len() > limit || value.chars().any(char::is_control) {
        return Err(BAD);
    }
    Ok(value)
}

fn target(path: &str, prefix: &str) -> ApiResult<String> {
    let id = decode(path.strip_prefix(prefix).ok_or(NOT_FOUND)?)?;
    store::valid_id(&id).then_some(id).ok_or(BAD)
}

fn web_origin(origin: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(origin) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https") && url.origin().ascii_serialization() == origin
}

pub async fn handle(State(api): State<Arc<Api>>, req: Request<Body>) -> Response {
    let correlation = Uuid::new_v4().simple().to_string();
    let origin = header_text(req.headers(), "origin")
        .ok()
        .flatten()
        .map(str::to_owned);
    let public = req.uri().path().starts_with("/api/files/")
        && (matches!(*req.method(), Method::GET | Method::HEAD)
            || req.method() == Method::OPTIONS
                && req
                    .headers()
                    .get("access-control-request-method")
                    .is_some_and(|v| v == "GET" || v == "HEAD"));
    let host_ok = valid_host(&api, &req);
    let count = req.uri().path() != "/health" && req.method() != Method::OPTIONS;
    let mut response = match dispatch(&api, req, host_ok).await {
        Ok(response) => response,
        Err(Error(status, message)) => {
            if status.is_server_error() && status != BUSY.0 {
                eprintln!(
                    "level=error request_id={correlation} status={} error={message:?}",
                    status.as_u16()
                );
            }
            json_response(status, json!({"error": message}))
        }
    };
    if count {
        let counter = if response.status().is_success() {
            &api.counts.successful
        } else {
            &api.counts.failed
        };
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    let headers = response.headers_mut();
    headers.insert(
        "x-chute-request-id",
        HeaderValue::from_str(&correlation).unwrap(),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) =
        origin.filter(|origin| host_ok && (origin == &api.origin || public && web_origin(origin)))
    {
        if let Ok(value) = HeaderValue::from_str(&origin) {
            headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
        }
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static(if public {
                "GET, HEAD, OPTIONS"
            } else {
                "GET, HEAD, DELETE, POST, OPTIONS"
            }),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static(if public {
                "Range, If-Range"
            } else {
                "Content-Type, X-Chute-Filename, X-Chute-Mime, X-Chute-Source, Range, If-Range"
            }),
        );
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("Content-Range, Accept-Ranges, ETag, X-Chute-Request-Id"),
        );
    }
    response
}

fn valid_host(api: &Api, req: &Request<Body>) -> bool {
    let Ok(Some(host)) = header_text(req.headers(), "host") else {
        return false;
    };
    req.uri().authority().is_none()
        && (host == format!("127.0.0.1:{}", api.port) || host == format!("localhost:{}", api.port))
}

async fn dispatch(api: &Api, req: Request<Body>, host_ok: bool) -> ApiResult<Response> {
    if !host_ok {
        return Err(Error(StatusCode::MISDIRECTED_REQUEST, "unexpected Host"));
    }
    let (parts, body) = req.into_parts();
    let method = parts.method;
    let path = parts.uri.path();
    let headers = parts.headers;
    header_text(&headers, "range")?;
    header_text(&headers, "if-range")?;
    let origin = header_text(&headers, "origin")?;
    let authorized = origin == Some(api.origin.as_str());
    let read = matches!(method, Method::GET | Method::HEAD);
    let original = path.starts_with("/api/files/");
    let thumbnail = path.starts_with("/api/thumbnails/");
    if read && path == "/health" {
        let mut res = json_response(StatusCode::OK, json!({"ok": true, "service": "chute"}));
        res.headers_mut()
            .insert("x-chute-protocol", HeaderValue::from_static(PROTOCOL));
        if let Some(challenge) = header_text(&headers, "x-chute-readiness-challenge")?
            && store::valid_id(challenge)
        {
            res.headers_mut().insert(
                "x-chute-readiness-proof",
                HeaderValue::from_str(&readiness_proof(&api.nonce, challenge)).unwrap(),
            );
            res.headers_mut().insert(
                "x-chute-pid",
                HeaderValue::from_str(&std::process::id().to_string()).unwrap(),
            );
        }
        return Ok(res);
    }
    if method == Method::OPTIONS {
        let requested = header_text(&headers, "access-control-request-method")?;
        let public =
            original && matches!(requested, Some("GET" | "HEAD")) && origin.is_some_and(web_origin);
        if !authorized && !public {
            return Err(FORBIDDEN);
        }
        if !matches!(requested, None | Some("GET" | "HEAD" | "POST" | "DELETE")) {
            return Err(BAD);
        }
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    // The Windows companion served these reads without Origin. Fetch Metadata
    // is neither an extension identity nor a prerequisite for this client.
    let originless_read = origin.is_none()
        && ((method == Method::GET && matches!(path, "/api/files" | "/api/history"))
            || read && thumbnail);
    if !(authorized || read && original || originless_read) {
        return Err(FORBIDDEN);
    }
    let store = api.store.clone();
    if read && (original || thumbnail) {
        let id = target(
            path,
            if original {
                "/api/files/"
            } else {
                "/api/thumbnails/"
            },
        )?;
        let wanted = id.clone();
        let counts = api.counts.clone();
        let found = blocking(move || {
            let Some(item) = store.get(&wanted)? else {
                return Ok(None);
            };
            let file_path = if thumbnail {
                store.thumbs.join(format!("{wanted}.webp"))
            } else {
                store.files.join(&wanted)
            };
            let file = match store::safe_file(&file_path) {
                Ok(file) => file,
                Err(e)
                    if thumbnail
                        && e.downcast_ref::<rustix::io::Errno>()
                            == Some(&rustix::io::Errno::NOENT) =>
                {
                    return Ok(None);
                }
                Err(e) => {
                    if !thumbnail {
                        counts
                            .integrity
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    return Err(e);
                }
            };
            let size = file.metadata()?.len();
            if !thumbnail && size != item.size {
                counts
                    .integrity
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                anyhow::bail!("original size mismatch");
            }
            Ok(Some((item, file, size)))
        })
        .await?;
        let (item, file, size) = found.ok_or(if thumbnail {
            Error(StatusCode::NOT_FOUND, "thumbnail not found")
        } else {
            NOT_FOUND
        })?;
        return media::response(
            file,
            size,
            if thumbnail { "image/webp" } else { &item.mime },
            original.then_some(item.name.as_str()),
            &method,
            &headers,
            original.then(|| format!("\"{id}\"")).as_deref(),
        )
        .await
        .map_err(storage_error);
    }
    let value = match (method, path) {
        (Method::GET, "/api/files") => {
            let permit = api.metadata.clone().try_acquire_owned().map_err(|_| BUSY)?;
            let response = blocking(move || {
                #[derive(serde::Serialize)]
                struct Files {
                    files: Vec<store::Item>,
                }
                Ok(json_response(
                    StatusCode::OK,
                    Files {
                        files: store.list()?,
                    },
                ))
            })
            .await?;
            return Ok(with_permit(response, permit));
        }
        (Method::GET, "/api/history") => {
            let permit = api.metadata.clone().try_acquire_owned().map_err(|_| BUSY)?;
            let mut days = parts
                .uri
                .query()
                .unwrap_or("")
                .split('&')
                .filter_map(|field| field.strip_prefix("date="));
            let date = days
                .next()
                .filter(|value| !value.is_empty())
                .map(decode)
                .transpose()?;
            if days.next().is_some()
                || date
                    .as_deref()
                    .is_some_and(|value| !store::valid_date(value))
            {
                return Err(BAD);
            }
            let response =
                blocking(move || Ok(json_response(StatusCode::OK, store.history(date)?))).await?;
            return Ok(with_permit(response, permit));
        }
        (Method::POST, "/api/clear") => json!({"removed": blocking(move || store.clear()).await?}),
        (Method::DELETE, _) if original => {
            let id = target(path, "/api/files/")?;
            let removed = blocking(move || store.remove(&id)).await?;
            return Ok(json_response(
                if removed {
                    StatusCode::OK
                } else {
                    StatusCode::NOT_FOUND
                },
                json!({"removed": removed}),
            ));
        }
        (Method::POST, _) if path.starts_with("/api/recall/") => {
            let id = target(path, "/api/recall/")?;
            let item = blocking(move || store.recall(&id)).await?.ok_or(Error(
                StatusCode::NOT_FOUND,
                "history item is no longer available",
            ))?;
            json!({"file": item})
        }
        (Method::POST, "/api/upload") => return upload(api, &headers, body, None).await,
        (Method::POST, _) if thumbnail => {
            return upload(api, &headers, body, Some(target(path, "/api/thumbnails/")?)).await;
        }
        _ => return Err(NOT_FOUND),
    };
    Ok(json_response(StatusCode::OK, value))
}

async fn upload(
    api: &Api,
    headers: &HeaderMap,
    mut body: Body,
    thumbnail: Option<String>,
) -> ApiResult<Response> {
    let content_type = header_text(headers, "content-type")?;
    if thumbnail.is_some() && content_type.and_then(|v| v.split(';').next()) != Some("image/webp") {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "thumbnail must be image/webp",
        ));
    }
    let length = header_text(headers, "content-length")?
        .ok_or(Error(
            StatusCode::LENGTH_REQUIRED,
            "Content-Length required",
        ))?
        .parse::<u64>()
        .map_err(|_| BAD)?;
    let max = if thumbnail.is_some() {
        THUMB_MAX
    } else {
        api.max_upload
    };
    if length > max {
        return Err(Error(StatusCode::PAYLOAD_TOO_LARGE, "upload too large"));
    }
    let _slot = api.transfers.try_acquire().map_err(|_| BUSY)?;
    let store = api.store.clone();
    let available = blocking(move || store.free()).await?;
    let _reservation = {
        let mut reserved = api.reserved.lock().unwrap();
        check_upload_capacity(length, *reserved, available)?;
        *reserved += length;
        Reservation(&api.reserved, length)
    };
    let name = upload_field(headers, "x-chute-filename", "browser-file", 4096)?;
    let name = name.rsplit('/').next().unwrap_or_default().trim();
    let name = if name.is_empty() || matches!(name, "." | "..") {
        "browser-file"
    } else {
        name
    }
    .to_owned();
    let source = upload_field(headers, "x-chute-source", "browser-drop", 8192)?;
    let provided = header_text(headers, "x-chute-mime")?
        .filter(|s| !s.is_empty())
        .or(content_type);
    let mime = provided.map(str::to_owned).unwrap_or_else(|| {
        mime_guess::from_path(&name)
            .first_or_octet_stream()
            .to_string()
    });
    if mime.len() > 255 || mime.parse::<mime_guess::mime::Mime>().is_err() {
        return Err(BAD);
    }
    let id = if let Some(id) = &thumbnail {
        let store = api.store.clone();
        let id = id.clone();
        let item = blocking(move || store.get(&id)).await?;
        if !item.is_some_and(|item| item.mime.to_ascii_lowercase().starts_with("image/")) {
            return Err(Error(
                StatusCode::BAD_REQUEST,
                "Thumbnail target is not a known image",
            ));
        }
        thumbnail.clone().unwrap()
    } else {
        Uuid::new_v4().simple().to_string()
    };
    let dir = if thumbnail.is_some() {
        api.store.thumbs.clone()
    } else {
        api.store.files.clone()
    };
    let temp_dir = dir.clone();
    let (file, temp) = blocking(move || {
        Ok(tempfile::Builder::new()
            .prefix(".incoming-")
            .tempfile_in(temp_dir)
            .context("upload_create_temp")?
            .into_parts())
    })
    .await?;
    let mut file = tokio::fs::File::from_std(file);
    let mut read = 0u64;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6 * 3600);
    loop {
        let idle = (tokio::time::Instant::now() + Duration::from_secs(20)).min(deadline);
        let Some(frame) = tokio::time::timeout_at(idle, body.frame())
            .await
            .map_err(|_| Error(StatusCode::REQUEST_TIMEOUT, "upload timed out"))?
        else {
            break;
        };
        let frame = frame.map_err(|_| BAD)?;
        if let Ok(data) = frame.into_data() {
            read = read
                .checked_add(data.len() as u64)
                .filter(|n| *n <= length)
                .ok_or(BAD)?;
            file.write_all(&data)
                .await
                .map_err(|e| storage_error(anyhow::Error::new(e).context("upload_write_temp")))?;
        }
    }
    if read != length {
        return Err(Error(
            StatusCode::BAD_REQUEST,
            "Upload ended before the declared size",
        ));
    }
    file.sync_all()
        .await
        .context("upload_sync_temp")
        .map_err(storage_error)?;
    drop(file);
    let store = api.store.clone();
    let result = blocking(move || {
        if thumbnail.is_some() {
            temp.persist(dir.join(format!("{id}.webp")))
                .map_err(|error| error.error)
                .context("upload_publish_thumbnail")?;
            std::fs::File::open(dir)
                .context("upload_open_directory")?
                .sync_all()
                .context("upload_sync_directory")?;
            Ok(json!({"ok": true}))
        } else {
            temp.persist_noclobber(dir.join(&id))
                .map_err(|error| error.error)
                .context("upload_publish_original")?;
            std::fs::File::open(dir)
                .context("upload_open_directory")?
                .sync_all()
                .context("upload_sync_directory")?;
            Ok(json!({"file": store.add(id, name, length, mime, source)?}))
        }
    })
    .await?;
    Ok(json_response(StatusCode::CREATED, result))
}

pub fn readiness_proof(nonce: &str, challenge: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    digest.update(b"chutey-readiness-v1");
    digest.update(nonce.as_bytes());
    digest.update(challenge.as_bytes());
    format!("{:x}", digest.finalize())
}

fn check_upload_capacity(length: u64, reserved: u64, available: u64) -> ApiResult<()> {
    if length
        .saturating_add(reserved)
        .saturating_add(store::RESERVE_BYTES)
        > available
    {
        return Err(storage_error(
            anyhow::Error::new(store::ReserveReached).context("upload_byte_reserve"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod storage_tests {
    use super::*;

    #[test]
    fn upload_keeps_byte_reserve() {
        assert!(check_upload_capacity(512, 128, store::RESERVE_BYTES + 640).is_ok());
        assert_eq!(
            check_upload_capacity(512, 128, store::RESERVE_BYTES + 639)
                .err()
                .unwrap()
                .0,
            StatusCode::INSUFFICIENT_STORAGE
        );
    }

    #[test]
    fn sqlite_full_reports_code_and_insufficient_storage() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE payload(data BLOB); PRAGMA max_page_count=2;")
            .unwrap();
        let error = db
            .execute("INSERT INTO payload VALUES (zeroblob(65536))", [])
            .context("upload_sqlite_insert")
            .unwrap_err();
        assert_eq!(
            store::storage_error_codes(&error),
            (None, Some(rusqlite::ffi::SQLITE_FULL))
        );
        assert_eq!(storage_error(error).0, StatusCode::INSUFFICIENT_STORAGE);
    }
}

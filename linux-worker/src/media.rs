use axum::{
    body::Body,
    http::{HeaderMap, Method, StatusCode, header},
    response::Response,
};
use std::{fs::File, io::SeekFrom};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

fn digits(value: &str) -> Option<u64> {
    value
        .bytes()
        .all(|digit| digit.is_ascii_digit())
        .then(|| value.parse().ok())
        .flatten()
}

fn range(value: &str, size: u64) -> Option<(u64, u64)> {
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    if size == 0 {
        return None;
    }
    if start.is_empty() {
        let count = digits(end)?.min(size);
        return (count != 0).then(|| (size - count, size - 1));
    }
    let start = digits(start)?;
    let end = if end.is_empty() {
        size - 1
    } else {
        digits(end)?.min(size - 1)
    };
    (start <= end).then_some((start, end))
}

pub async fn response(
    file: File,
    size: u64,
    mime: &str,
    name: Option<&str>,
    method: &Method,
    headers: &HeaderMap,
    etag: Option<&str>,
) -> anyhow::Result<Response> {
    let mut builder = Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCEPT_RANGES, "bytes")
        .header("x-content-type-options", "nosniff")
        .header("content-security-policy", "sandbox; default-src 'none'");
    if let Some(etag) = etag {
        builder = builder.header(header::ETAG, etag);
    }
    if let Some(name) = name {
        let safe: String = name
            .chars()
            .map(|ch| {
                if ch.is_ascii() && (' '..='~').contains(&ch) && ch != '"' && ch != '\\' {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        let base = mime.split(';').next().unwrap_or_default().trim();
        let passive = base.starts_with("audio/")
            || base.starts_with("video/")
            || matches!(
                base,
                "image/png"
                    | "image/jpeg"
                    | "image/gif"
                    | "image/webp"
                    | "image/avif"
                    | "text/plain"
                    | "application/octet-stream"
            );
        let disposition = if passive { "inline" } else { "attachment" };
        builder = builder.header(
            header::CONTENT_DISPOSITION,
            format!("{disposition}; filename=\"{safe}\""),
        );
    }
    let mut start = 0;
    let mut count = size;
    if let Some(value) = headers.get(header::RANGE).filter(|_| {
        headers
            .get(header::IF_RANGE)
            .is_none_or(|requested| requested.to_str().ok() == etag && etag.is_some())
    }) {
        let Some((first, last)) = value.to_str().ok().and_then(|value| range(value, size)) else {
            return Ok(builder
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .header(header::CONTENT_LENGTH, "0")
                .body(Body::empty())?);
        };
        start = first;
        count = last - first + 1;
        builder = builder.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {first}-{last}/{size}"),
        );
    }
    let body = if method == Method::HEAD || count == 0 {
        Body::empty()
    } else {
        let mut file = tokio::fs::File::from_std(file);
        file.seek(SeekFrom::Start(start)).await?;
        Body::from_stream(ReaderStream::with_capacity(file.take(count), 128 * 1024))
    };
    Ok(builder.header(header::CONTENT_LENGTH, count).body(body)?)
}

#[cfg(test)]
mod tests {
    use super::range;

    #[test]
    fn single_byte_ranges() {
        for (input, expected) in [
            ("bytes=1-3", Some((1, 3))),
            ("bytes=8-", Some((8, 9))),
            ("bytes=-2", Some((8, 9))),
            ("bytes=-20", Some((0, 9))),
            ("bytes=9-20", Some((9, 9))),
            ("bytes=-0", None),
            ("bytes=10-", None),
            ("bytes=9-8", None),
            ("bytes=1-2,3-4", None),
        ] {
            assert_eq!(range(input, 10), expected, "{input}");
        }
        assert_eq!(range("bytes=0-", 0), None);
    }
}

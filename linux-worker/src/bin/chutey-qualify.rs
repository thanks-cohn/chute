use anyhow::{Context, Result, bail, ensure};
use chutey_linux::{BASELINE, BUILD, PROTOCOL, STORE_ORIGIN};
use clap::{Parser, ValueEnum};
use reqwest::{Client, Method, Response, StatusCode, header};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Write},
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, Stdio},
    time::{Duration, Instant},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{io::AsyncWriteExt, task::JoinSet};
use tokio_util::{io::ReaderStream, sync::CancellationToken};

const WORKLOAD: &str = "chutey-mixed-v1";
const REPORT_SCHEMA: u32 = 1;
const CHUNK: usize = 128 * 1024;
const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
enum Profile {
    Smoke,
    Quick,
    Extended,
    Endurance,
}

impl Profile {
    fn defaults(self) -> (u64, Option<u64>) {
        match self {
            Self::Smoke => (60, Some(20)),
            Self::Quick => (300, Some(100)),
            Self::Extended => (1800, Some(1000)),
            Self::Endurance => (72 * 3600, None),
        }
    }
}

#[derive(Parser, Serialize)]
#[command(
    version,
    about = "Standalone isolated Chutey Linux qualification runner"
)]
struct Options {
    #[arg(long, value_enum, default_value = "smoke")]
    profile: Profile,
    /// Workload wall-time limit, with s/m/h suffix. A whole active batch may be cancelled at the limit.
    #[arg(long, value_parser = duration_seconds)]
    duration: Option<u64>,
    /// Maximum scheduled mixed operations. Defaults to the profile target.
    #[arg(long, alias = "max-operations", value_parser = clap::value_parser!(u64).range(1..))]
    operations: Option<u64>,
    #[arg(long, default_value_t = 42)]
    seed: u64,
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(1..=4))]
    concurrency: u8,
    /// Bytes per synthetic original. Files are generated and hashed incrementally.
    #[arg(long, default_value_t = 16_384, value_parser = clap::value_parser!(u64).range(16..=68_719_476_736))]
    fixture_bytes: u64,
    /// Bytes to request in the range workload, clamped to the fixture length.
    #[arg(long, default_value_t = 4096, value_parser = clap::value_parser!(u64).range(1..))]
    range_bytes: u64,
    /// Conservative cumulative fixture, database, and report budget.
    #[arg(long, default_value_t = 16 * GIB, value_parser = clap::value_parser!(u64).range(1_048_576..))]
    max_disk_bytes: u64,
    /// Minimum pause between mixed-operation batches.
    #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(0..=60_000))]
    interval_ms: u64,
    /// Set to a sibling chutey-worker by default.
    #[arg(long)]
    #[serde(skip_serializing)]
    target_binary: Option<PathBuf>,
    /// New directory for local reports and isolated working storage.
    #[arg(long)]
    #[serde(skip_serializing)]
    out: PathBuf,
    /// Keep isolated fixture storage if the run fails.
    #[arg(long)]
    keep_failed_fixtures: bool,
    /// End the run on the first operational failure. Integrity or security failures always stop.
    #[arg(long)]
    stop_on_first_error: bool,
    /// Write the Store browser and lifecycle checklist. Does not contact the live basket.
    #[arg(long)]
    manual_checklist: bool,
}

fn duration_seconds(input: &str) -> Result<u64, String> {
    let (digits, factor) = match input.as_bytes().last() {
        Some(b's') => (&input[..input.len() - 1], 1),
        Some(b'm') => (&input[..input.len() - 1], 60),
        Some(b'h') => (&input[..input.len() - 1], 3600),
        _ => return Err("specify duration with s, m, or h suffix".into()),
    };
    digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(factor))
        .filter(|seconds| (1..=604800).contains(seconds))
        .ok_or_else(|| "duration must be 1s through 168h".into())
}

fn utc() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("UTC timestamp")
}

fn sha_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

struct Worker {
    child: Child,
    base: String,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    async fn start(binary: &Path, sandbox: &Path, out: &Path, client: &Client) -> Result<Self> {
        let ready = sandbox.join("ready");
        if ready.exists() {
            fs::remove_file(&ready)?;
        }
        let log = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(out.join("worker.log"))?;
        let child = Command::new(binary)
            .arg("qualify-serve")
            .arg(sandbox)
            .env("CHUTE_MAX_UPLOAD_BYTES", "68719476736")
            .env("CHUTE_HEALTH_INTERVAL_SECONDS", "5")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()?;
        let mut worker = Self {
            child,
            base: String::new(),
        };
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if worker.child.try_wait()?.is_some() {
                bail!("isolated Worker exited before readiness; see worker.log");
            }
            if let Ok(port) = fs::read_to_string(&ready)
                && let Ok(port) = port.trim().parse::<u16>()
                && port != chutey_linux::PORT
            {
                worker.base = format!("http://127.0.0.1:{port}");
                if client
                    .get(format!("{}/health", worker.base))
                    .send()
                    .await
                    .is_ok_and(|response| {
                        response.status() == StatusCode::OK
                            && response
                                .headers()
                                .get("x-chute-protocol")
                                .is_some_and(|value| value == PROTOCOL)
                    })
                {
                    return Ok(worker);
                }
            }
            ensure!(Instant::now() < end, "isolated Worker readiness timed out");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn stop(&mut self) -> Result<()> {
        let pid = rustix::process::Pid::from_raw(i32::try_from(self.child.id())?)
            .context("invalid Worker PID")?;
        rustix::process::kill_process(pid, rustix::process::Signal::TERM)?;
        let deadline = Instant::now() + Duration::from_secs(15);
        while self.child.try_wait()?.is_none() {
            ensure!(
                Instant::now() < deadline,
                "isolated Worker shutdown timed out"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    }
}

#[derive(Clone)]
struct Session {
    base: String,
    client: Client,
}

impl Session {
    async fn request(&self, method: Method, path: &str, status: u16) -> Result<Response> {
        let response = self
            .client
            .request(method, format!("{}{path}", self.base))
            .header(header::ORIGIN, STORE_ORIGIN)
            .send()
            .await?;
        expect_status(&response, status)?;
        Ok(response)
    }

    async fn upload(&self, sequence: u64, path: &Path, size: u64) -> Result<String> {
        let file = tokio::fs::File::open(path).await?;
        let response = self
            .client
            .post(format!("{}/api/upload", self.base))
            .header(header::ORIGIN, STORE_ORIGIN)
            .header("x-chute-filename", "caf%C3%A9.png")
            .header("x-chute-mime", "image/png")
            .header("x-chute-source", format!("qualification-{sequence}"))
            .header(header::CONTENT_LENGTH, size)
            .body(reqwest::Body::wrap_stream(ReaderStream::with_capacity(
                file, CHUNK,
            )))
            .send()
            .await?;
        expect_status(&response, 201)?;
        let value = response.json::<Value>().await?;
        ensure!(
            value["file"]["name"] == "café.png"
                && value["file"]["mime"] == "image/png"
                && value["file"]["size"] == size
                && value["file"]["active"] == true
                && value["file"]["created_at"].as_str().is_some(),
            "upload contract mismatch"
        );
        let id = value["file"]["id"].as_str().context("missing upload ID")?;
        ensure!(
            id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid upload ID"
        );
        Ok(id.to_owned())
    }

    async fn hash_download(
        &self,
        id: &str,
        origin: &str,
        range: Option<String>,
        status: u16,
    ) -> Result<(String, u64)> {
        let mut request = self
            .client
            .get(format!("{}/api/files/{id}", self.base))
            .header(header::ORIGIN, origin);
        if let Some(range) = range {
            request = request.header(header::RANGE, range);
        }
        let mut response = request.send().await?;
        expect_status(&response, status)?;
        ensure!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .is_some_and(|value| value == origin),
            "read CORS contract mismatch"
        );
        let expected = response.content_length();
        let mut hash = Sha256::new();
        let mut total = 0;
        while let Some(bytes) = response.chunk().await? {
            total += bytes.len() as u64;
            hash.update(&bytes);
        }
        ensure!(expected == Some(total), "integrity: transfer size mismatch");
        Ok((format!("{:x}", hash.finalize()), total))
    }
}

fn expect_status(response: &Response, expected: u16) -> Result<()> {
    ensure!(
        response.status().as_u16() == expected,
        "HTTP status {} expected {expected}",
        response.status()
    );
    Ok(())
}

// SplitMix64's finalizer creates reproducible fixture bytes indexed by absolute offset.
fn word(mut value: u64) -> [u8; 8] {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (value ^ (value >> 31)).to_le_bytes()
}

fn fill(buffer: &mut [u8], seed: u64, offset: u64) {
    let mut index = 0;
    while index < buffer.len() {
        let position = offset + index as u64;
        let within = (position % 8) as usize;
        let bytes = word(seed.wrapping_add(position / 8));
        let count = (8 - within).min(buffer.len() - index);
        buffer[index..index + count].copy_from_slice(&bytes[within..within + count]);
        index += count;
    }
}

fn expected(
    seed: u64,
    offset: u64,
    count: u64,
    mut target: impl Write,
    cancel: &CancellationToken,
) -> Result<String> {
    let mut buffer = vec![0; CHUNK];
    let mut hash = Sha256::new();
    let mut remaining = count;
    while remaining > 0 {
        ensure!(!cancel.is_cancelled(), "fixture generation cancelled");
        let chunk = (remaining.min(CHUNK as u64)) as usize;
        let bytes = &mut buffer[..chunk];
        fill(bytes, seed, offset + count - remaining);
        target.write_all(bytes)?;
        hash.update(bytes);
        remaining -= chunk as u64;
    }
    Ok(format!("{:x}", hash.finalize()))
}

#[derive(Serialize)]
struct Cycle {
    sequence: u64,
    start_utc: String,
    end_utc: String,
    elapsed_ms: f64,
    transferred: u64,
    sha256: Option<String>,
    state: &'static str,
    failure_category: Option<&'static str>,
}

async fn cycle(
    session: Session,
    path: PathBuf,
    sequence: u64,
    seed: u64,
    size: u64,
    seek: u64,
) -> Cycle {
    let started = Instant::now();
    let start_utc = utc();
    let result: Result<(String, u64)> = async {
        let offset = (size - seek) / 2;
        let seed = seed.wrapping_add(sequence.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let cancellation = CancellationToken::new();
        let _cancel = cancellation.clone().drop_guard();
        let (mut file, expected_hash, expected_range) = tokio::task::spawn_blocking(move || {
            let mut file = tempfile::NamedTempFile::new_in(path)?;
            let full = expected(seed, 0, size, file.as_file_mut(), &cancellation)?;
            let range = expected(seed, offset, seek, std::io::sink(), &cancellation)?;
            Ok::<_, anyhow::Error>((file, full, range))
        })
        .await??;
        file.flush()?;
        let id = session.upload(sequence, file.path(), size).await?;
        let path = format!("/api/files/{id}");
        let (actual, received) = session
            .hash_download(&id, "https://attachment.example", None, 200)
            .await?;
        ensure!(
            actual == expected_hash && received == size,
            "integrity: full hash mismatch"
        );
        let range = format!("bytes={offset}-{}", offset + seek - 1);
        let (actual, received) = session
            .hash_download(&id, STORE_ORIGIN, Some(range), 206)
            .await?;
        ensure!(
            actual == expected_range && received == seek,
            "integrity: range hash mismatch"
        );
        let resp = session
            .request(Method::DELETE, &path, 200)
            .await?
            .json::<Value>()
            .await?;
        ensure!(resp == json!({"removed":true}), "delete contract mismatch");
        let resp = session
            .request(Method::POST, &format!("/api/recall/{id}"), 200)
            .await?
            .json::<Value>()
            .await?;
        ensure!(
            resp["file"]["active"] == true && resp["file"]["id"] == id,
            "recall contract mismatch"
        );
        session.request(Method::DELETE, &path, 200).await?;
        Ok((expected_hash, size * 2 + seek))
    }
    .await;

    let (sha256, transferred, state, failure_category) = match result {
        Ok((hash, bytes)) => (Some(hash), bytes, "PASS", None),
        Err(error) => (
            None,
            0,
            "FAIL",
            Some(if error.to_string().starts_with("integrity:") {
                "integrity"
            } else {
                "operation"
            }),
        ),
    };
    Cycle {
        sequence,
        start_utc,
        end_utc: utc(),
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        transferred,
        sha256,
        state,
        failure_category,
    }
}

async fn targeted(session: &Session, sandbox: &Path) -> Result<(String, Vec<&'static str>)> {
    let fixture = tempfile::NamedTempFile::new_in(sandbox)?;
    let mut file = fixture.as_file();
    file.write_all(b"original\x00\xff")?;
    let id = session.upload(0, fixture.path(), 10).await?;
    let path = format!("/api/files/{id}");
    let thumb = format!("/api/thumbnails/{id}");
    for (method, route, status) in [
        (Method::GET, "/health", 200),
        (Method::GET, "/api/files", 200),
        (Method::GET, "/api/history", 200),
        (Method::OPTIONS, "/api/upload", 204),
        (Method::GET, "/api/history?date=2030-02-30", 400),
        (Method::GET, "/api/files/invalid", 400),
        (Method::GET, "/api/thumbnails/invalid", 400),
        (Method::GET, &thumb, 404),
        (Method::POST, &thumb, 400),
        (Method::GET, "/absent", 404),
    ] {
        session.request(method, route, status).await?;
    }

    for (method, route) in [
        (Method::GET, "/api/files"),
        (Method::GET, "/api/history"),
        (Method::POST, "/api/clear"),
        (Method::POST, "/api/upload"),
        (Method::DELETE, &path),
    ] {
        for origin in [
            "https://untrusted.example",
            "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "null",
        ] {
            let response = session
                .client
                .request(method.clone(), format!("{}{route}", session.base))
                .header(header::ORIGIN, origin)
                .send()
                .await?;
            ensure!(
                response.status() == StatusCode::FORBIDDEN
                    && !response
                        .headers()
                        .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN),
                "security: unauthorized request"
            );
        }
    }
    expect_status(
        &session
            .client
            .get(format!("{}/health", session.base))
            .header(header::HOST, "unexpected.example")
            .send()
            .await?,
        421,
    )?;
    let oversize = session
        .client
        .post(format!("{}{thumb}", session.base))
        .header(header::ORIGIN, STORE_ORIGIN)
        .header(header::CONTENT_TYPE, "image/webp")
        .body(vec![0u8; 262145])
        .send()
        .await?;
    expect_status(&oversize, 413)?;
    // A valid one-pixel WebP is independent of its synthetic original.
    let thumbnail = b"RIFF\x22\x00\x00\x00WEBPVP8 \x16\x00\x00\x00\x30\x01\x00\x9d\x01\x2a\x01\x00\x01\x00\x0e\xc0\xfe\x25\xa4\x00\x03\x70\x00\x00\x00\x00";
    expect_status(
        &session
            .client
            .post(format!("{}{thumb}", session.base))
            .header(header::ORIGIN, STORE_ORIGIN)
            .header(header::CONTENT_TYPE, "image/webp")
            .body(thumbnail.to_vec())
            .send()
            .await?,
        201,
    )?;
    let cached = session.request(Method::GET, &thumb, 200).await?;
    ensure!(
        cached
            .headers()
            .get(header::CACHE_CONTROL)
            .is_some_and(|value| value == "no-store")
            && cached.bytes().await?.as_ref() == thumbnail,
        "integrity: thumbnail mismatch"
    );

    browser_reads(session, &path, &thumb, thumbnail).await?;

    let empty = tempfile::NamedTempFile::new_in(sandbox)?;
    let empty_id = session.upload(1, empty.path(), 0).await?;
    ensure!(empty_id != id, "integrity: duplicate-name IDs collided");
    session
        .request(Method::DELETE, &format!("/api/files/{empty_id}"), 200)
        .await?;
    session
        .request(Method::DELETE, &format!("/api/files/{empty_id}"), 404)
        .await?;
    let head = session.request(Method::HEAD, &path, 200).await?;
    ensure!(
        head.headers()
            .get(header::CONTENT_LENGTH)
            .is_some_and(|value| value == "10")
            && head.bytes().await?.is_empty(),
        "HEAD contract mismatch"
    );
    for (range, status, expected, content_range) in [
        ("bytes=1-3", 206, &b"rig"[..], "bytes 1-3/10"),
        ("bytes=-2", 206, &b"\x00\xff"[..], "bytes 8-9/10"),
        ("bytes=8-", 206, &b"\x00\xff"[..], "bytes 8-9/10"),
        ("bytes=20-", 416, &b""[..], "bytes */10"),
        ("bytes=0-1,3-4", 416, &b""[..], "bytes */10"),
    ] {
        let response = session
            .client
            .get(format!("{}{path}", session.base))
            .header(header::RANGE, range)
            .send()
            .await?;
        expect_status(&response, status)?;
        ensure!(
            response
                .headers()
                .get(header::CONTENT_RANGE)
                .is_some_and(|value| value == content_range)
                && response.bytes().await?.as_ref() == expected,
            "integrity: range regression"
        );
    }
    let count = session
        .request(Method::POST, "/api/clear", 200)
        .await?
        .json::<Value>()
        .await?;
    ensure!(count == json!({"removed":1}), "clear contract mismatch");
    let history = session
        .request(Method::GET, "/api/history", 200)
        .await?
        .json::<Value>()
        .await?;
    ensure!(
        history["files"][0]["id"] == empty_id
            && history["files"][1]["id"] == id
            && history["files"][1]["active"] == false,
        "history order or membership mismatch"
    );
    session
        .request(Method::POST, &format!("/api/recall/{id}"), 200)
        .await?;
    let (actual, _) = session
        .hash_download(&id, "https://another.example", None, 200)
        .await?;
    ensure!(
        actual == format!("{:x}", Sha256::digest(b"original\x00\xff")),
        "integrity: recalled original changed"
    );
    Ok((
        id,
        vec![
            "route-contract",
            "host-origin-policy",
            "originless-browser-reads",
            "thumbnail",
            "ranges-head",
            "empty-duplicate",
            "history-recall",
        ],
    ))
}

async fn browser_reads(
    session: &Session,
    original: &str,
    thumb: &str,
    thumbnail: &[u8],
) -> Result<()> {
    let browser_request = |method: Method, path: &str| {
        session
            .client
            .request(method, format!("{}{path}", session.base))
            .header("sec-fetch-site", "none")
            .header("sec-fetch-mode", "cors")
            .header("sec-fetch-dest", "empty")
    };
    for (route, expected) in [
        ("/api/files", None),
        ("/api/history", None),
        (thumb, Some(thumbnail)),
        (original, Some(b"original\x00\xff".as_slice())),
        ("/health", None),
    ] {
        let bare_request = session.client.get(format!("{}{route}", session.base));
        for request in [bare_request, browser_request(Method::GET, route)] {
            let response = request.send().await?;
            expect_status(&response, 200)?;
            ensure!(
                !response
                    .headers()
                    .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN),
                "originless request received CORS grant"
            );
            if let Some(bytes) = expected {
                ensure!(
                    response.bytes().await?.as_ref() == bytes,
                    "originless media mismatch"
                );
            } else {
                let payload: Value = response.json().await?;
                if route == "/health" {
                    ensure!(payload["ok"] == true, "health payload mismatch");
                } else {
                    ensure!(
                        payload["files"]
                            .as_array()
                            .is_some_and(|files| !files.is_empty()),
                        "basket payload mismatch"
                    );
                }
            }
        }
    }

    for (method, route) in [
        (Method::POST, "/api/upload"),
        (Method::POST, "/api/clear"),
        (Method::POST, "/api/recall/unused"),
        (Method::POST, thumb),
        (Method::DELETE, original),
        (Method::OPTIONS, "/api/upload"),
    ] {
        expect_status(&browser_request(method, route).send().await?, 403)?;
    }
    for (name, value, status) in [
        (header::ORIGIN.as_str(), "https://untrusted.example", 403),
        (header::ORIGIN.as_str(), "null", 403),
        (
            header::ORIGIN.as_str(),
            "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            403,
        ),
        (header::HOST.as_str(), "rebound.example", 421),
    ] {
        let response = browser_request(Method::GET, "/api/files")
            .header(name, value)
            .send()
            .await?;
        expect_status(&response, status)?;
        ensure!(
            !response
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN),
            "unauthorized request received CORS grant"
        );
    }
    expect_status(
        &browser_request(Method::GET, "/api/files")
            .header(header::ORIGIN, STORE_ORIGIN)
            .header(header::ORIGIN, "https://untrusted.example")
            .send()
            .await?,
        400,
    )?;
    Ok(())
}

async fn begin_aborted_upload(session: &Session) -> Result<tokio::net::TcpStream> {
    let port = session
        .base
        .rsplit(':')
        .next()
        .context("missing port")?
        .parse::<u16>()?;
    let mut stream = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
    let prefix = format!(
        "POST /api/upload HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {STORE_ORIGIN}\r\nContent-Length: 2048\r\n\r\npartial"
    );
    stream.write_all(prefix.as_bytes()).await?;
    Ok(stream)
}

fn read_report(sandbox: &Path) -> Result<Value> {
    let report = File::open(sandbox.join("basket/linux-worker-v1/reliability.json"))?;
    let mut report: Value = serde_json::from_reader(BufReader::new(report))?;
    if let Some(fields) = report.as_object_mut() {
        fields.remove("boot");
    }
    Ok(report)
}

fn system() -> Value {
    let cpu = fs::read_to_string("/proc/cpuinfo").ok().and_then(|info| {
        info.lines().find_map(|line| {
            line.strip_prefix("model name")?
                .split_once(':')
                .map(|(_, value)| value.trim().to_owned())
        })
    });
    let ram = fs::read_to_string("/proc/meminfo").ok().and_then(|info| {
        info.lines().find_map(|line| {
            line.strip_prefix("MemTotal:")?
                .split_ascii_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
    });
    json!({
        "os":std::env::consts::OS, "arch":std::env::consts::ARCH,
        "kernel":fs::read_to_string("/proc/sys/kernel/osrelease").ok().map(|kernel| kernel.trim().to_owned()),
        "cpu":cpu, "ram_kib":ram, "browser_acceptance":"NOT_RUN",
    })
}

fn resources(pid: u32) -> Value {
    let root = format!("/proc/{pid}");
    let rss = File::open(format!("{root}/status")).ok().and_then(|file| {
        BufReader::new(file)
            .lines()
            .map_while(Result::ok)
            .find_map(|line| {
                line.strip_prefix("VmRSS:")?
                    .split_ascii_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
    });
    let ticks = fs::read_to_string(format!("{root}/stat"))
        .ok()
        .and_then(|stat| {
            let (_, rest) = stat.rsplit_once(')')?;
            let mut fields = rest.split_ascii_whitespace().skip(11);
            Some(fields.next()?.parse::<u64>().ok()? + fields.next()?.parse::<u64>().ok()?)
        });
    let fds = fs::read_dir(format!("{root}/fd"))
        .ok()
        .map(|entries| entries.count());
    json!({"rss_kib":rss,"cpu_ticks":ticks,"open_fds":fds})
}

fn report_file(path: &Path, value: &Value) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().context("report parent")?)?;
    serde_json::to_writer_pretty(&mut temp, value)?;
    writeln!(temp)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

async fn qualify(
    options: &Options,
    binary: &Path,
    out: &Path,
    sandbox: &Path,
    report: &mut Value,
    cancellation: CancellationToken,
) -> Result<bool> {
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .read_timeout(Duration::from_secs(35))
        .build()?;
    let mut worker = Worker::start(binary, sandbox, out, &client).await?;
    let mut session = Session {
        client,
        base: worker.base.clone(),
    };
    let (persistent_id, checks) = tokio::select! {
        result = targeted(&session, sandbox) => result?,
        _ = cancellation.cancelled() => {
            worker.stop().await?;
            report["load"] = json!({"termination":"cancelled","passed":0,"failed":0});
            return Ok(false);
        }
    };
    report["targeted"] = json!(
        checks
            .iter()
            .map(|name| (name, "PASS"))
            .collect::<std::collections::BTreeMap<_, _>>()
    );

    let interrupted = begin_aborted_upload(&session).await?;
    let originals = sandbox.join("basket/linux-worker-v1/originals");
    let wait = Instant::now() + Duration::from_secs(3);
    while !fs::read_dir(&originals)?.any(|entry| {
        entry.is_ok_and(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".incoming-")
        })
    }) {
        ensure!(
            Instant::now() < wait,
            "upload interruption could not be staged"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    worker.child.kill()?;
    worker.child.wait()?;
    drop(interrupted);
    worker = Worker::start(binary, sandbox, out, &session.client).await?;
    session.base.clone_from(&worker.base);
    let (hash, _) = session
        .hash_download(&persistent_id, STORE_ORIGIN, None, 200)
        .await?;
    ensure!(
        hash == format!("{:x}", Sha256::digest(b"original\x00\xff")),
        "integrity: acknowledged original lost on restart"
    );
    let files = session
        .request(Method::GET, "/api/files", 200)
        .await?
        .json::<Value>()
        .await?;
    ensure!(
        files["files"]
            .as_array()
            .is_some_and(|files| files.len() == 1),
        "integrity: interrupted upload published"
    );
    let restart = read_report(sandbox)?;
    ensure!(
        restart["starts"] == 2 && restart["unexpected_exits"] == 1,
        "reliability crash record missing"
    );
    session
        .request(Method::DELETE, &format!("/api/files/{persistent_id}"), 200)
        .await?;
    report["targeted"]["abrupt-restart-recovery"] = json!("PASS");
    report["targeted"]["reliability-persistence"] = json!("PASS");

    let mut events = BufWriter::new(File::create(out.join("operations.jsonl"))?);
    let mut resource_log = BufWriter::new(File::create(out.join("resources.jsonl"))?);
    let mut csv = BufWriter::new(File::create(out.join("metrics.csv"))?);
    writeln!(
        csv,
        "sequence,start_utc,end_utc,elapsed_ms,transferred_bytes,status,failure_category,sha256"
    )?;
    let (duration, limit) = options.profile.defaults();
    let duration = options.duration.unwrap_or(duration);
    let limit = options.operations.or(limit);
    report["effective_duration_seconds"] = json!(duration);
    report["effective_operation_limit"] = json!(limit);
    let start = Instant::now();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(duration);
    let mut sequence = 0;
    let mut passed = 0;
    let mut failed = 0;
    let mut bytes = 0;
    let mut last = Instant::now();
    let mut latencies = VecDeque::new();
    let mut tasks = JoinSet::new();
    let mut failures = false;

    let reason = 'load: loop {
        let cap = limit.unwrap_or(u64::MAX);
        if sequence >= cap {
            break "operations_limit";
        }
        if tokio::time::Instant::now() >= deadline {
            break "duration_limit";
        }
        let active = (cap - sequence).min(u64::from(options.concurrency));
        let estimated = (sequence + active)
            .saturating_mul(options.fixture_bytes + 8192)
            .saturating_add(active.saturating_mul(options.fixture_bytes))
            .saturating_add(1024 * 1024);
        let space = rustix::fs::statvfs(sandbox)?;
        if estimated > options.max_disk_bytes
            || space.f_bavail.saturating_mul(space.f_frsize)
                < active
                    .saturating_mul(options.fixture_bytes * 2)
                    .saturating_add(512 * 1024 * 1024)
        {
            break "disk_budget";
        }
        for _ in 0..active {
            sequence += 1;
            tasks.spawn(cycle(
                session.clone(),
                sandbox.to_owned(),
                sequence,
                options.seed,
                options.fixture_bytes,
                options.range_bytes.min(options.fixture_bytes),
            ));
        }
        while !tasks.is_empty() {
            let result = tokio::select! {
                _ = cancellation.cancelled() => break 'load "cancelled",
                _ = tokio::time::sleep_until(deadline) => break 'load "duration_limit",
                result = tasks.join_next() => result.context("missing task")??,
            };
            if result.state == "PASS" {
                passed += 1;
                bytes += result.transferred;
                if latencies.len() == 10_000 {
                    latencies.pop_front();
                }
                latencies.push_back(result.elapsed_ms);
            } else {
                failed += 1;
                failures = true;
            }
            serde_json::to_writer(&mut events, &result)?;
            writeln!(events)?;
            writeln!(
                csv,
                "{},{},{},{:.3},{},{},{},{}",
                result.sequence,
                result.start_utc,
                result.end_utc,
                result.elapsed_ms,
                result.transferred,
                result.state,
                result.failure_category.unwrap_or(""),
                result.sha256.as_deref().unwrap_or("")
            )?;
            if result.failure_category == Some("integrity")
                || failures && options.stop_on_first_error
            {
                break 'load "test_failure";
            }
        }
        if last.elapsed() >= Duration::from_secs(5) || sequence >= cap {
            report["checkpoint"] = json!({"utc":utc(),"elapsed_seconds":start.elapsed().as_secs_f64(),
                "scheduled":sequence,"passed":passed,"failed":failed,"transferred_bytes":bytes,
                "resources":resources(worker.child.id()),"reliability":read_report(sandbox).ok()});
            serde_json::to_writer(&mut resource_log, &report["checkpoint"])?;
            writeln!(resource_log)?;
            resource_log.flush()?;
            report_file(&out.join("checkpoint.json"), report)?;
            events.flush()?;
            csv.flush()?;
            eprintln!(
                "heartbeat scheduled={sequence} passed={passed} failed={failed} bytes={bytes}"
            );
            last = Instant::now();
        }
        if sequence < cap {
            tokio::select! {
                _ = cancellation.cancelled() => break "cancelled",
                _ = tokio::time::sleep_until(deadline) => break "duration_limit",
                _ = tokio::time::sleep(Duration::from_millis(options.interval_ms)) => {}
            }
        }
    };
    if !tasks.is_empty() {
        tasks.shutdown().await;
    }
    let elapsed = start.elapsed().as_secs_f64();
    let mut samples = latencies.into_iter().collect::<Vec<_>>();
    samples.sort_by(f64::total_cmp);
    let percentile = |pct: usize| -> Option<f64> {
        if samples.is_empty() {
            None
        } else {
            samples
                .get((samples.len() * pct).div_ceil(100) - 1)
                .copied()
        }
    };
    events.flush()?;
    csv.flush()?;
    report["load"] = json!({"termination":reason,"elapsed_seconds":elapsed,"scheduled":sequence,
        "passed":passed,"failed":failed,"incomplete":sequence-passed-failed,
        "transferred_bytes":bytes,"bytes_per_second_over_wall_time":bytes as f64 / elapsed,
        "p50_ms":percentile(50),"p95_ms":percentile(95),"latency_samples":samples.len(),
        "resources":resources(worker.child.id())});
    worker.stop().await?;
    let reliability = read_report(sandbox)?;
    ensure!(
        reliability["intentional_shutdowns"] == 1
            && reliability["successful_operations"].as_u64().unwrap_or(0) > 0,
        "reliability shutdown or operation counts missing"
    );
    report["reliability"] = reliability;
    report_file(&out.join("reliability.json"), &report["reliability"])?;
    let complete =
        matches!(reason, "operations_limit" | "duration_limit") && !failures && passed > 0;
    report["targeted"]["intentional-shutdown-record"] = json!("PASS");
    Ok(complete)
}

const CHECKLIST: &str = include_str!("../../package/STORE-CHECKLIST.md");

async fn run(options: Options) -> Result<u8> {
    ensure!(
        std::env::consts::ARCH == "x86_64" && std::env::consts::OS == "linux",
        "requires Linux x86-64"
    );
    fs::create_dir(&options.out)
        .context("--out must be a new directory with an existing parent")?;
    let out = options.out.canonicalize()?;
    if options.manual_checklist {
        fs::write(out.join("STORE-CHECKLIST.md"), CHECKLIST)?;
        return Ok(0);
    }
    let executable = std::env::current_exe()?;
    let binary = options
        .target_binary
        .clone()
        .unwrap_or_else(|| executable.with_file_name("chutey-worker"))
        .canonicalize()?;
    let identity = Command::new(&binary).arg("--version").output()?;
    ensure!(
        identity.status.success() && identity.stdout.starts_with(b"chutey-linux "),
        "unexpected Worker executable identity"
    );
    let mut report = json!({
        "schema":REPORT_SCHEMA, "workload":WORKLOAD,"build":BUILD,"baseline":BASELINE,
        "worker_binary_sha256":sha_file(&binary)?, "harness_binary_sha256":sha_file(&executable)?,
        "worker_version":String::from_utf8_lossy(&identity.stdout).trim(), "system":system(),
        "configuration":options,"start_utc":utc(),"targeted":{},
        "store_browser":"NOT_RUN","os_lifecycle":"NOT_RUN","continuous_endurance":"NOT_RUN"
    });
    report_file(&out.join("checkpoint.json"), &report)?;
    let sandbox = tempfile::Builder::new()
        .prefix("isolated-")
        .tempdir_in(&out)?;
    fs::write(
        sandbox.path().join("qualification.marker"),
        "chutey-qualification-v1\n",
    )?;
    let cancellation = CancellationToken::new();
    let signal_token = cancellation.clone();
    let mut interrupt = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())?;
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let signal = tokio::spawn(async move {
        tokio::select! { _ = interrupt.recv() => {}, _ = terminate.recv() => {} }
        signal_token.cancel();
    });
    let result = qualify(
        &options,
        &binary,
        &out,
        sandbox.path(),
        &mut report,
        cancellation,
    )
    .await;
    signal.abort();
    let (code, status) = match &result {
        Ok(true) => (0, "PASS"),
        Ok(false) => (2, "INCOMPLETE"),
        Err(_) => (1, "FAIL"),
    };
    if let Err(error) = result {
        eprintln!("qualification stopped: {error:#}");
        report["failure"] =
            json!("targeted check or runner error; inspect local worker.log and terminal output");
    }
    if code != 0 && options.keep_failed_fixtures {
        let _ = sandbox.keep();
        report["isolated_fixtures_retained"] = json!(true);
    } else {
        sandbox.close()?;
    }
    report["end_utc"] = json!(utc());
    report["status"] = json!(status);
    report["exit_code"] = json!(code);
    report_file(&out.join("summary.json"), &report)?;
    let summary = format!(
        "Chutey qualification {status}\nWorkload {WORKLOAD}\nCompleted operations {}\nTermination {}\nSee summary.json for configuration, metrics and pending gates.\n",
        report["load"]["passed"], report["load"]["termination"]
    );
    fs::write(out.join("SUMMARY.txt"), &summary)?;
    print!("{summary}");
    Ok(code)
}

#[tokio::main(worker_threads = 4)]
async fn main() -> ExitCode {
    match run(Options::parse()).await {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("chutey-qualify: {error:#}");
            ExitCode::FAILURE
        }
    }
}

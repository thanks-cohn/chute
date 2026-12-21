mod api;
mod media;
mod migrate;
mod monitor;
mod store;

use anyhow::{Context, Result, bail, ensure};
use axum::Router;
use chutey_linux::{BASELINE, BUILD, PORT, PROTOCOL, STORE_ORIGIN};
use clap::{Parser, Subcommand};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use serde_json::json;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, sync::Semaphore, task::JoinSet};
use tokio_io_timeout::TimeoutStream;
use tokio_util::sync::CancellationToken;

const MAX_UPLOAD: u64 = 8 * 1024 * 1024 * 1024;
const HARD_UPLOAD_LIMIT: u64 = 64 * 1024 * 1024 * 1024;

#[derive(Parser)]
#[command(
    version,
    about = "Chutey Linux Worker for the August Chrome Store protocol"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the worker in the foreground on 127.0.0.1:17891.
    Serve,
    /// Verify the live Worker associated with the selected storage.
    Status {
        /// Require the live PID to match the systemd MainPID.
        #[arg(long)]
        expect_pid: Option<u32>,
        /// Wait for readiness for at most this many seconds.
        #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u16).range(0..=60))]
        wait_seconds: u16,
    },
    /// Print a path-free JSON report for the selected configuration.
    Doctor,
    /// Read, export, or record a required intervention in local reliability history.
    Reliability {
        #[arg(long)]
        json: bool,
        #[arg(long, conflicts_with = "record_intervention")]
        export: Option<PathBuf>,
        #[arg(long)]
        record_intervention: bool,
    },
    /// Inspect or copy a stopped August basket after taking an offline backup.
    Migrate {
        /// Validate legacy metadata and originals without creating Linux state.
        #[arg(long, conflicts_with = "import")]
        dry_run: bool,
        /// Import from the unchanged legacy tree into private Linux state.
        #[arg(long, conflicts_with = "dry_run")]
        import: bool,
    },
    /// Write the Linux basket in August queue/TSV layout to a new directory.
    Export {
        /// New directory beneath an existing canonical parent.
        destination: PathBuf,
    },
    #[command(hide = true)]
    QualifyServe { sandbox: PathBuf },
}

fn root() -> Result<PathBuf> {
    let path = std::env::var_os("CHUTE_HOME")
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Chute").into_os_string())
        })
        .context("CHUTE_HOME or HOME is required")?;
    let path = PathBuf::from(path);
    ensure!(
        path.is_absolute() && path.file_name().is_some(),
        "CHUTE_HOME must be an absolute directory"
    );
    Ok(path)
}

fn upload_limit() -> Result<u64> {
    match std::env::var("CHUTE_MAX_UPLOAD_BYTES") {
        Ok(value) => {
            let limit: u64 = value
                .parse()
                .context("CHUTE_MAX_UPLOAD_BYTES must be an integer")?;
            ensure!(
                (1..=HARD_UPLOAD_LIMIT).contains(&limit),
                "upload limit must be 1 byte through 64 GiB"
            );
            Ok(limit)
        }
        Err(std::env::VarError::NotPresent) => Ok(MAX_UPLOAD),
        Err(error) => Err(error.into()),
    }
}

fn proc_owner(table: &str, source: &str, destination: &str) -> Result<Option<u32>> {
    let reader = BufReader::new(File::open(table)?);
    for line in reader.lines().skip(1) {
        let line = line?;
        let mut columns = line.split_ascii_whitespace().skip(1);
        if columns.next() == Some(source) && columns.next() == Some(destination) {
            let state = columns.next();
            let uid = columns.nth(3).context("invalid TCP owner table")?.parse()?;
            let inode = columns.nth(1).context("invalid TCP owner table")?;
            if matches!(state, Some("01" | "08" | "04" | "05")) && inode != "0" {
                return Ok(Some(uid));
            }
        }
    }
    Ok(None)
}

fn owner_is_local(peer: SocketAddr, address: SocketAddr) -> Result<bool> {
    if peer.ip() != Ipv4Addr::LOCALHOST || address.ip() != Ipv4Addr::LOCALHOST {
        return Ok(false);
    }
    let uid = rustix::process::geteuid().as_raw();
    let owner = proc_owner(
        "/proc/net/tcp",
        &format!("0100007F:{:04X}", peer.port()),
        &format!("0100007F:{:04X}", address.port()),
    )?;
    if let Some(owner) = owner {
        return Ok(owner == uid);
    }
    let owner = proc_owner(
        "/proc/net/tcp6",
        &format!("0000000000000000FFFF00000100007F:{:04X}", peer.port()),
        &format!("0000000000000000FFFF00000100007F:{:04X}", address.port()),
    )?;
    Ok(owner == Some(uid))
}

async fn shutdown() {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("install SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
}

async fn serve(root: PathBuf, sandbox: Option<&Path>) -> Result<()> {
    let port = if sandbox.is_some() { 0 } else { PORT };
    let max_upload = upload_limit()?;
    let interval = monitor::interval()?;
    File::open("/proc/net/tcp").context("Linux TCP socket ownership is unavailable")?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await
        .context("cannot bind fixed port; check status for an owned instance or inspect the conflicting listener")?;
    let address = listener.local_addr()?;
    // Confirm the ownership check on this kernel before accepting requests.
    let client = tokio::net::TcpStream::connect(address).await?;
    let peer = client.local_addr()?;
    ensure!(
        owner_is_local(peer, address)?,
        "cannot establish same-user TCP isolation"
    );
    drop(client);
    let store = Arc::new(store::Store::open(&root, false)?);
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let nonce_file = tempfile::Builder::new()
        .prefix(".readiness-")
        .tempfile_in(&store.state)?;
    writeln!(nonce_file.as_file(), "{nonce}")?;
    nonce_file.persist(store.state.join("instance"))?;
    monitor::begin(&store.state)?;
    let counts = Arc::new(monitor::Operations::default());
    let router = Router::new()
        .fallback(api::handle)
        .with_state(Arc::new(api::Api {
            store: store.clone(),
            port: address.port(),
            origin: STORE_ORIGIN.into(),
            max_upload,
            transfers: Semaphore::new(8),
            metadata: Arc::new(Semaphore::new(2)),
            reserved: Mutex::new(0),
            nonce,
            counts: counts.clone(),
        }));
    if let Some(sandbox) = sandbox {
        let mut ready = tempfile::NamedTempFile::new_in(sandbox)?;
        writeln!(ready, "{}", address.port())?;
        ready.persist_noclobber(sandbox.join("ready"))?;
    }
    eprintln!(
        "level=info event=ready port={} protocol={PROTOCOL}",
        address.port()
    );
    let stop = CancellationToken::new();
    let monitor_stop = CancellationToken::new();
    let monitor_task = tokio::spawn(monitor::run(
        store,
        address,
        interval,
        counts,
        monitor_stop.clone(),
    ));
    let connections = Arc::new(Semaphore::new(32));
    let mut tasks = JoinSet::new();
    let shutdown = shutdown();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
            result = listener.accept() => {
                let (stream, peer) = result?;
                let Ok(permit) = connections.clone().try_acquire_owned() else { continue };
                let service = router.clone();
                let stop = stop.clone();
                tasks.spawn(async move {
                    let _permit = permit;
                    if !matches!(tokio::task::spawn_blocking(move || owner_is_local(peer, address)).await, Ok(Ok(true))) {
                        return;
                    }
                    let mut io = TimeoutStream::new(stream);
                    io.set_read_timeout(Some(Duration::from_secs(30)));
                    io.set_write_timeout(Some(Duration::from_secs(30)));
                    let mut builder = http1::Builder::new();
                    builder.timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(8))
                        .max_headers(64)
                        .max_buf_size(32768);
                    let connection = builder.serve_connection(TokioIo::new(Box::pin(io)), TowerToHyperService::new(service));
                    tokio::pin!(connection);
                    tokio::select! {
                        _ = &mut connection => {}
                        _ = tokio::time::sleep(Duration::from_secs(6 * 3600)) => {}
                        _ = stop.cancelled() => {
                            connection.as_mut().graceful_shutdown();
                            let _ = connection.await;
                        }
                    }
                });
            }
        }
    }
    drop(listener);
    stop.cancel();
    if tokio::time::timeout(Duration::from_secs(10), async {
        while tasks.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        tasks.shutdown().await;
    }
    monitor_stop.cancel();
    monitor_task.await?;
    eprintln!("level=info event=stopped");
    Ok(())
}

async fn status(root: &Path, expected: Option<u32>) -> Result<u32> {
    let path = root.join("linux-worker-v1/instance");
    let nonce = store::safe_file(&path).context("instance record absent")?;
    let nonce = BufReader::new(nonce)
        .lines()
        .next()
        .context("empty instance record")??;
    ensure!(store::valid_id(&nonce), "invalid instance record");
    let challenge = uuid::Uuid::new_v4().simple().to_string();
    let response = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()?
        .get(format!("http://127.0.0.1:{PORT}/health"))
        .header("x-chute-readiness-challenge", &challenge)
        .send()
        .await?;
    ensure!(
        response.status().is_success()
            && response
                .headers()
                .get("x-chute-protocol")
                .is_some_and(|protocol| protocol == PROTOCOL),
        "port belongs to an incompatible service"
    );
    let expected_proof = api::readiness_proof(&nonce, &challenge);
    ensure!(
        response
            .headers()
            .get("x-chute-readiness-proof")
            .is_some_and(|proof| proof.as_bytes() == expected_proof.as_bytes()),
        "service does not own selected storage"
    );
    let pid: u32 = response
        .headers()
        .get("x-chute-pid")
        .context("service does not own selected storage")?
        .to_str()?
        .parse()?;
    ensure!(
        expected.is_none_or(|expected| expected == pid),
        "service PID mismatch"
    );
    Ok(pid)
}

async fn run() -> Result<()> {
    let command = Cli::parse().command;
    ensure!(
        rustix::process::geteuid().as_raw() != 0,
        "run Chutey as an ordinary user"
    );
    match command {
        Command::QualifyServe { sandbox } => {
            let sandbox = sandbox.canonicalize()?;
            ensure!(
                sandbox
                    .join("qualification.marker")
                    .symlink_metadata()?
                    .is_file()
                    && fs::read_to_string(sandbox.join("qualification.marker"))?
                        == "chutey-qualification-v1\n",
                "qualification requires an isolated harness directory"
            );
            let basket = sandbox.join("basket");
            serve(basket, Some(&sandbox)).await?;
        }
        Command::Serve => serve(root()?, None).await?,
        Command::Status {
            expect_pid,
            wait_seconds,
        } => {
            let root = root()?;
            let deadline =
                tokio::time::Instant::now() + Duration::from_secs(u64::from(wait_seconds));
            let pid = loop {
                match status(&root, expect_pid).await {
                    Ok(pid) => break pid,
                    Err(error) if tokio::time::Instant::now() >= deadline => return Err(error),
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            };
            println!(
                "{}",
                json!({"status":"ready","pid":pid,"protocol":PROTOCOL,"build":BUILD})
            );
        }
        Command::Doctor => {
            let root = root()?;
            let ready = status(&root, None).await.ok();
            let listener = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, PORT))
                .await
                .is_ok();
            let legacy = root.join("queue.json").exists() || root.join("history").exists();
            let disk = rustix::fs::statvfs(if root.is_dir() {
                &root
            } else {
                root.parent().context("missing storage parent")?
            })
            .ok();
            let free = disk.map(|d| d.f_frsize.saturating_mul(d.f_bavail));
            println!(
                "{}",
                json!({"status":if ready.is_some() {"ready"} else if listener {"port_conflict"} else {"stopped"},
                "pid":ready,"port":PORT,"schema":1,"build":BUILD,"baseline":BASELINE,
                "protocol":PROTOCOL,"extension_origin":STORE_ORIGIN,"max_upload_bytes":upload_limit()?,
                "available_bytes":free,"legacy_detected":legacy,"health_check_interval_seconds":monitor::interval()?.as_secs()})
            );
        }
        Command::Reliability {
            json: machine,
            export,
            record_intervention,
        } => {
            let root = root()?;
            let state = root.join("linux-worker-v1");
            if record_intervention {
                monitor::intervention(&state)?;
            }
            let live = status(&root, None).await.is_ok();
            let report = monitor::diagnostics(&state, live)?;
            if let Some(path) = export {
                let mut output = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)?;
                serde_json::to_writer_pretty(&mut output, &report)?;
                writeln!(output)?;
                output.sync_all()?;
            }
            if machine {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                for (field, label) in [
                    ("currently_running", "Worker ready"),
                    (
                        "process_uptime_seconds_at_sample",
                        "Process uptime at last sample (s)",
                    ),
                    (
                        "continuous_healthy_seconds",
                        "Current verified healthy period (s)",
                    ),
                    (
                        "verified_healthy_seconds",
                        "Cumulative verified healthy time (s)",
                    ),
                    ("verified_availability_percent", "Observed availability (%)"),
                    (
                        "longest_healthy_seconds",
                        "Longest verified healthy period (s)",
                    ),
                    (
                        "seconds_since_last_major_failure",
                        "Since major failure (s)",
                    ),
                    (
                        "seconds_since_last_required_intervention",
                        "Since required intervention (s)",
                    ),
                    ("successful_operations", "Successful operations"),
                    ("failed_operations", "Failed operations"),
                    ("unexpected_exits", "Unexpected exits"),
                    ("recovery_attempts", "Recovery attempts"),
                    ("recovery_successes", "Recoveries"),
                    ("integrity_failures", "Integrity violations"),
                    ("unrecoverable_failures", "Failures requiring manual review"),
                    (
                        "major_failure_mtbf_seconds",
                        "Mean verified time between failures (s)",
                    ),
                    ("mean_time_to_recovery_seconds", "Mean time to recovery (s)"),
                ] {
                    let value = &report[field];
                    println!(
                        "{label}  {}",
                        if value.is_null() {
                            "unobserved".into()
                        } else {
                            value.to_string()
                        }
                    );
                }
            }
        }
        Command::Migrate { dry_run, import } => {
            if dry_run {
                migrate::migrate(&root()?, false)?;
            } else if import {
                migrate::migrate(&root()?, true)?;
            } else {
                bail!("choose migrate --dry-run or migrate --import");
            }
        }
        Command::Export { destination } => migrate::export(&root()?, &destination)?,
    }
    Ok(())
}

#[tokio::main(worker_threads = 4)]
async fn main() -> std::process::ExitCode {
    if let Err(error) = run().await {
        eprintln!("chutey-worker: {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

use crate::store::{self, Store};
use anyhow::{Context, Result, ensure};
use chutey_linux::{
    PROTOCOL,
    reliability::{Check, Counts, Gap, REPORT_VERSION, Report},
};
use rustix::fs::{Mode, OFlags, open};
use std::{
    fs::{self, File},
    io::Write,
    net::SocketAddr,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct Operations {
    pub successful: AtomicU64,
    pub failed: AtomicU64,
    pub integrity: AtomicU64,
}

impl Operations {
    fn drain(&self) -> Counts {
        Counts {
            successful: self.successful.swap(0, Relaxed),
            failed: self.failed.swap(0, Relaxed),
            integrity: self.integrity.swap(0, Relaxed),
        }
    }

    fn restore(&self, counts: Counts) {
        self.successful.fetch_add(counts.successful, Relaxed);
        self.failed.fetch_add(counts.failed, Relaxed);
        self.integrity.fetch_add(counts.integrity, Relaxed);
    }
}

fn utc() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

fn boottime_seconds() -> Option<f64> {
    fs::read_to_string("/proc/uptime")
        .ok()?
        .split_ascii_whitespace()
        .next()?
        .parse()
        .ok()
}

pub fn interval() -> Result<Duration> {
    let seconds = match std::env::var("CHUTE_HEALTH_INTERVAL_SECONDS") {
        Ok(seconds) => seconds.parse::<u64>().context("invalid health interval")?,
        Err(std::env::VarError::NotPresent) => 30,
        Err(error) => return Err(error.into()),
    };
    ensure!(
        (5..=3600).contains(&seconds),
        "health interval must be 5 through 3600 seconds"
    );
    Ok(Duration::from_secs(seconds))
}

fn load(state: &Path) -> Result<Report> {
    let path = state.join("reliability.json");
    let file = match store::safe_file(&path) {
        Ok(file) => file,
        Err(error)
            if error.downcast_ref::<rustix::io::Errno>() == Some(&rustix::io::Errno::NOENT) =>
        {
            return Ok(Report::default());
        }
        Err(error) => return Err(error),
    };
    ensure!(
        file.metadata()?.len() <= 262144,
        "reliability report exceeds limits"
    );
    let report: Report = serde_json::from_reader(std::io::BufReader::new(file))
        .context("invalid reliability report; preserve it for review")?;
    ensure!(
        report.version == REPORT_VERSION,
        "unsupported reliability report version"
    );
    Ok(report)
}

fn update(state: &Path, change: impl FnOnce(&mut Report)) -> Result<()> {
    let lock = File::from(open(
        state.join("reliability.lock"),
        OFlags::CREATE | OFlags::RDWR | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::RUSR | Mode::WUSR,
    )?);
    ensure!(lock.metadata()?.is_file(), "invalid reliability lock");
    lock.try_lock()
        .context("reliability report temporarily busy")?;
    let mut report = load(state)?;
    change(&mut report);
    let mut temporary = tempfile::Builder::new()
        .prefix(".reliability-")
        .tempfile_in(state)?;
    serde_json::to_writer(&mut temporary, &report)?;
    temporary.write_all(b"\n")?;
    temporary.as_file().sync_all()?;
    temporary.persist(state.join("reliability.json"))?;
    File::open(state)?.sync_all()?;
    Ok(())
}

pub fn begin(state: &Path) -> Result<()> {
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .context("Linux boot identity unavailable")?;
    update(state, |report| report.start(utc(), boot.trim()))
}

pub fn intervention(state: &Path) -> Result<()> {
    update(state, |report| report.intervention(utc()))
}

pub fn diagnostics(state: &Path, running: bool) -> Result<serde_json::Value> {
    Ok(load(state)?.json(utc(), running))
}

pub async fn run(
    store: Arc<Store>,
    address: SocketAddr,
    interval: Duration,
    counters: Arc<Operations>,
    stop: CancellationToken,
) {
    let client = match reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
    {
        Ok(client) => client,
        Err(_) => {
            eprintln!("level=error event=reliability_probe_client_failed");
            return;
        }
    };
    let start = Instant::now();
    let mut last: Option<(Instant, f64, i64)> = None;
    loop {
        let live = client
            .get(format!("http://{address}/health"))
            .send()
            .await
            .is_ok_and(|response| {
                response.status().is_success()
                    && response
                        .headers()
                        .get("x-chute-protocol")
                        .is_some_and(|value| value == PROTOCOL)
            });
        let now = Instant::now();
        let boot = boottime_seconds();
        let wall = utc();
        let uptime = start.elapsed().as_secs();
        let span = last.map_or(0, |(last, _, _)| now.duration_since(last).as_secs());
        let gap = last.and_then(|(previous, previous_boot, previous_wall)| {
            let observed = now.duration_since(previous).as_secs_f64();
            let wall_span = wall.saturating_sub(previous_wall) as f64;
            if boot.is_some_and(|boot| boot - previous_boot - observed > 2.0) {
                Some(Gap::Sleep)
            } else if (wall_span - observed).abs() > 3.0 {
                Some(Gap::ClockChanged)
            } else if boot.is_none() || observed > interval.as_secs_f64() + 5.0 {
                Some(Gap::Missing)
            } else {
                None
            }
        });
        let storage = store.clone();
        let operations = counters.clone();
        let result = tokio::task::spawn_blocking(move || {
            let counts = operations.drain();
            let probe = storage.probe();
            if let Err(error) = &probe {
                store::log_storage_error("internal_probe", error);
            }
            let check = match probe {
                Ok(true) if live && counts.integrity == 0 => Check::Healthy,
                Ok(false) => Check::IntegrityFailure,
                _ if counts.integrity != 0 => Check::IntegrityFailure,
                _ => Check::Unavailable,
            };
            let result = update(&storage.state, |report| {
                report.observed(wall, uptime, span, gap, check, counts)
            });
            if result.is_err() {
                operations.restore(counts);
            }
            result
        })
        .await;
        if matches!(result, Ok(Ok(()))) {
            last = Some((now, boot.unwrap_or(f64::NAN), wall));
        } else {
            eprintln!("level=error event=reliability_checkpoint_failed");
        }
        tokio::select! {
            _ = stop.cancelled() => break,
            _ = tokio::time::sleep(interval) => {}
        }
    }
    let counts = counters.drain();
    if update(&store.state, |report| {
        report.stop(utc(), start.elapsed().as_secs(), counts)
    })
    .is_err()
    {
        eprintln!("level=error event=reliability_shutdown_record_failed");
    }
}

//! Platform-independent reliability accounting. Storage and clocks are supplied by the caller.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const REPORT_VERSION: u32 = 1;
const EVENT_LIMIT: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Healthy,
    Unavailable,
    IntegrityFailure,
}

#[derive(Debug, Clone, Copy)]
pub enum Gap {
    Sleep,
    Missing,
    ClockChanged,
}

#[derive(Serialize, Deserialize)]
pub struct Event {
    pub at_unix: i64,
    pub kind: String,
}

#[derive(Serialize, Deserialize)]
pub struct Report {
    pub version: u32,
    pub starts: u64,
    pub intentional_shutdowns: u64,
    pub unexpected_exits: u64,
    pub unclean_boot_changes: u64,
    pub boot_changes: u64,
    pub system_sleep_gaps: u64,
    pub missed_sample_gaps: u64,
    pub clock_change_gaps: u64,
    pub offline_intervals: u64,
    pub unobserved_seconds: u64,
    pub verified_healthy_seconds: u64,
    pub verified_unavailable_seconds: u64,
    pub continuous_healthy_seconds: u64,
    pub longest_healthy_seconds: u64,
    pub process_uptime_seconds_at_sample: u64,
    pub successful_operations: u64,
    pub failed_operations: u64,
    pub major_failures: u64,
    pub integrity_failures: u64,
    pub unrecoverable_failures: u64,
    pub recovery_attempts: u64,
    pub recovery_successes: u64,
    pub recovery_failed_attempts: u64,
    pub major_failure_mtbf_seconds: Option<f64>,
    pub mean_time_to_recovery_seconds: Option<f64>,
    pub verified_availability_percent: Option<f64>,
    pub last_major_failure_unix: Option<i64>,
    pub last_required_intervention_unix: Option<i64>,
    pub manual_interventions: u64,
    pub check: Option<Check>,
    pub last_sample_unix: Option<i64>,
    pub events: VecDeque<Event>,
    boot: String,
    running: bool,
    incident_since: Option<i64>,
    recovery_seconds: u64,
    completed_failure_healthy_seconds: u64,
    healthy_since_failure_seconds: u64,
}

impl Default for Report {
    fn default() -> Self {
        Self {
            version: REPORT_VERSION,
            starts: 0,
            intentional_shutdowns: 0,
            unexpected_exits: 0,
            unclean_boot_changes: 0,
            boot_changes: 0,
            system_sleep_gaps: 0,
            missed_sample_gaps: 0,
            clock_change_gaps: 0,
            offline_intervals: 0,
            unobserved_seconds: 0,
            verified_healthy_seconds: 0,
            verified_unavailable_seconds: 0,
            continuous_healthy_seconds: 0,
            longest_healthy_seconds: 0,
            process_uptime_seconds_at_sample: 0,
            successful_operations: 0,
            failed_operations: 0,
            major_failures: 0,
            integrity_failures: 0,
            unrecoverable_failures: 0,
            recovery_attempts: 0,
            recovery_successes: 0,
            recovery_failed_attempts: 0,
            major_failure_mtbf_seconds: None,
            mean_time_to_recovery_seconds: None,
            verified_availability_percent: None,
            last_major_failure_unix: None,
            last_required_intervention_unix: None,
            manual_interventions: 0,
            check: None,
            last_sample_unix: None,
            events: VecDeque::new(),
            boot: String::new(),
            running: false,
            incident_since: None,
            recovery_seconds: 0,
            completed_failure_healthy_seconds: 0,
            healthy_since_failure_seconds: 0,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub successful: u64,
    pub failed: u64,
    pub integrity: u64,
}

fn elapsed(from: i64, to: i64) -> u64 {
    to.saturating_sub(from).max(0) as u64
}

impl Report {
    fn event(&mut self, at: i64, kind: &str) {
        if self.events.len() == EVENT_LIMIT {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            at_unix: at,
            kind: kind.into(),
        });
    }

    fn fail(&mut self, at: i64, kind: &str) {
        if self.incident_since.is_none() {
            self.incident_since = Some(at);
            self.major_failures += 1;
            self.last_major_failure_unix = Some(at);
            self.completed_failure_healthy_seconds += self.healthy_since_failure_seconds;
            self.healthy_since_failure_seconds = 0;
            self.event(at, kind);
        }
        self.continuous_healthy_seconds = 0;
    }

    pub fn start(&mut self, at: i64, boot: &str) {
        if self.starts != 0 {
            if let Some(last) = self.last_sample_unix {
                self.unobserved_seconds += elapsed(last, at);
            }
            self.offline_intervals += 1;
            if self.boot != boot {
                self.boot_changes += 1;
                if self.running {
                    self.unclean_boot_changes += 1;
                    self.event(at, "boot_changed_without_shutdown_record");
                } else {
                    self.event(at, "boot_changed");
                }
            } else if self.running {
                self.unexpected_exits += 1;
                self.fail(at, "unexpected_process_exit");
            }
        }
        self.starts += 1;
        self.boot = boot.into();
        self.running = true;
        self.check = None;
        self.continuous_healthy_seconds = 0;
        self.process_uptime_seconds_at_sample = 0;
        self.last_sample_unix = Some(at);
        self.event(at, "process_started");
    }

    pub fn observed(
        &mut self,
        at: i64,
        uptime: u64,
        span: u64,
        gap: Option<Gap>,
        check: Check,
        counts: Counts,
    ) {
        let prior = self.last_sample_unix.unwrap_or(at);
        if let Some(gap) = gap {
            self.continuous_healthy_seconds = 0;
            let event = match gap {
                Gap::Sleep => {
                    self.system_sleep_gaps += 1;
                    self.unobserved_seconds += elapsed(prior, at).max(span);
                    "system_sleep_observed"
                }
                Gap::Missing => {
                    self.missed_sample_gaps += 1;
                    self.unobserved_seconds += span;
                    "probe_observation_gap"
                }
                Gap::ClockChanged => {
                    self.clock_change_gaps += 1;
                    self.unobserved_seconds += span;
                    "clock_discontinuity"
                }
            };
            self.event(at, event);
        } else if self.check == Some(Check::Healthy)
            && check == Check::Healthy
            && counts.integrity == 0
        {
            self.verified_healthy_seconds += span;
            self.healthy_since_failure_seconds += span;
            self.continuous_healthy_seconds += span;
            self.longest_healthy_seconds = self
                .longest_healthy_seconds
                .max(self.continuous_healthy_seconds);
        } else if self
            .check
            .is_some_and(|previous| previous != Check::Healthy)
            && check != Check::Healthy
        {
            self.verified_unavailable_seconds += span;
        } else {
            self.unobserved_seconds += span;
        }
        self.successful_operations += counts.successful;
        self.failed_operations += counts.failed;
        let recovering = self.incident_since.is_some();
        if check == Check::IntegrityFailure || counts.integrity != 0 {
            self.integrity_failures += counts
                .integrity
                .max(u64::from(self.check != Some(Check::IntegrityFailure)));
            self.fail(at, "integrity_violation");
            if self.check != Some(Check::IntegrityFailure) {
                self.unrecoverable_failures += 1;
                self.event(at, "integrity_requires_review");
            }
        } else if check == Check::Unavailable {
            self.fail(at, "functional_probe_failed");
        }
        if recovering && check != Check::IntegrityFailure && counts.integrity == 0 {
            self.recovery_attempts += 1;
            if check == Check::Healthy {
                self.recovery_successes += 1;
                self.recovery_seconds += elapsed(self.incident_since.take().unwrap(), at);
                self.event(at, "functional_probe_recovered");
            } else {
                self.recovery_failed_attempts += 1;
            }
        }
        self.check = Some(check);
        self.last_sample_unix = Some(at);
        self.process_uptime_seconds_at_sample = uptime;
        let observed = self.verified_healthy_seconds + self.verified_unavailable_seconds;
        self.verified_availability_percent =
            (observed > 0).then(|| self.verified_healthy_seconds as f64 * 100.0 / observed as f64);
        self.mean_time_to_recovery_seconds = (self.recovery_successes > 0)
            .then(|| self.recovery_seconds as f64 / self.recovery_successes as f64);
        self.major_failure_mtbf_seconds = (self.major_failures > 0)
            .then(|| self.completed_failure_healthy_seconds as f64 / self.major_failures as f64);
    }

    pub fn stop(&mut self, at: i64, uptime: u64, counts: Counts) {
        if let Some(last) = self.last_sample_unix {
            self.unobserved_seconds += elapsed(last, at);
        }
        self.successful_operations += counts.successful;
        self.failed_operations += counts.failed;
        if counts.integrity != 0 {
            self.integrity_failures += counts.integrity;
            self.fail(at, "integrity_violation");
        }
        self.intentional_shutdowns += 1;
        self.running = false;
        self.check = None;
        self.continuous_healthy_seconds = 0;
        self.process_uptime_seconds_at_sample = uptime;
        self.last_sample_unix = Some(at);
        self.event(at, "intentional_shutdown");
    }

    pub fn intervention(&mut self, at: i64) {
        self.last_required_intervention_unix = Some(at);
        self.manual_interventions += 1;
        self.event(at, "required_intervention_recorded");
    }

    pub fn json(&self, at: i64, live: bool) -> serde_json::Value {
        let mut value = serde_json::to_value(self).expect("serializable reliability report");
        let object = value.as_object_mut().unwrap();
        object.remove("boot");
        if let Some(running) = object.remove("running") {
            object.insert("running_at_last_record".into(), running);
        }
        value["currently_running"] = live.into();
        value["pending_unobserved_seconds"] =
            self.last_sample_unix.map(|last| elapsed(last, at)).into();
        value["seconds_since_last_major_failure"] = self
            .last_major_failure_unix
            .map(|last| elapsed(last, at))
            .into();
        value["seconds_since_last_required_intervention"] = self
            .last_required_intervention_unix
            .map(|last| elapsed(last, at))
            .into();
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn availability_excludes_gap_and_intentional_offline_time() {
        let mut report = Report::default();
        report.start(100, "boot-1");
        report.observed(100, 0, 0, None, Check::Healthy, Counts::default());
        report.observed(110, 10, 10, None, Check::Healthy, Counts::default());
        report.observed(
            1000,
            20,
            10,
            Some(Gap::Sleep),
            Check::Healthy,
            Counts::default(),
        );
        report.observed(1010, 30, 10, None, Check::Healthy, Counts::default());
        report.stop(1011, 31, Counts::default());
        report.start(2000, "boot-2");
        assert_eq!(report.verified_healthy_seconds, 20);
        assert_eq!(report.longest_healthy_seconds, 10);
        assert_eq!(report.continuous_healthy_seconds, 0);
        assert_eq!(report.unobserved_seconds, 1880);
        assert_eq!(report.intentional_shutdowns, 1);
        assert_eq!(report.unexpected_exits, 0);
    }

    #[test]
    fn restart_and_unavailable_probes_create_incidents() {
        let mut report = Report::default();
        report.start(10, "boot");
        report.observed(11, 1, 0, None, Check::Healthy, Counts::default());
        report.observed(16, 6, 5, None, Check::Healthy, Counts::default());
        report.start(20, "boot");
        report.observed(21, 1, 0, None, Check::Unavailable, Counts::default());
        report.observed(26, 6, 5, None, Check::Unavailable, Counts::default());
        report.observed(31, 11, 5, None, Check::Healthy, Counts::default());
        assert_eq!(report.unexpected_exits, 1);
        assert_eq!(report.recovery_failed_attempts, 2);
        assert_eq!(report.recovery_successes, 1);
        assert_eq!(report.mean_time_to_recovery_seconds, Some(11.0));
        assert_eq!(report.major_failure_mtbf_seconds, Some(5.0));
        assert_eq!(report.verified_availability_percent, Some(50.0));
    }
}

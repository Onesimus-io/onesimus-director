// SPDX-License-Identifier: AGPL-3.0-only
// SPDX-FileCopyrightText: 2000-2012 Free Software Foundation Europe e.V.
// SPDX-FileCopyrightText: 2010-2017 Planets Communications B.V.
// SPDX-FileCopyrightText: 2012-2026 Bareos GmbH & Co. KG
// SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
//! FD status command — returns daemon status information.
//!
//! Compatible with C++ bareos-fd status output format.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::config::FdConfig;

/// daemon_start_time (Unix seconds), set once at startup ([`mark_start`]).
static DAEMON_START: OnceLock<i64> = OnceLock::new();

/// NumJobsRun(): jobs that ended since the daemon started.
static JOBS_RUN: AtomicUsize = AtomicUsize::new(0);

/// Records the daemon's start time (main, once).
pub fn mark_start() {
    let _ = DAEMON_START.set(jiff::Timestamp::now().as_second());
}

/// A job ended (its "2800 End Job" went to the Director).
pub fn job_ended() {
    JOBS_RUN.fetch_add(1, Ordering::Relaxed);
}

/// bstrftime_nc(): `%d-%b-%y %H:%M` in local time.
fn time_nc(secs: i64) -> String {
    jiff::Timestamp::from_second(secs).map(|t| t.to_zoned(jiff::tz::TimeZone::system()).strftime("%d-%b-%y %H:%M").to_string())
        .unwrap_or_default()
}

/// Generate status output (same format as C++ FD).
pub fn fd_status(config: &FdConfig) -> String {
    let mut output = String::new();

    // filed/status.cc ListStatusHeader(): version with the build date, the
    // daemon's start time, jobs run and running, the binary info
    output.push_str(&format!(
        "{} Version: {} ({}) {}\n",
        config.name, crate::version::FULL, crate::version::DATE, crate::version::os_info(),
    ));
    let started = *DAEMON_START.get_or_init(|| jiff::Timestamp::now().as_second());
    output.push_str(&format!(
        "Daemon started {}. Jobs: run={} running={}, Onesimus binary\n",
        time_nc(started), JOBS_RUN.load(Ordering::Relaxed), crate::sd::running().len(),
    ));
    output.push_str(&format!(
        " Sizeof: boffset_t=8 size_t={} debug={} trace={} bwlimit={}kB/s\n",
        std::mem::size_of::<usize>(), bareos_bnet::debug::debug_level(), u8::from(bareos_bnet::debug::trace_enabled()),
        commas(config.max_bandwidth_per_job / 1024),
    ));

    output.push('\n');
    output.push_str("Running Jobs:\n");
    output.push_str(&running_jobs());
    output.push_str("====\n\n");
    output.push_str("Terminated Jobs:\n");
    output.push_str("====\n");

    output
}

/// 1234567 -> "1,234,567" (edit_uint64_with_commas).
fn commas(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// ListRunningJobs() of the FD: the data transfers in progress, with the
/// counters the backup publishes (`sd::Progress`).
fn running_jobs() -> String {
    use std::sync::atomic::Ordering::Relaxed;
    let running = crate::sd::running();
    if running.is_empty() {
        return "No Jobs running.\n".to_string();
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let time = |t: u64| jiff::Timestamp::from_second(t as i64)
        .map(|d| d.to_zoned(jiff::tz::TimeZone::system()).strftime("%d-%b-%y %H:%M:%S").to_string()).unwrap_or_default();
    let mut out = String::new();
    for job in running {
        let p = &job.progress;
        let started = p.started.load(Relaxed);
        let bytes = p.bytes.load(Relaxed);
        let rate = bytes / now.saturating_sub(started).max(1);
        out.push_str(&format!("JobId {} Job {} is running.\n", p.job_id.load(Relaxed), job.job));
        out.push_str(&format!("    {} Job started: {}\n", p.kind.lock().unwrap_or_else(|e| e.into_inner()), time(started)));
        out.push_str(&format!("    Files={} Bytes={} Bytes/sec={} Errors={}\n",
            commas(p.files.load(Relaxed)), commas(bytes), commas(rate), p.errors.load(Relaxed)));
        out.push_str(&format!("    Files Examined={}\n", commas(p.files_examined.load(Relaxed))));
        let file = p.current_file.lock().unwrap_or_else(|e| e.into_inner());
        if !file.is_empty() {
            out.push_str(&format!("    Processing file: {file}\n"));
        }
        let updated = p.last_update.load(Relaxed);
        out.push_str(&format!("    Last progress update: {}\n", time(updated)));
        // The age does not depend on the time zones of the FD and the Director.
        out.push_str(&format!("    Seconds since last progress: {}\n", now.saturating_sub(updated)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_separators() {
        assert_eq!(commas(0), "0");
        assert_eq!(commas(999), "999");
        assert_eq!(commas(24506), "24,506");
        assert_eq!(commas(4134111858), "4,134,111,858");
    }

    #[test]
    fn running_job_shows_live_counters() {
        let shared = crate::sd::register("Live.2026-10-27_01.00.00_01", "");
        shared.progress.start(7, "Full Backup");
        shared.progress.update(24506, 4134111858, 25000, 2);
        shared.progress.set_file("/srv/data/file.bin");
        let text = running_jobs();
        crate::sd::unregister("Live.2026-10-27_01.00.00_01");
        assert!(text.contains("JobId 7 Job Live.2026-10-27_01.00.00_01 is running.\n"), "{text}");
        assert!(text.contains("    Full Backup Job started: "), "{text}");
        assert!(text.contains("    Files=24,506 Bytes=4,134,111,858 Bytes/sec="), "{text}");
        assert!(text.contains(" Errors=2\n    Files Examined=25,000\n    Processing file: /srv/data/file.bin\n"), "{text}");
        assert!(text.contains("    Last progress update: "), "{text}");
        assert!(text.contains("    Seconds since last progress: 0\n"), "{text}");
    }
}

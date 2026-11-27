// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
//! `status client` of ofd: the header of filed/status.cc ListStatusHeader (issue #10, side note).
//!
//! The version line carries the build date, "Daemon started" the daemon's start time (not the time of
//! the status request), "run=" the jobs that ended since then.
//!
//! Start: `cargo test -p onesimus-rig --test status_fd -- --ignored`.

#![deny(missing_docs)]

use std::time::Duration;

use onesimus_rig::{Rig, RigOptions};

/// Longest time a job of the rig may take.
const JOB_TIMEOUT: Duration = Duration::from_secs(180);

/// After one backup and a pause of more than a minute, `status client=vfd` shows run=1 and a start time
/// before the pause; the version line ends with the build date in parentheses like the job reports.
#[test]
#[ignore = "needs bareos-sd and initdb: run with --ignored"]
fn status_header_shows_start_time_and_jobs_run() {
    onesimus_rig::build_workspace_binaries().unwrap_or_else(|e| panic!("{e}"));
    let rig = Rig::start(RigOptions::new(40211)).unwrap_or_else(|e| panic!("Gerüst startet nicht: {e}"));
    let backup = rig.run_job("VBackup").unwrap_or_else(|e| panic!("{e}"));
    let row = rig.wait_job(backup, JOB_TIMEOUT).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(row.status, 'T', "{row:?}");
    let first = rig.command("status client=vfd").unwrap_or_else(|e| panic!("{e}"));
    let started = |text: &str| text.lines().find_map(|l| l.strip_prefix("Daemon started "))
        .map(|rest| rest.split(". Jobs:").next().unwrap_or("").to_string()).unwrap_or_else(|| panic!("{text}"));
    // the minute changes at least once
    std::thread::sleep(Duration::from_secs(61));
    let second = rig.command("status client=vfd").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(started(&first), started(&second), "start time follows the request:\n{first}\n{second}");
    assert!(second.contains("Jobs: run=1 running=0, Onesimus binary"), "{second}");
    let version = second.lines().find(|l| l.contains(" Version: ")).unwrap_or_else(|| panic!("{second}"));
    let report = rig.job_log(backup);
    let fd_version = report.lines().find(|l| l.contains("Version:") && l.contains("JobId")).unwrap_or("");
    let date = version.split(['(', ')']).nth(1).unwrap_or("?");
    assert!(fd_version.contains(&format!("({date})")), "status {version:?} vs job report {fd_version:?}");
    assert!(!date.contains("17 October 2026"), "fixed old date: {version}");
}

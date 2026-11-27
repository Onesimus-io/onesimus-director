// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
//! `restore … directory=<dir>/` with odir and with the original bareos-dir in the same rig (issue #10,
//! side note: a directory selection expected only the top-level entries).
//!
//! Measured 27.11.2026: both Directors select the files directly in the directory, not its
//! subdirectories (ua_restore.cc InsertDirIntoFindexList), and restore the same entries; `fileregex=`
//! or the tree (`mark dir`) select a whole subtree.
//!
//! Needs `/usr/sbin/bareos-dir`. Start: `cargo test -p onesimus-rig --test restore_directory_compare -- --ignored --nocapture`.

#![deny(missing_docs)]

use std::path::PathBuf;
use std::time::Duration;

use onesimus_rig::{Rig, RigOptions};

/// Longest time a job of the rig may take.
const JOB_TIMEOUT: Duration = Duration::from_secs(180);

/// Backup, then a restore of the data directory by `directory=`: status, the count lines of the report
/// and the restored paths below the data directory.
fn run(base: u16, director: Option<PathBuf>) -> (char, Vec<String>, Vec<String>) {
    onesimus_rig::build_workspace_binaries().unwrap_or_else(|e| panic!("{e}"));
    let mut options = RigOptions::new(base);
    options.dir_program = director;
    let rig = Rig::start(options).unwrap_or_else(|e| panic!("Gerüst startet nicht: {e}"));
    let backup = rig.run_job("VBackup").unwrap_or_else(|e| panic!("{e}"));
    let row = rig.wait_job(backup, JOB_TIMEOUT).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(row.status, 'T', "{row:?}");
    let command = format!("restore jobid={backup} client=vfd where={} directory={}/ done yes",
        rig.layout.restore.display(), rig.layout.data.display());
    let reply = rig.command(&command).unwrap_or_else(|e| panic!("{e}"));
    let id = onesimus_rig::console::queued_job_id(&reply).unwrap_or_else(|| panic!("no JobId:\n{reply}"));
    let row = rig.wait_job(id, JOB_TIMEOUT).unwrap_or_else(|e| panic!("{e}"));
    let lines = rig.job_log(id).lines()
        .map(|l| l.split_once(": ").map_or(l, |(_, rest)| rest).trim().to_string())
        .filter(|l| l.starts_with("Files Expected") || l.starts_with("Files Restored") || l.contains("mismatch"))
        .collect();
    let root = rig.layout.restored_data();
    let mut paths = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            paths.push(path.strip_prefix(&root).unwrap().display().to_string());
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(path);
            }
        }
    }
    paths.sort();
    (row.status, lines, paths)
}

/// odir selects, expects and restores what bareos-dir does.
#[test]
#[ignore = "needs bareos-dir, bareos-sd and initdb: run with --ignored --nocapture"]
fn directory_restore_like_the_original() {
    let original = run(42301, Some(PathBuf::from("/usr/sbin/bareos-dir")));
    let onesimus = run(42321, None);
    println!("bareos-dir: {original:?}\nodir:       {onesimus:?}");
    assert_eq!(onesimus, original);
}

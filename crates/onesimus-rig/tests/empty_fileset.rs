// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
//! A FileSet without an Include block, as `configure add fileset` creates it
//! (production 29.11.2026: job "repos", JobId 1844, ended "Backup OK" with
//! 0 files). Compatibility log C-106.
//!
//! - bareos-dir (the original, measured 30.11.2026): starts with such a
//!   FileSet, takes `configure add fileset` and `reload`, and ends a backup
//!   of it with "Backup OK", 0 files; the only hint is "FileSet MD5 digest
//!   not found.".
//! - odir (decision of the maintainer, 30.11.2026): the backup ends with an
//!   error (`E`) and says why; `configure add fileset` and `reload` warn;
//!   the MCP tool `configure_update` with `block: "Include"` creates the
//!   missing block, and the job then saves files.
//!
//! Start: `cargo test -p onesimus-rig --test empty_fileset -- --ignored --nocapture --test-threads=1`

#![deny(missing_docs)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use onesimus_rig::console::Console;
use onesimus_rig::{Rig, RigOptions};

/// The assistant profile as shipped.
const PROFILE: &str = include_str!("../../../config/bareos-dir.d/profile/assistant.conf");

/// A rig with the FileSet `Empty` (no Include) and the job `EmptyBackup`.
fn rig(base: u16, director: Option<PathBuf>) -> Rig {
    onesimus_rig::build_workspace_packages(&["odir", "ofd", "oconsole"]).unwrap_or_else(|e| panic!("{e}"));
    let mut options = RigOptions::new(base);
    options.extra_director = vec![
        ("fileset/Empty.conf".into(), "FileSet {\n  Name = Empty\n}\n".into()),
        ("job/EmptyBackup.conf".into(), "Job {\n  Name = EmptyBackup\n  JobDefs = VDefs\n  Type = Backup\n  Level = Full\n  FileSet = Empty\n}\n".into()),
    ];
    // the assistant console only for odir (the MCP part of the odir test)
    if director.is_none() {
        options.extra_director.push(("profile/assistant.conf".into(), PROFILE.into()));
        options.extra_director.push(("console/admin-mcp.conf".into(),
            "Console { Name = admin-mcp; Password = mcp-pw; Profile = assistant }\n".into()));
    }
    options.dir_program = director;
    Rig::start(options).unwrap_or_else(|e| panic!("Director does not start with an empty FileSet: {e}"))
}

/// Runs `job`; (status, files, bytes) and the job log.
fn backup(rig: &Rig, console: &mut Console, job: &str) -> ((char, u64, u64), String) {
    let reply = console.command(&format!("run job={job} yes"), Duration::from_secs(60)).unwrap_or_else(|e| panic!("{e}"));
    let id = onesimus_rig::console::queued_job_id(&reply).unwrap_or_else(|| panic!("no JobId:\n{reply}"));
    let row = rig.wait_job(id, Duration::from_secs(180)).unwrap_or_else(|e| panic!("{e}"));
    let log = rig.job_log(id);
    eprintln!("JobId {id} ({job}): {row:?}\n{log}");
    let counts = rig.catalog().query(&format!("SELECT JobFiles || ' ' || JobBytes FROM Job WHERE JobId = {id}"))
        .unwrap_or_else(|e| panic!("{e}"));
    let mut n = counts.split_whitespace().map(|v| v.parse::<u64>().unwrap_or(u64::MAX));
    ((row.status, n.next().unwrap_or(u64::MAX), n.next().unwrap_or(u64::MAX)), log)
}

/// `configure add fileset name=Added`, a job of it and `reload`: the reply
/// of the `configure add fileset`.
fn add_empty_fileset(console: &mut Console) -> String {
    let step = Duration::from_secs(60);
    let added = console.command("configure add fileset name=Added", step).unwrap_or_else(|e| panic!("{e}"));
    eprintln!("configure add fileset:\n{added}");
    let job = console.command("configure add job name=AddedBackup jobdefs=VDefs type=Backup level=Full fileset=Added", step)
        .unwrap_or_else(|e| panic!("{e}"));
    eprintln!("configure add job:\n{job}");
    let reload = console.command("reload", step).unwrap_or_else(|e| panic!("{e}"));
    eprintln!("reload:\n{reload}");
    added
}

/// `target/debug/oconsole` of this workspace.
fn oconsole() -> PathBuf {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| workspace.join("target"))
        .join("debug").join("oconsole")
}

/// One MCP tool call through `oconsole --mcp` (classic console protocol).
fn mcp_call(rig: &Rig, call: serde_json::Value) -> serde_json::Value {
    let conf = rig.layout.root.join("oconsole.conf");
    std::fs::write(&conf, format!(
        "Director {{\n  Name = bareos-dir\n  Address = 127.0.0.1\n  DirPort = {}\n  Password = \"unused\"\n}}\n\
         Console {{\n  Name = admin\n  Password = \"unused\"\n}}\nConsole {{\n  Name = admin-mcp\n  Password = \"mcp-pw\"\n}}\n",
        rig.ports.dir)).unwrap();
    let mut child = Command::new(oconsole()).arg("-c").arg(&conf).arg("--mcp")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().unwrap_or_else(|e| panic!("oconsole --mcp: {e}"));
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    for message in [
        serde_json::json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "rig", "version": "1"}}}),
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": call}),
    ] {
        writeln!(stdin, "{message}").unwrap();
    }
    stdin.flush().unwrap();
    let mut line = String::new();
    let reply = loop {
        line.clear();
        assert!(stdout.read_line(&mut line).unwrap() > 0, "oconsole ended without a reply");
        let reply: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        if reply["id"] == serde_json::json!(1) {
            break reply;
        }
    };
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    reply
}

/// The original: what bareos-dir does with a FileSet without Include.
#[test]
#[ignore = "needs bareos-dir, bareos-sd and initdb: run with --ignored --nocapture"]
fn bareos_dir_ends_an_empty_fileset_with_backup_ok() {
    let rig = rig(39621, Some(PathBuf::from("/usr/sbin/bareos-dir")));
    let mut console = rig.console().unwrap_or_else(|e| panic!("{e}"));
    let (configured, log) = backup(&rig, &mut console, "EmptyBackup");
    assert_eq!(configured, ('T', 0, 0));
    assert!(log.contains("Warning: FileSet MD5 digest not found."), "{log}");
    let reply = add_empty_fileset(&mut console);
    assert!(!reply.contains("Warning"), "{reply}");
    let (added, _) = backup(&rig, &mut console, "AddedBackup");
    assert_eq!(added, ('T', 0, 0));
}

/// odir: error instead of "Backup OK", warnings, and the MCP repairs the FileSet.
#[test]
#[ignore = "needs bareos-sd and initdb: run with --ignored --nocapture"]
fn odir_ends_an_empty_fileset_with_an_error_and_the_mcp_repairs_it() {
    let rig = rig(39631, None);
    let mut console = rig.console().unwrap_or_else(|e| panic!("{e}"));
    let (configured, log) = backup(&rig, &mut console, "EmptyBackup");
    assert_eq!(configured.0, 'E', "{log}");
    assert_eq!((configured.1, configured.2), (0, 0));
    assert!(log.contains("FileSet \"Empty\" has no Include with a File or Plugin line: nothing to back up."), "{log}");
    assert!(log.contains("*** Backup Error ***"), "{log}");

    let reply = add_empty_fileset(&mut console);
    assert!(reply.contains("Warning: FileSet \"Added\" has no Include with a File or Plugin line"), "{reply}");
    let daemon = std::fs::read_to_string(rig.layout.dir_work.join("daemon.log")).unwrap_or_default();
    assert!(daemon.contains("FileSet \"Added\" has no Include with a File or Plugin line: a backup of it saves nothing"),
        "reload did not warn:\n{daemon}");
    let (added, _) = backup(&rig, &mut console, "AddedBackup");
    assert_eq!(added.0, 'E');

    // the assistant repairs it: configure_update creates the Include block
    let data = rig.layout.data.display().to_string();
    let reply = mcp_call(&rig, serde_json::json!({"name": "configure_update", "arguments": {
        "resource": "fileset", "name": "Added", "block": "Include", "directives": {"File": [data]}}}));
    eprintln!("configure_update: {reply}");
    assert_ne!(reply["result"]["isError"], serde_json::json!(true), "{reply}");
    let show = console.command("show fileset=Added", Duration::from_secs(30)).unwrap_or_else(|e| panic!("{e}"));
    eprintln!("show fileset=Added:\n{show}");
    assert!(show.contains("Include {") && show.contains(&data), "{show}");
    let (repaired, log) = backup(&rig, &mut console, "AddedBackup");
    assert_eq!(repaired.0, 'T', "{log}");
    assert!(repaired.1 > 0, "no files saved: {repaired:?}");
}

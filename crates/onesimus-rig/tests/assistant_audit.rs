// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jörg Bernau <contact@onesimus.io>
//! What the Director records of an AI assistant, end to end: `oconsole --mcp
//! --grpc` (the MCP server an assistant starts) against odir with
//! `Auditing = yes`. Claims of the website page "AI assistants (MCP)",
//! section on logging (docs/wiki/mcp.md):
//!
//! - every audited command of the assistant is an audit line with its
//!   console `admin-mcp` and its client address, also over gRPC;
//! - a command its ACLs refuse is an audited ACL failure;
//! - a configuration change (`configure update` through the editor,
//!   `configure add` writing its file itself) is a Director message with the
//!   console, the resource, old and new sha256 and the file, with or without
//!   auditing.
//!
//! Start: `cargo test -p onesimus-rig --test assistant_audit -- --ignored --nocapture`

#![deny(missing_docs)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use onesimus_rig::{Rig, RigOptions};

/// The assistant profile as shipped.
const PROFILE: &str = include_str!("../../../config/bareos-dir.d/profile/assistant.conf");

/// `target/debug/oconsole` of this workspace.
fn oconsole() -> PathBuf {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(|| workspace.join("target"))
        .join("debug").join("oconsole")
}

/// SHA-256 of the DER form of the PEM certificate `cert` (the pin of
/// `Grpc Fingerprint` in oconsole.conf).
fn fingerprint(cert: &Path) -> String {
    let der = Command::new("openssl").args(["x509", "-outform", "DER", "-in"]).arg(cert).output().expect("openssl runs");
    assert!(der.status.success(), "openssl x509: {}", String::from_utf8_lossy(&der.stderr));
    let mut sha = Command::new("sha256sum").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("sha256sum runs");
    sha.stdin.take().unwrap().write_all(&der.stdout).unwrap();
    let out = sha.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap_or_default().to_string()
}

/// One MCP session over stdio: the requests in order, the replies by id.
fn mcp(conf: &Path, calls: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut child = Command::new(oconsole()).arg("-c").arg(conf).args(["--mcp", "--grpc"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit())
        .spawn().unwrap_or_else(|e| panic!("oconsole --mcp: {e}"));
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut send = |message: serde_json::Value| writeln!(stdin, "{message}").and_then(|_| stdin.flush()).unwrap();
    send(serde_json::json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "rig", "version": "1"}}}));
    send(serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    let mut replies = Vec::new();
    let mut read = |id: u64| -> serde_json::Value {
        let mut line = String::new();
        loop {
            line.clear();
            assert!(stdout.read_line(&mut line).unwrap() > 0, "oconsole ended before reply {id}");
            let reply: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
            if reply["id"] == serde_json::json!(id) {
                return reply;
            }
        }
    };
    read(0);
    for (i, call) in calls.iter().enumerate() {
        let id = i as u64 + 1;
        send(serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": call}));
        replies.push(read(id));
    }
    drop(send);
    let _ = child.kill();
    let _ = child.wait();
    replies
}

/// The Director's records of an assistant session over gRPC.
#[test]
#[ignore = "needs bareos-sd and initdb: run with --ignored --nocapture"]
fn the_director_records_what_the_assistant_does() {
    onesimus_rig::build_workspace_packages(&["odir", "ofd", "oconsole"]).unwrap_or_else(|e| panic!("{e}"));
    let mut options = RigOptions::new(39611);
    options.auditing = true;
    options.dir_grpc = true;
    options.extra_director = vec![
        ("profile/assistant.conf".into(), PROFILE.into()),
        ("console/admin-mcp.conf".into(), "Console { Name = admin-mcp; Password = mcp-pw; Profile = assistant }\n".into()),
    ];
    let rig = Rig::start(options).unwrap_or_else(|e| panic!("Gerüst startet nicht: {e}"));
    let cert = rig.layout.dir_work.join(onesimus_rig::config::DIR_GRPC_CERT);
    // oconsole.conf as on the page: one directive per line
    let conf = rig.layout.root.join("oconsole.conf");
    std::fs::write(&conf, format!(
        "Director {{\n  Name = bareos-dir\n  Address = 127.0.0.1\n  DirPort = {}\n  Password = \"unused\"\n  Grpc = yes\n  \
         Grpc Port = {}\n  Grpc Fingerprint = {}\n}}\nConsole {{\n  Name = admin\n  Password = \"unused\"\n}}\n\
         Console {{\n  Name = admin-mcp\n  Password = \"mcp-pw\"\n}}\n",
        rig.ports.dir, rig.ports.dir_grpc, fingerprint(&cert))).unwrap();

    let replies = mcp(&conf, &[
        serde_json::json!({"name": "list_jobs", "arguments": {"limit": 5}}),
        serde_json::json!({"name": "show", "arguments": {"resource": "schedule"}}),
        serde_json::json!({"name": "run_job", "arguments": {"job": "VBackup"}}),
        serde_json::json!({"name": "configure_update", "arguments": {"resource": "job", "name": "VBackup",
            "directives": {"Description": "changed by the assistant"}}}),
        serde_json::json!({"name": "configure_add", "arguments": {"resource": "client", "name": "assistant-fd",
            "directives": {"Address": "192.0.2.9", "Password": "client-pw"}}}),
    ]);
    for reply in &replies {
        eprintln!("{reply}");
    }
    assert_ne!(replies[0]["result"]["isError"], serde_json::json!(true), "list_jobs: {}", replies[0]);
    assert_eq!(replies[2]["result"]["isError"], serde_json::json!(true), "run_job must be refused: {}", replies[2]);
    assert_ne!(replies[3]["result"]["isError"], serde_json::json!(true), "configure_update: {}", replies[3]);
    assert_ne!(replies[4]["result"]["isError"], serde_json::json!(true), "configure_add: {}", replies[4]);

    let audit = rig.daemon_log("audit");
    let daemon = std::fs::read_to_string(rig.layout.dir_work.join("daemon.log")).unwrap_or_default();
    eprintln!("audit.log:\n{audit}\ndaemon.log (config lines):");
    for line in daemon.lines().filter(|l| l.contains(" config ")) {
        eprintln!("{line}");
    }
    let has = |text: &str, needle: &str| text.lines().any(|l| l.contains(needle));
    assert!(has(&audit, "Console [admin-mcp] from [127.0.0.1] cmdline list jobs"), "list_jobs not audited:\n{audit}");
    assert!(has(&audit, "Console [admin-mcp] from [127.0.0.1] cmdline show schedule"), "show not audited:\n{audit}");
    assert!(has(&audit, "Console [admin-mcp] from [127.0.0.1], Audit acl failure for Command run"),
        "refused run not audited:\n{audit}");
    assert!(daemon.lines().any(|l| l.contains("Console [admin-mcp] config update Job \"VBackup\": old sha256 ")
        && l.contains("new sha256 ") && l.contains("VBackup.conf")), "configuration change not logged:\n{daemon}");
    // `configure add` writes its file itself: the same line
    assert!(daemon.lines().any(|l| l.contains("Console [admin-mcp] config create Client \"assistant-fd\": old sha256 -, new sha256 ")
        && l.contains("assistant-fd.conf")), "configure add not logged:\n{daemon}");
    assert!(has(&audit, "Console [admin-mcp] from [127.0.0.1] cmdline configure add client"), "configure add not audited:\n{audit}");
}

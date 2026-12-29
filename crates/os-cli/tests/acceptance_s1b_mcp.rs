// acceptance: independent
//! Unabhängige Abnahme S1b (OUT-275, AGENT-020): Vorrang von `OPENSPIDER_PRIVATE_TARGETS` für `openspider mcp` (STDIO).
//!
//! Erwartungen ausschließlich aus `docs/spec/06-output-ops.md` OUT-275 (Eingaben „Die Variable bindet auch
//! `openspider mcp`“, Akzeptanzkriterium zur MCP-Konfiguration, Klärungen 2 und 3) und `docs/spec/10-agent-interface.md`
//! AGENT-020 (Verweis 14.12.2026). Ziel ist `localhost:<port>` – ein Hostname, den das System auf Loopback auflöst
//! (der Fixture-Server lauscht auf 127.0.0.1 und ::1). Rechte-Datei `mcp.toml` im eigenen Datenordner.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_s1b_support;
mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use acceptance_s1b_support::{command, plain_site, q_urls, Site, UrlRow, BLOCKED};
use common::Env;
use serde_json::{json, Value};

const WAIT: Duration = Duration::from_secs(60);

struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<String>,
    next: u64,
}

struct Reply {
    is_error: bool,
    text: String,
}

fn write_rights(env: &Env, allow_private: bool) {
    let mut text = String::from("classes = [\"read\", \"crawl\"]\n");
    if allow_private {
        text.push_str("allow_private_targets = true\n");
    }
    std::fs::write(env.home.path().join("mcp.toml"), text).unwrap();
}

fn spawn(env: &Env, envs: &[(&str, &str)]) -> Mcp {
    let mut cmd = command(env);
    cmd.arg("mcp")
        .arg("--allow")
        .arg("read,crawl")
        .arg("--crawl-dir")
        .arg(env.crawls_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("openspider mcp startbar");
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut mcp = Mcp {
        child,
        stdin: Some(stdin),
        rx,
        next: 1,
    };
    let init = mcp.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {},
               "clientInfo": {"name": "abnahme-s1b", "version": "0"}}),
    );
    assert!(init.get("result").is_some(), "initialize: {init}");
    mcp.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    mcp
}

impl Mcp {
    fn send(&mut self, v: &Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .rx
                .recv_timeout(WAIT)
                .unwrap_or_else(|_| panic!("keine Antwort auf {method}"));
            let v: Value = serde_json::from_str(&line).unwrap();
            if v["id"] == json!(id) {
                return v;
            }
        }
    }

    fn call(&mut self, tool: &str, args: Value) -> Reply {
        let v = self.request("tools/call", json!({"name": tool, "arguments": args}));
        let result = v
            .get("result")
            .unwrap_or_else(|| panic!("JSON-RPC-Fehler statt Werkzeugergebnis: {v}"));
        let text = result["content"]
            .as_array()
            .map(|b| {
                b.iter()
                    .filter_map(|x| x["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        Reply {
            is_error: result["isError"] == json!(true),
            text,
        }
    }

    /// Wartet, bis der Crawl einen Endzustand hat.
    fn wait_final(&mut self, id: &str) -> String {
        let start = Instant::now();
        loop {
            let r = self.call("crawl_status", json!({"crawl_id": id}));
            if !r.is_error {
                let v: Value = serde_json::from_str(&r.text).unwrap_or(Value::Null);
                let state = v["summary"]["state"].as_str().unwrap_or("").to_string();
                if matches!(state.as_str(), "Completed" | "Failed" | "Stopped") {
                    return state;
                }
                assert!(
                    start.elapsed() < WAIT,
                    "Crawl {id} endet nicht (zuletzt {state})"
                );
            } else {
                assert!(
                    r.text.starts_with("busy:") && start.elapsed() < WAIT,
                    "crawl_status: {}",
                    r.text
                );
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn close(mut self) {
        drop(self.stdin.take());
        let start = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(20) {
                let _ = self.child.kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.wait();
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn crawl_files(env: &Env) -> Vec<PathBuf> {
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "ospider") {
                    out.push(p);
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&env.crawls_dir(), &mut out);
    out
}

/// `start_crawl` auf `localhost:<port>`; liefert (Antwort, Endzustand, Zeilen) – Zeilen nur, wenn ein Crawl lief.
fn start_localhost(mcp: &mut Mcp, env: &Env, site: &Site) -> (Reply, Option<Vec<UrlRow>>) {
    let url = format!("http://localhost:{}/", site.port());
    let r = mcp.call("start_crawl", json!({"url": url}));
    if r.is_error {
        return (r, None);
    }
    let v: Value = serde_json::from_str(&r.text).unwrap();
    let id = v["summary"]["crawl_id"].as_str().unwrap().to_string();
    mcp.wait_final(&id);
    let files = crawl_files(env);
    assert_eq!(files.len(), 1, "{files:?}");
    let rows = q_urls(&files[0]);
    (r, Some(rows))
}

// Gegenprobe: Mit `allow_private_targets = true` und ohne Variable erreicht der MCP-Crawl die Fixture auf localhost.
// spec: AGENT-020
// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_allow_private_targets_reaches_localhost_without_the_variable() {
    let site = plain_site().await;
    let env = Env::new();
    write_rights(&env, true);
    let s = &site;
    let e = &env;
    let (reply, rows) = tokio::task::block_in_place(|| {
        let mut mcp = spawn(e, &[]);
        let out = start_localhost(&mut mcp, e, s);
        mcp.close();
        out
    });
    assert!(!reply.is_error, "{}", reply.text);
    let rows = rows.unwrap();
    assert!(rows.iter().any(|r| r.status_code == Some(200)), "{rows:#?}");
    assert!(site.total() > 0);
}

// spec: OUT-275
// spec: AGENT-020
// Fundstelle: Eingaben „Die Variable bindet auch `openspider mcp`: Steht sie auf `block`, gilt der Zielschutz für
// MCP-Crawls unabhängig von `allow_private_targets`“; Akzeptanzkriterium „`OPENSPIDER_PRIVATE_TARGETS=block` und
// `allow_private_targets = true` in der MCP-Konfiguration: `start_crawl` auf ein Loopback-Ziel endet als Blocked
// (private target)“; Klärung 2 (MCP-Fehler bei wörtlicher Adresse, sonst Blocked; erfüllt mit einem der beiden
// Ergebnisse und 0 Requests).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn variable_block_binds_mcp_crawls_despite_allow_private_targets() {
    let site = plain_site().await;
    let env = Env::new();
    write_rights(&env, true);
    let (s, e) = (&site, &env);
    let (reply, rows) = tokio::task::block_in_place(|| {
        let mut mcp = spawn(e, &[("OPENSPIDER_PRIVATE_TARGETS", "block")]);
        let out = start_localhost(&mut mcp, e, s);
        mcp.close();
        out
    });
    assert_eq!(site.total(), 0, "{:?}", site.log());
    assert_eq!(site.connections(), 0);
    if let Some(rows) = rows {
        assert!(!rows.is_empty());
        for r in &rows {
            assert_eq!(r.status_code, Some(0), "{rows:#?}");
            assert_eq!(r.status.as_deref(), Some(BLOCKED), "{rows:#?}");
        }
    } else {
        assert!(reply.is_error);
    }
}

// spec: OUT-275
// spec: AGENT-020
// Fundstelle: wie oben, Gegenrichtung: `allow` in der Variable öffnet nichts, was `mcp.toml` sperrt (Standard aus;
// „Verlangt eine der beiden Quellen block, gilt block“).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn variable_allow_does_not_open_mcp_crawls() {
    let site = plain_site().await;
    let env = Env::new();
    write_rights(&env, false);
    let (s, e) = (&site, &env);
    let (reply, rows) = tokio::task::block_in_place(|| {
        let mut mcp = spawn(e, &[("OPENSPIDER_PRIVATE_TARGETS", "allow")]);
        let out = start_localhost(&mut mcp, e, s);
        mcp.close();
        out
    });
    assert_eq!(site.total(), 0, "{:?}", site.log());
    if let Some(rows) = rows {
        for r in &rows {
            assert_eq!(r.status.as_deref(), Some(BLOCKED), "{rows:#?}");
        }
    } else {
        assert!(reply.is_error);
    }
}

/// Startet `openspider mcp` ohne Eingaben und wartet auf das Ende; liefert (Exit-Code, stderr) oder `None`, wenn der
/// Prozess nach 20 s noch läuft.
fn start_and_wait(env: &Env, envs: &[(&str, &str)], close_stdin: bool) -> Option<(i32, String)> {
    let mut cmd = command(env);
    cmd.arg("mcp")
        .arg("--allow")
        .arg("read,crawl")
        .arg("--crawl-dir")
        .arg(env.crawls_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().unwrap();
    let stdin = child.stdin.take();
    if close_stdin {
        drop(stdin);
    } else {
        std::mem::forget(stdin);
    }
    let mut stderr = child.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        let _ = tx.send(s);
    });
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let err = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            return Some((status.code().unwrap_or(-1), err));
        }
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// spec: OUT-275
// Fundstelle: „Ein anderer Wert der Variable (`Block`, `1`, `on`, leer, Tippfehler) ist ein Fehler … Ein Schreibfehler
// schaltet den Schutz also nie stillschweigend ab“; Klärung 3 (die Variable bindet `openspider mcp`). Erwartet: der
// Server startet nicht (Fehler beim Start, Exit-Code ungleich 0), auch solange stdin offen bleibt.
#[test]
fn invalid_variable_values_stop_mcp_at_start() {
    let mut failures = Vec::new();
    for value in ["Block", "1", "on", "", "blok"] {
        let env = Env::new();
        write_rights(&env, true);
        match start_and_wait(&env, &[("OPENSPIDER_PRIVATE_TARGETS", value)], false) {
            Some((code, _)) if code != 0 => {}
            Some((code, err)) => failures.push(format!("{value:?}: exit {code}\n{err}")),
            None => failures.push(format!("{value:?}: Server läuft weiter")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

// spec: OUT-275
// Fundstelle: Klärung 3 „`OPENSPIDER_ALLOW_PRIVATE_HOSTS` wird von `openspider mcp` nicht ausgewertet; ist sie gesetzt,
// steht beim Start ein Hinweis auf stderr“ (Annahme: der Hinweis nennt die Variable).
#[test]
fn mcp_hints_that_the_list_variable_is_ignored() {
    let env = Env::new();
    write_rights(&env, true);
    let base = start_and_wait(&env, &[], true).expect("Server endet nach geschlossenem stdin");
    assert_eq!(base.0, 0, "{}", base.1);
    let env = Env::new();
    write_rights(&env, true);
    let (code, err) = start_and_wait(
        &env,
        &[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", "eigen.test")],
        true,
    )
    .expect("Server endet nach geschlossenem stdin");
    assert_eq!(code, 0, "{err}");
    assert!(
        err.contains("OPENSPIDER_ALLOW_PRIVATE_HOSTS"),
        "kein Hinweis auf stderr:\n{err}\n(ohne Variable:\n{})",
        base.1
    );
}

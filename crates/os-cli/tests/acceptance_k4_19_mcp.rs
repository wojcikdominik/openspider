//! acceptance: independent – Schalter „KI“ ab 1.1 am MCP-Server `openspider mcp` (stdio).
//!
//! Soll laut Spec:
//! - 10 AGENT-042, Nachtrag 01.12.2026 (K4-104), und AGENT-030, Nachtrag 01.12.2026: Die vier KI-Platzhalter
//!   `run_decisions`, `suggest_metadata`, `redirect_mapping`, `internal_link_suggestions` erscheinen in keiner Stellung
//!   des Schalters in `tools/list`; ihr Aufruf wird wie der eines unbekannten Werkzeugs abgelehnt; `tools/list` nennt mit
//!   und ohne Schalter dieselben 17 Werkzeuge. Der Schalter wirkt in 1.1 am MCP-Server nur auf KI-Daten.
//! - 05 UI-004, Nachträge K4-19/K4-89/SCHALTER-N1/N2: KI-Daten (Tabs, Spalten) folgen der Einstellung und ihrem Standard
//!   (an); gespeichertes „aus“ bzw. unlesbare Datei → keine KI-Tabs; maßgeblich ist der Schalter zum Zeitpunkt der
//!   Ausgabe.
//!
//! Alle Klassen sind freigegeben (`--allow read,crawl,write,cost`), damit `tools/list` das volle Angebot zeigt (die
//! Standardfreigabe ist nur `read`, AGENT-003). Datenordner, Home und Crawl-Ordner sind je Test eigene Temp-Verzeichnisse.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use serde_json::{json, Value};

/// Gebaute KI-Werkzeuge; `suggest_metadata` ist noch ein Platzhalter und wird nie angeboten (PLUGIN-N1).
const BUILT_AI_TOOLS: [&str; 3] = [
    "run_decisions",
    "redirect_mapping",
    "internal_link_suggestions",
];
const AI_TOOLS: [&str; 4] = [
    "run_decisions",
    "suggest_metadata",
    "redirect_mapping",
    "internal_link_suggestions",
];
// 05 UI-004, Nachtrag K4-106: in 1.1 drei KI-Tabs (vorher vier mit dem Platzhalter „AI“).
const AI_TABS: [&str; 3] = ["AI Decisions", "AI Suggestions", "AI Search"];
const ANSWER: Duration = Duration::from_secs(60);

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/k4-19-acceptance")
        .join(name)
}

struct Iso {
    root: tempfile::TempDir,
}

impl Iso {
    fn new() -> Iso {
        let iso = Iso {
            root: tempfile::tempdir().unwrap(),
        };
        for d in [iso.home(), iso.user_home(), iso.crawls()] {
            std::fs::create_dir_all(d).unwrap();
        }
        iso
    }
    fn home(&self) -> PathBuf {
        self.root.path().join("data")
    }
    fn user_home(&self) -> PathBuf {
        self.root.path().join("user")
    }
    fn crawls(&self) -> PathBuf {
        self.root.path().join("crawls")
    }
    fn settings(&self) -> PathBuf {
        self.home().join("settings.toml")
    }
    fn server(&self) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_openspider"))
            .arg("mcp")
            .arg("--allow")
            .arg("read,crawl,write,cost")
            .arg("--crawl-dir")
            .arg(self.crawls())
            .env("OPENSPIDER_HOME", self.home())
            .env("HOME", self.user_home())
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .env_remove("OPENSPIDER_LOG")
            .env_remove("RUST_LOG")
            .env_remove("OPENSPIDER_AI_KEY_ANTHROPIC")
            .env_remove("OPENSPIDER_AI_KEY_OPENAI")
            .env_remove("OPENSPIDER_AI_KEY_OPENROUTER")
            .current_dir(self.root.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("openspider mcp startbar");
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
        let mut server = Server {
            child,
            stdin,
            rx,
            next: 1,
        };
        let init = server.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "k4-19-acceptance", "version": "0" }
            }),
        );
        assert!(init.get("result").is_some(), "initialize: {init}");
        server.notify("notifications/initialized");
        server
    }
}

struct Server {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
    next: u64,
}

impl Server {
    fn send(&mut self, msg: &Value) {
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
    }
    fn notify(&mut self, method: &str) {
        self.send(&json!({ "jsonrpc": "2.0", "method": method }));
    }
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let line = self
                .rx
                .recv_timeout(ANSWER)
                .unwrap_or_else(|e| panic!("keine Antwort auf {method}: {e}"));
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                panic!("stdout ohne JSON-RPC: {line}");
            };
            if v.get("id") == Some(&json!(id)) {
                return v;
            }
        }
    }
    fn tools(&mut self) -> BTreeSet<String> {
        let v = self.request("tools/list", json!({}));
        v["result"]["tools"]
            .as_array()
            .unwrap_or_else(|| panic!("tools/list: {v}"))
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    }
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.request("tools/call", json!({ "name": name, "arguments": args }))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// KI-Tab-Namen, die irgendwo in der Antwort als eigener Wert vorkommen (Text der Inhalte wird als JSON gelesen).
fn ai_tab_values(v: &Value) -> BTreeSet<String> {
    fn collect(v: &Value, out: &mut BTreeSet<String>) {
        match v {
            Value::String(s) => {
                if AI_TABS.contains(&s.as_str()) {
                    out.insert(s.clone());
                }
                if let Ok(inner) = serde_json::from_str::<Value>(s) {
                    if inner.is_object() || inner.is_array() {
                        collect(&inner, out);
                    }
                }
                // Text mit eingebettetem JSON-Block (z. B. Datenblock für nicht vertrauenswürdige Inhalte).
                if let (Some(a), Some(b)) = (s.find('{'), s.rfind('}')) {
                    if a < b {
                        if let Ok(inner) = serde_json::from_str::<Value>(&s[a..=b]) {
                            collect(&inner, out);
                        }
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|i| collect(i, out)),
            Value::Object(map) => map.values().for_each(|i| collect(i, out)),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    collect(v, &mut out);
    out
}

fn is_error(v: &Value) -> bool {
    v.get("error").is_some() || v["result"]["isError"] == json!(true)
}

/// Antwort ohne `id` und mit dem Werkzeugnamen ersetzt – zum Vergleich mit der Antwort auf ein unbekanntes Werkzeug.
fn normalized(v: &Value, name: &str) -> String {
    let mut v = v.clone();
    if let Some(m) = v.as_object_mut() {
        m.remove("id");
    }
    v.to_string().replace(name, "<tool>")
}

fn catalog_tabs(server: &mut Server) -> BTreeSet<String> {
    let v = server.call("list_catalog", json!({ "kind": "tabs", "limit": 500 }));
    assert!(!is_error(&v), "list_catalog: {v}");
    ai_tab_values(&v)
}

fn all_ai_tabs() -> BTreeSet<String> {
    AI_TABS.iter().map(|s| s.to_string()).collect()
}

// spec: AGENT-042 [M4]
// spec: AGENT-030 [M4]
// spec: UI-004 [M4]
// acceptance: independent
// `tools/list` in beiden Stellungen (Standard an; gespeichertes „aus“): dieselben 17 Werkzeuge, bei an dazu die gebauten
// KI-Werkzeuge; der Aufruf eines nicht angebotenen KI-Werkzeugs wird wie ein unbekanntes Werkzeug abgelehnt.
#[test]
fn tools_list_offers_the_built_ai_tools_only_when_the_switch_is_on() {
    let on = Iso::new();
    let mut s_on = on.server();
    let tools_on = s_on.tools();

    let off = Iso::new();
    std::fs::write(off.settings(), "[ai_app]\npreview_enabled = false\n").unwrap();
    let mut s_off = off.server();
    let tools_off = s_off.tools();

    assert_eq!(tools_on.len(), 20, "Schalter an: {tools_on:?}");
    assert_eq!(tools_off.len(), 17, "Schalter aus: {tools_off:?}");
    for t in AI_TOOLS {
        assert_eq!(
            tools_on.contains(t),
            BUILT_AI_TOOLS.contains(&t),
            "{t} (an): {tools_on:?}"
        );
        assert!(!tools_off.contains(t), "{t} angeboten (aus)");
    }

    for (server, built) in [(&mut s_on, &BUILT_AI_TOOLS[..]), (&mut s_off, &[])] {
        let unknown = server.call("k419_unknown_tool", json!({}));
        assert!(is_error(&unknown), "unbekanntes Werkzeug: {unknown}");
        for t in AI_TOOLS.into_iter().filter(|t| !built.contains(t)) {
            let v = server.call(t, json!({}));
            assert!(is_error(&v), "{t}: {v}");
            assert_eq!(
                normalized(&v, t),
                normalized(&unknown, "k419_unknown_tool"),
                "{t} wird anders abgelehnt als ein unbekanntes Werkzeug"
            );
        }
    }
}

// spec: UI-004 [M4]
// acceptance: independent
// KI-Tabs im Katalog (`list_catalog kind=tabs`): Standard (leerer Datenordner) und 1.0.x-Datei → alle vier; gespeichertes
// „aus“, unlesbare Datei und nur `settings.toml.broken` → keiner.
#[test]
fn catalog_tabs_follow_the_default_and_the_stored_value() {
    let empty = Iso::new();
    assert_eq!(
        catalog_tabs(&mut empty.server()),
        all_ai_tabs(),
        "Standard an"
    );

    let legacy = Iso::new();
    std::fs::copy(fixture("settings-1.0.4.toml"), legacy.settings()).unwrap();
    assert_eq!(
        catalog_tabs(&mut legacy.server()),
        all_ai_tabs(),
        "1.0.x-Datei"
    );

    let off = Iso::new();
    std::fs::write(off.settings(), "[ai_app]\npreview_enabled = false\n").unwrap();
    assert_eq!(catalog_tabs(&mut off.server()), BTreeSet::new(), "aus");

    let unreadable = Iso::new();
    std::fs::write(unreadable.settings(), "[ai_app\npreview_enabled = = true\n").unwrap();
    assert_eq!(
        catalog_tabs(&mut unreadable.server()),
        BTreeSet::new(),
        "unlesbare Datei"
    );

    let broken = Iso::new();
    std::fs::write(
        broken.home().join("settings.toml.broken"),
        "[ai_app]\npreview_enabled = true\n[[[",
    )
    .unwrap();
    assert_eq!(
        catalog_tabs(&mut broken.server()),
        BTreeSet::new(),
        "nur settings.toml.broken"
    );
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 „Maßgeblich ist der Schalter … zum Zeitpunkt der Ausgabe“ (UI-004 29.11.: Wechsel wirkt ohne Neustart): ein
// laufender Server folgt einem Wechsel der gespeicherten Einstellung in beide Richtungen.
#[test]
fn a_running_server_follows_a_change_of_the_switch_in_both_directions() {
    let iso = Iso::new();
    let mut on_first = iso.server();
    assert_eq!(catalog_tabs(&mut on_first), all_ai_tabs());
    std::fs::write(iso.settings(), "[ai_app]\npreview_enabled = false\n").unwrap();
    assert_eq!(
        catalog_tabs(&mut on_first),
        BTreeSet::new(),
        "an → aus ohne Neustart"
    );
    drop(on_first);

    let mut off_first = iso.server();
    assert_eq!(catalog_tabs(&mut off_first), BTreeSet::new());
    std::fs::write(iso.settings(), "[ai_app]\npreview_enabled = true\n").unwrap();
    assert_eq!(
        catalog_tabs(&mut off_first),
        all_ai_tabs(),
        "aus → an ohne Neustart"
    );
}

/// Crawl der KI-Fixture-Site mit aktiver Bibliotheksfrage `page-type` (ohne KI-Warteschlange: keine KI-Requests),
/// abgelegt als `<crawl_id>.ospider` in `dir`. Liefert die Kennung.
async fn crawl_with_ai_columns(dir: &Path) -> String {
    let mut cfg = os_model::CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.active_questions = vec!["page-type".to_string()];
    let fx = os_engine::testing::crawl_fixture_with(
        "ai/site",
        "http://ai.test/",
        cfg,
        os_engine::testing::test_deps(),
    )
    .await;
    let id = fx
        .file
        .get_meta("crawl_id")
        .unwrap()
        .expect("crawl_id in den Metadaten");
    fx.file.checkpoint_and_truncate().unwrap();
    drop(fx.file);
    std::fs::copy(
        fx.dir.path().join("crawl.ospider"),
        dir.join(format!("{id}.ospider")),
    )
    .unwrap();
    id
}

fn internal_columns(server: &mut Server, crawl_id: &str) -> Vec<String> {
    let v = server.call(
        "list_catalog",
        json!({ "kind": "columns", "tab": "Internal", "crawl_id": crawl_id, "limit": 500 }),
    );
    assert!(!is_error(&v), "list_catalog columns: {v}");
    let text = v.to_string();
    [
        "AI Page Type",
        "AI Page Type Confidence",
        "AI Page Type Status",
    ]
    .into_iter()
    .filter(|c| text.contains(&format!("\\\"{c}\\\"")) || text.contains(&format!("\"{c}\"")))
    .map(str::to_string)
    .collect()
}

// spec: UI-004 [M4]
// spec: AI-036 [M4]
// acceptance: independent
// KI-Spalten (Internal, aktive Frage `page-type`) im Katalog einer Crawl-Datei: Standard → vorhanden; gespeichertes
// „aus“ → keine.
#[tokio::test]
async fn ai_columns_in_the_catalog_follow_the_switch() {
    let on = Iso::new();
    let id = crawl_with_ai_columns(&on.crawls()).await;
    let off = Iso::new();
    std::fs::copy(
        on.crawls().join(format!("{id}.ospider")),
        off.crawls().join(format!("{id}.ospider")),
    )
    .unwrap();
    std::fs::write(off.settings(), "[ai_app]\npreview_enabled = false\n").unwrap();

    let (with, without) = tokio::task::spawn_blocking(move || {
        let with = internal_columns(&mut on.server(), &id);
        let without = internal_columns(&mut off.server(), &id);
        (with, without)
    })
    .await
    .unwrap();
    assert!(
        !with.is_empty(),
        "Standard an: KI-Spalten der aktiven Frage"
    );
    assert_eq!(without, Vec::<String>::new(), "aus: keine KI-Spalten");
}

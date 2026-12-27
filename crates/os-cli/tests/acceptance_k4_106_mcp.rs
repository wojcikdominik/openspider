//! Unabhängige Abnahme K4-106 (Plan-ID M4-F02c), Ausgabeweg MCP-Katalog (`openspider mcp`, stdio).
//!
//! Soll laut Spec:
//! * 05 UI-004, Nachtrag 01.12.2026 (K4-106): `list_catalog` nennt keinen der ausgeblendeten Tabs („AI“), Filter (die
//!   neun von „AI Search“), Bulk-Exporte (Embedding-Vektoren, alle erzeugten Bilder/Audiodateien) und Berichte
//!   (Maßnahmenplan, Zugänglichkeit für KI-Crawler, AI-Search-Übersicht) – in beiden Stellungen des Schalters; mit
//!   Schalter an genau die drei KI-Tabs. Ein `export` eines ausgeblendeten Namens wird abgelehnt wie ein unbekannter Name
//!   und schreibt keine Datei.
//! * 10 AGENT-042, Nachtrag 01.12.2026 (K4-104): `tools/list` nennt mit und ohne Schalter dieselben 17 Werkzeuge.
//!
//! Alle Klassen freigegeben (`--allow read,crawl,write,cost`), Datenordner, Home und Crawl-Ordner je Test eigene
//! Temp-Verzeichnisse, Schlüsselspeicher im Arbeitsspeicher.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use serde_json::{json, Value};

const AI_TAB_IDS: [&str; 4] = ["AI", "AI Decisions", "AI Suggestions", "AI Search"];
/// „AI“ seit 1.2 (INTEG-174).
const OFFERED_AI_TABS: [&str; 4] = AI_TAB_IDS;
const HIDDEN_BULK: [&str; 2] = ["AI:All Generated Images", "AI:All Generated Audio"];
const HIDDEN_REPORTS: [&str; 3] = [
    "AI:Action Plan",
    "AI:AI Crawler Accessibility",
    "AI:AI Search Readiness",
];
const HIDDEN_SEARCH_FILTERS: [&str; 9] = [
    "Blocked For AI Search Bots",
    "Blocked For AI User Fetchers",
    "Blocked For AI Training Only",
    "AI Search Blocked But Training Allowed",
    "Blocked For AI Crawlers By Server",
    "Low Content Without JavaScript",
    "Links Only Via JavaScript",
    "Headings Only Via JavaScript",
    "Structured Data Only Via JavaScript",
];
const ANSWER: Duration = Duration::from_secs(60);

struct Iso {
    root: tempfile::TempDir,
}

impl Iso {
    fn new(on: bool) -> Iso {
        let iso = Iso {
            root: tempfile::tempdir().unwrap(),
        };
        for d in [iso.home(), iso.user_home(), iso.crawls()] {
            std::fs::create_dir_all(d).unwrap();
        }
        if !on {
            std::fs::write(
                iso.home().join("settings.toml"),
                "[ai_app]\npreview_enabled = false\n",
            )
            .unwrap();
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
                "clientInfo": { "name": "k4-106-acceptance", "version": "0" }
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

fn is_error(v: &Value) -> bool {
    v.get("error").is_some() || v["result"]["isError"] == json!(true)
}

/// Alle JSON-Werte einer Antwort, auch aus Text mit eingebettetem JSON (Datenblock für nicht vertrauenswürdige Inhalte).
fn values(v: &Value) -> Vec<Value> {
    fn collect(v: &Value, out: &mut Vec<Value>) {
        out.push(v.clone());
        match v {
            Value::String(s) => {
                if let Ok(inner) = serde_json::from_str::<Value>(s) {
                    if inner.is_object() || inner.is_array() {
                        collect(&inner, out);
                        return;
                    }
                }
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
    let mut out = Vec::new();
    collect(v, &mut out);
    out
}

/// Einträge `items` aller Seiten von `list_catalog` (Blättern mit `cursor`).
fn catalog_items(server: &mut Server, kind: &str, crawl_id: Option<&str>) -> Vec<Value> {
    let mut items = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..50 {
        let mut args = json!({ "kind": kind, "limit": 500 });
        if let Some(id) = crawl_id {
            args["crawl_id"] = json!(id);
        }
        if let Some(c) = &cursor {
            args["cursor"] = json!(c);
        }
        let v = server.call("list_catalog", args);
        assert!(!is_error(&v), "list_catalog {kind}: {v}");
        let all = values(&v);
        let page = all
            .iter()
            .find_map(|x| x.get("items").and_then(Value::as_array).cloned())
            .unwrap_or_else(|| panic!("list_catalog {kind} ohne items: {v}"));
        items.extend(page);
        cursor = all.iter().find_map(|x| {
            x.get("next_cursor")
                .or_else(|| x.get("nextCursor"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
        if cursor.is_none() {
            return items;
        }
    }
    panic!("list_catalog {kind}: zu viele Seiten");
}

fn is_hidden_export(name: &str) -> bool {
    let n = name.to_lowercase();
    HIDDEN_BULK
        .iter()
        .chain(HIDDEN_REPORTS.iter())
        .any(|h| h.to_lowercase() == n)
        || [
            "generated image",
            "generated audio",
            "action plan",
            "crawler accessibility",
            "search readiness",
            "maßnahmenplan",
            "zugänglichkeit",
        ]
        .iter()
        .any(|k| n.contains(k))
}

/// Crawl der KI-Fixture-Site als `<crawl_id>.ospider` in `dir`; liefert die Kennung.
async fn crawl_into(dir: &Path) -> String {
    let fx = os_engine::testing::crawl_fixture_with(
        "ai/site",
        "http://ai.test/",
        os_model::CrawlConfig::default(),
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

fn export_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(export_files(&p));
            } else if p
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x == "csv" || x == "xlsx")
            {
                out.push(p);
            }
        }
    }
    out
}

/// Prüft den Katalog eines Servers (mit bzw. ohne Crawl); `on` = Schalter an.
fn check_catalog(server: &mut Server, crawl_id: Option<&str>, on: bool) -> Vec<String> {
    let mut problems = Vec::new();
    let tabs = catalog_items(server, "tabs", crawl_id);
    let names: Vec<String> = tabs
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect();
    let ai: Vec<String> = names
        .iter()
        .filter(|n| AI_TAB_IDS.contains(&n.as_str()))
        .cloned()
        .collect();
    let want: Vec<String> = if on {
        OFFERED_AI_TABS.iter().map(|s| s.to_string()).collect()
    } else {
        Vec::new()
    };
    if ai != want {
        problems.push(format!("KI-Tabs {ai:?} statt {want:?}"));
    }
    for t in &tabs {
        if t["name"] == json!("AI Search") {
            let filters: Vec<&str> = t["filters"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            for f in HIDDEN_SEARCH_FILTERS {
                if filters.contains(&f) {
                    problems.push(format!("AI Search nennt {f}"));
                }
            }
        }
    }
    // „AI:Embeddings“ seit 1.2 (OUT-069), wie jeder KI-Export nur bei Schalter an.
    let vectors = catalog_items(server, "bulk_exports", crawl_id)
        .iter()
        .any(|v| v == "AI:Embeddings");
    if vectors != on {
        problems.push(format!("bulk_exports nennt AI:Embeddings: {vectors}"));
    }
    for kind in ["reports", "bulk_exports"] {
        for item in catalog_items(server, kind, crawl_id) {
            let name = item
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| item.to_string());
            if is_hidden_export(&name)
                || name.starts_with("AI:All")
                || name.starts_with("AI:Errors")
                || HIDDEN_SEARCH_FILTERS
                    .iter()
                    .any(|f| name == format!("AI Search:{f}"))
            {
                problems.push(format!("{kind} nennt {name}"));
            }
        }
    }
    problems
}

// spec: AGENT-042 [M4]
// spec: UI-004 [M4]
// acceptance: independent
// `tools/list`: aus 17 Werkzeuge, mit Schalter an (Standard) dazu die drei gebauten KI-Werkzeuge (AGENT-030).
#[test]
fn tools_list_adds_only_the_ai_tools_with_the_switch_on() {
    // Der Server liest den Schalter bei jedem Aufruf: Die Einstellungsdatei muss bis zum Ende bestehen.
    let (iso_on, iso_off) = (Iso::new(true), Iso::new(false));
    let (mut on, mut off) = (iso_on.server(), iso_off.server());
    let a = on.tools();
    let b = off.tools();
    assert_eq!(b.len(), 17, "aus: {b:?}");
    let added: Vec<_> = a.iter().filter(|t| !b.contains(*t)).collect();
    assert_eq!(added.len(), 3, "an: {a:?}");
    assert_eq!(a.len(), 20, "an: {a:?}");
}

// spec: UI-004 [M4]
// acceptance: independent
// `list_catalog` (Tabs mit Filtern, Berichte, Bulk-Exporte) ohne und mit Crawl-Datei, Schalter an und aus: kein
// ausgeblendeter Eintrag; mit Schalter an genau die vier KI-Tabs, ohne Schalter keiner.
#[tokio::test]
async fn list_catalog_names_no_hidden_entry_in_both_positions() {
    let mut problems = Vec::new();
    for on in [true, false] {
        let iso = Iso::new(on);
        let id = crawl_into(&iso.crawls()).await;
        let found = tokio::task::spawn_blocking(move || {
            let mut server = iso.server();
            let mut p = check_catalog(&mut server, None, on);
            p.extend(check_catalog(&mut server, Some(&id), on));
            p
        })
        .await
        .unwrap();
        problems.extend(
            found
                .into_iter()
                .map(|p| format!("Schalter {}: {p}", if on { "an" } else { "aus" })),
        );
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

// spec: UI-004 [M4]
// spec: OUT-203
// acceptance: independent
// `export` eines ausgeblendeten Namens (Schalter an): abgelehnt wie ein unbekannter Name (Fehler, gleicher Wortlaut bis
// zum Namen), keine CSV-/XLSX-Datei irgendwo im isolierten Baum.
#[tokio::test]
async fn export_of_a_hidden_name_is_rejected_like_an_unknown_name() {
    let iso = Iso::new(true);
    let id = crawl_into(&iso.crawls()).await;
    let iso = tokio::task::spawn_blocking(move || {
        let mut server = iso.server();
        let text = |v: &Value| -> String {
            v["result"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
                + v["error"]["message"].as_str().unwrap_or("")
        };
        let cases: Vec<(&str, Vec<&str>, &str)> = vec![
            ("bulk", HIDDEN_BULK.to_vec(), "AI:K4106 Unknown Export"),
            ("report", HIDDEN_REPORTS.to_vec(), "AI:K4106 Unknown Report"),
            (
                "tab",
                vec![
                    "AI Search:Blocked For AI Search Bots",
                    "AI Search:Structured Data Only Via JavaScript",
                ],
                "AI Search:K4106 Unknown Filter",
            ),
        ];
        for (kind, hidden, unknown) in cases {
            let reference = server.call(
                "export",
                json!({"crawl_id": id, "kind": kind, "name": unknown, "format": "csv"}),
            );
            assert!(is_error(&reference), "{kind} {unknown}: {reference}");
            let reference_text = text(&reference);
            let prefix = reference_text
                .find(unknown)
                .map(|i| reference_text[..i].to_string())
                .unwrap_or_else(|| panic!("Meldung ohne Namen: {reference}"));
            let prefix = prefix.rsplit('\n').next().unwrap_or("").to_string();
            for name in hidden {
                let v = server.call(
                    "export",
                    json!({"crawl_id": id, "kind": kind, "name": name, "format": "csv"}),
                );
                assert!(is_error(&v), "{kind} {name} exportiert: {v}");
                assert!(
                    text(&v).contains(&format!("{prefix}{name}")),
                    "{kind} {name}: anders abgelehnt als ein unbekannter Name ({prefix:?}): {v}"
                );
            }
        }
        drop(server);
        iso
    })
    .await
    .unwrap();
    assert_eq!(
        export_files(iso.root.path()),
        Vec::<PathBuf>::new(),
        "Exportdateien"
    );
}

//! Unabhängige Abnahme M4-F02b (Binary `openspider-mcp`, JSON-RPC über STDIO): Schalter „KI (Vorschau)“ aus gilt für die
//! MCP-Werkzeuge (05 UI-004, Nachtrag 29.11.2026, K4-89): `crawl_overview`, `list_issues`, `query_urls` (KI-Tab →
//! Fehler „unbekannter Tab“), `url_details`, `export`, `list_catalog`; maßgeblich ist der Schalter zum Zeitpunkt der
//! Ausgabe (Wechsel ohne Neustart des Servers); die Crawl-Datei bleibt byteweise unverändert.
//!
//! Erwartungen ausschließlich aus der Spec. Fixture: `tests/fixtures/ai/f02b-acceptance/crawls/` (zwei Crawls der Site
//! `f-ai.test`, in der App bei Schalter an mit Tab „AI Search“, llms.txt-Marken und gespeicherter Auswertung AI-121);
//! der Test arbeitet auf Kopien im eigenen Datenordner.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_openspider-mcp");
const START: &str = "http://f-ai.test/";

fn repo_file(rel: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

fn set_switch(home: &Path, on: bool) {
    let mut s = os_model::settings::AppSettings::load(home).unwrap_or_default();
    s.ai_app.preview_enabled = on;
    s.save(home).unwrap();
}

struct Home {
    dir: tempfile::TempDir,
    previous: PathBuf,
    current: PathBuf,
    exports: PathBuf,
}

/// Datenordner mit beiden Fixture-Crawls in `crawls/`, Exportordner, Schalter `on`.
fn home(on: bool) -> Home {
    let dir = tempfile::tempdir().unwrap();
    let crawls = dir.path().join("crawls");
    std::fs::create_dir_all(&crawls).unwrap();
    let mut paths = Vec::new();
    for name in ["previous", "current"] {
        let dest = crawls.join(format!("{name}.ospider"));
        std::fs::copy(
            repo_file(&format!(
                "tests/fixtures/ai/f02b-acceptance/crawls/{name}.ospider"
            )),
            &dest,
        )
        .unwrap();
        paths.push(dest);
    }
    let exports = dir.path().join("exports");
    std::fs::create_dir_all(&exports).unwrap();
    let mut s = os_model::settings::AppSettings::default();
    s.export.directory = Some(exports.display().to_string());
    s.save(dir.path()).unwrap();
    set_switch(dir.path(), on);
    Home {
        dir,
        previous: paths[0].clone(),
        current: paths[1].clone(),
        exports,
    }
}

fn crawl_id(path: &Path) -> String {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    f.meta().unwrap().crawl_id.to_string()
}

struct Server {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    rx: mpsc::Receiver<String>,
    next: i64,
}

impl Server {
    fn start(home: &Path, args: &[&str]) -> Server {
        let mut child = Command::new(BIN)
            .args(args)
            .env("OPENSPIDER_HOME", home)
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .env_remove("OPENSPIDER_LOG")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("openspider-mcp startet");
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
        let mut s = Server {
            child,
            stdin,
            rx,
            next: 1,
        };
        s.request(
            "initialize",
            json!({"protocolVersion": "2025-11-25", "capabilities": {},
                   "clientInfo": {"name": "f02b-abnahme", "version": "0"}}),
        );
        writeln!(
            s.stdin,
            "{}",
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        )
        .unwrap();
        s
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        writeln!(
            self.stdin,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
        )
        .unwrap();
        self.stdin.flush().unwrap();
        loop {
            let line = self
                .rx
                .recv_timeout(Duration::from_secs(120))
                .expect("Antwort auf stdout");
            let v: Value = serde_json::from_str(&line).expect("JSON-RPC");
            if v["id"].as_i64() == Some(id) {
                return v;
            }
        }
    }

    /// Ergebnis eines Werkzeugaufrufs (`result`, bei Protokollfehler die ganze Antwort).
    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let v = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        v.get("result").cloned().unwrap_or(v)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn is_error(v: &Value) -> bool {
    v["isError"] == json!(true) || v.get("error").is_some()
}

/// Fundstellen von KI-Tabs, ihren Filtern und Issues in einem Antworttext.
fn ai_mentions(text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for n in [
        "AI Search",
        "AI Decisions",
        "AI Suggestions",
        "llms.txt",
        "\"AI\"",
        "\"AI:",
        "\\\"AI\\\"",
        "\\\"AI:",
    ] {
        let mut rest = text;
        while let Some(i) = rest.find(n) {
            let mut from = i.saturating_sub(60);
            while !rest.is_char_boundary(from) {
                from -= 1;
            }
            let mut to = (i + n.len() + 60).min(rest.len());
            while !rest.is_char_boundary(to) {
                to += 1;
            }
            hits.push(rest[from..to].to_string());
            rest = &rest[i + n.len()..];
        }
    }
    hits
}

fn assert_no_ai(what: &str, answer: &Value) {
    let hits = ai_mentions(&answer.to_string());
    assert!(
        hits.is_empty(),
        "{what}: KI-Inhalte bei Schalter „KI (Vorschau)“ aus (05 UI-004, K4-89): {hits:#?}"
    );
}

/// Antworten der im Kriterium genannten Werkzeuge plus `export`. `compare_crawls` prüft
/// `acceptance_f02b_mcp_tools.rs` im Prozess: über STDIO kürzt der Server die Antwort bei 50 000 Zeichen vor den
/// KI-Tabs (letzte Tabs der Reihenfolge), ein Fehlen wäre dort kein Beleg.
fn answers(s: &mut Server, h: &Home, step: &str) -> Vec<(&'static str, Value)> {
    let id = crawl_id(&h.current);
    vec![
        (
            "crawl_overview",
            s.call("crawl_overview", json!({"crawl_id": id})),
        ),
        (
            "list_issues",
            s.call("list_issues", json!({"crawl_id": id, "limit": 500})),
        ),
        (
            "url_details",
            s.call("url_details", json!({"crawl_id": id, "url": START})),
        ),
        (
            "export",
            s.call(
                "export",
                json!({"crawl_id": id, "kind": "report", "name": "Crawl Overview", "format": "csv",
                       "path": format!("{step}/crawl_overview.csv")}),
            ),
        ),
    ]
}

fn exported(h: &Home, step: &str) -> Value {
    let p = h.exports.join(step).join("crawl_overview.csv");
    Value::String(std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
}

fn check(s: &mut Server, h: &Home, on: bool, step: &str) {
    let id = crawl_id(&h.current);
    for (tool, answer) in answers(s, h, step) {
        assert!(!is_error(&answer), "{step}: {tool} scheitert: {answer}");
        if on {
            assert!(
                answer.to_string().contains("AI Search") || tool == "export",
                "{step}: {tool} nennt „AI Search“ bei Schalter an: {answer}"
            );
        } else {
            assert_no_ai(&format!("{step}: {tool}"), &answer);
        }
    }
    let file = exported(h, step);
    let issues = s.call("list_issues", json!({"crawl_id": id, "limit": 500}));
    let query = s.call(
        "query_urls",
        json!({"crawl_id": id, "tab": "AI Search", "filter": "All"}),
    );
    if on {
        assert!(
            file.to_string().contains("AI Search"),
            "{step}: Export mit „AI Search“"
        );
        assert!(
            issues.to_string().contains("Invalid llms.txt"),
            "{step}: list_issues mit `Invalid llms.txt`: {issues}"
        );
        assert!(
            !is_error(&query),
            "{step}: query_urls „AI Search“ gültig: {query}"
        );
        assert!(
            query.to_string().contains("f-ai.test"),
            "{step}: Zeilen der Grundmenge: {query}"
        );
    } else {
        assert_no_ai(&format!("{step}: exportierte Datei"), &file);
        assert!(
            is_error(&query),
            "{step}: query_urls „AI Search“ muss scheitern: {query}"
        );
        assert!(
            query.to_string().contains("Unbekannter Tab"),
            "{step}: Fehler für einen unbekannten Tab: {query}"
        );
        // Nennt der Fehler gültige Tabs oder Vorschläge, ist kein KI-Tab darunter.
        let text = query.to_string();
        if let Some(i) = text.find("Gültige Tabs") {
            assert_no_ai(
                &format!("{step}: Liste gültiger Tabs im Fehler"),
                &Value::String(text[i..].to_string()),
            );
        }
    }
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89, Kriterium „MCP“ (wörtlich): Schalter aus, Crawl-Datei mit Tab „AI Search“ und llms.txt-Marken: `crawl_overview`
// und `list_issues` nennen keinen KI-Tab und kein KI-Issue; `query_urls` mit einem KI-Tab liefert den Fehler für einen
// unbekannten Tab; mit Schalter an sind sie enthalten bzw. gültig. Mitgeprüft: `url_details`, `export`.
#[test]
fn tools_follow_the_switch_off_and_on() {
    for on in [false, true] {
        let h = home(on);
        let mut s = Server::start(h.dir.path(), &["--allow", "write"]);
        check(&mut s, &h, on, if on { "an" } else { "aus" });
    }
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 „maßgeblich ist der Schalter zum Zeitpunkt der Ausgabe“: ein laufender Server folgt dem Wechsel aus → an → aus
// ohne Neustart. Die Crawl-Dateien sind danach byteweise unverändert.
#[test]
fn running_server_follows_the_switch_without_restart_and_leaves_the_file_unchanged() {
    let h = home(false);
    let bytes_before = (
        std::fs::read(&h.current).unwrap(),
        std::fs::read(&h.previous).unwrap(),
    );
    let mut s = Server::start(h.dir.path(), &["--allow", "write"]);
    for (step, on) in [("schritt1", false), ("schritt2", true), ("schritt3", false)] {
        set_switch(h.dir.path(), on);
        check(&mut s, &h, on, step);
    }
    drop(s);
    let bytes_after = (
        std::fs::read(&h.current).unwrap(),
        std::fs::read(&h.previous).unwrap(),
    );
    assert!(
        bytes_before == bytes_after,
        "Crawl-Dateien byteweise unverändert"
    );
}

// spec: UI-004 [M4]
// acceptance: independent
// Vollständigkeit (Punkt 6): `list_catalog` zählt Tabs auf. Schalter aus → weder die Liste (`kind: tabs`) noch die
// Fehlermeldung für ein fehlendes `tab` bei `kind: columns` nennt einen KI-Tab (mit und ohne `crawl_id`).
#[test]
fn list_catalog_names_no_ai_tab_when_off() {
    let h = home(false);
    let id = crawl_id(&h.current);
    let mut s = Server::start(h.dir.path(), &[]);
    let tabs = s.call("list_catalog", json!({"kind": "tabs", "crawl_id": id}));
    assert!(!is_error(&tabs), "{tabs}");
    assert_no_ai("list_catalog tabs", &tabs);
    for args in [
        json!({"kind": "columns"}),
        json!({"kind": "columns", "crawl_id": id}),
    ] {
        let answer = s.call("list_catalog", args.clone());
        assert!(is_error(&answer), "ohne tab: Fehler erwartet: {answer}");
        let text = answer.to_string();
        assert!(
            !["AI Search", "AI Decisions", "AI Suggestions"]
                .iter()
                .any(|n| text.contains(n))
                && !text.contains(", AI,")
                && !text.contains(", AI\""),
            "list_catalog {args}: Fehlermeldung nennt KI-Tabs bei Schalter aus: {text}"
        );
    }
}

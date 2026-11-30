//! Unabhängige Abnahme M4-F02b (Binary `openspider`, echte Läufe): Schalter „KI (Vorschau)“ aus gilt für alle Wege der
//! Kommandozeile (05 UI-004, Nachtrag 29.11.2026, K4-89): Reports wie „Crawl Overview“, Issues-Export, weitere Reports
//! mit Tab-/Issue-Aufzählung, Stapel/Preset, Segment-Exporte, Vergleich zweier Crawls; ausdrücklich genannte KI-Namen
//! nach OUT-203; der Export des MCP-Servers (`openspider mcp`, STDIO) gleicht dem der Kommandozeile byteweise.
//!
//! Erwartungen ausschließlich aus der Spec. Fixture: `tests/fixtures/ai/f02b-acceptance/crawls/` (zwei Crawls der Site
//! `f-ai.test`, in der App bei Schalter an mit Tab „AI Search“, llms.txt-Marken und gespeicherter Auswertung AI-121);
//! die Tests arbeiten auf Kopien im eigenen Datenordner.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_f02b_support;
mod common;

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

use acceptance_f02b_support::*;
use common::{read_csv, Env, Run};
use serde_json::{json, Value};

/// Umgebung mit beiden Fixture-Crawls in der Crawl-Verwaltung; Schalter zunächst aus (Standard).
fn env_with_crawls() -> (Env, PathBuf, PathBuf) {
    let env = Env::new();
    set_switch(env.home.path(), false);
    let (previous, current) = install_crawls(env.home.path());
    (env, previous, current)
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn run(env: &Env, on: bool, list: Vec<String>) -> Run {
    set_switch(env.home.path(), on);
    env.run(&list)
}

fn out(env: &Env, name: &str) -> PathBuf {
    env.work.path().join(name)
}

/// `--load-crawl <file> <extra…> --output-folder <dir>`, Exit 0, Rückgabe Text aller Ausgabedateien.
fn load_export(env: &Env, on: bool, file: &Path, extra: &[&str], dir: &str) -> String {
    let mut list = vec!["--load-crawl".to_string(), file.display().to_string()];
    list.extend(args(extra));
    list.extend([
        "--output-folder".to_string(),
        out(env, dir).display().to_string(),
    ]);
    let r = run(env, on, list);
    assert_eq!(r.code, 0, "{}", r.dump());
    dir_text(&out(env, dir))
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89, Kriterium „Kommandozeile“ (wörtlich): Schalter aus, Crawl-Datei mit Tab „AI Search“ und llms.txt-Marken einer
// Prüfung bei Schalter an: `--save-report "Crawl Overview"` und `--bulk-export "Issues:All Issues"` enthalten keinen
// KI-Tab und kein KI-Issue; mit Schalter an sind „AI Search“ und das Issue `Invalid llms.txt` enthalten. Dazu: aus →
// an → aus an derselben Datei; die KI-Daten der Datei bleiben unverändert und sind nach dem Einschalten wieder
// sichtbar.
#[test]
fn crawl_overview_and_all_issues_follow_the_switch() {
    let (env, _, current) = env_with_crawls();
    let before = stored_ai(&current);
    let extra = [
        "--save-report",
        "Crawl Overview",
        "--bulk-export",
        "Issues:All Issues",
    ];
    let off = load_export(&env, false, &current, &extra, "aus1");
    assert!(
        find_file(&out(&env, "aus1"), "crawl_overview.csv").is_some(),
        "crawl_overview.csv fehlt: {off}"
    );
    assert!(
        find_file(&out(&env, "aus1"), "issues_overview.csv").is_some(),
        "issues_overview.csv fehlt"
    );
    assert_no_ai("CLI Crawl Overview + All Issues, Schalter aus", &off);
    let on = load_export(&env, true, &current, &extra, "an");
    assert_has_ai("CLI Crawl Overview + All Issues, Schalter an", &on, true);
    let on_overview =
        std::fs::read_to_string(find_file(&out(&env, "an"), "crawl_overview.csv").unwrap())
            .unwrap();
    assert!(
        on_overview.contains("AI Search"),
        "Crawl Overview mit „AI Search“"
    );
    let off2 = load_export(&env, false, &current, &extra, "aus2");
    assert_no_ai("CLI, wieder aus", &off2);
    assert_eq!(
        stored_ai(&current),
        before,
        "KI-Daten der Datei unverändert"
    );
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 „jede Ausgabe, die Tabs, Filter, Zähler oder Issues aufzählt“: die Reports der Seitenleiste („Sidebar:Overview“,
// „Sidebar:Issues“, „Sidebar:Segments“).
#[test]
fn sidebar_reports_follow_the_switch() {
    let (env, _, current) = env_with_crawls();
    let extra = [
        "--save-report",
        "Sidebar:Overview",
        "--save-report",
        "Sidebar:Issues",
        "--save-report",
        "Sidebar:Segments",
    ];
    let off = load_export(&env, false, &current, &extra, "aus");
    assert_no_ai("CLI Sidebar-Reports, Schalter aus", &off);
    let on = load_export(&env, true, &current, &extra, "an");
    assert_has_ai("CLI Sidebar-Reports, Schalter an", &on, true);
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 „Stapel und Presets“: `--export-preset` (Multi-Export-Vorlage) mit Crawl Overview, Issues und Sidebar:Issues.
#[test]
fn export_preset_follows_the_switch() {
    let (env, _, current) = env_with_crawls();
    let preset = env.work.path().join("f02b.ospreset");
    std::fs::write(
        &preset,
        "name = \"F02b\"\nsingleWorkbook = false\nskipEmpty = false\n\n[[items]]\nkind = \"report\"\nname = \"Crawl Overview\"\n\n[[items]]\nkind = \"bulk\"\nname = \"Issues:All Issues\"\n\n[[items]]\nkind = \"report\"\nname = \"Sidebar:Issues\"\n",
    )
    .unwrap();
    let p = preset.display().to_string();
    let off = load_export(&env, false, &current, &["--export-preset", &p], "aus");
    assert!(
        off.contains("crawl_overview"),
        "Preset schreibt Crawl Overview: {off}"
    );
    assert_no_ai("CLI --export-preset, Schalter aus", &off);
    let on = load_export(&env, true, &current, &["--export-preset", &p], "an");
    assert_has_ai("CLI --export-preset, Schalter an", &on, true);
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 für Exporte mit `--segment` (gespeichertes Segment `Alle` und `all`).
#[test]
fn segment_exports_follow_the_switch() {
    let (env, _, current) = env_with_crawls();
    for (i, segment) in ["Alle", "all"].iter().enumerate() {
        let extra = [
            "--segment",
            segment,
            "--save-report",
            "Crawl Overview",
            "--bulk-export",
            "Issues:All Issues",
            "--save-report",
            "Sidebar:Issues",
        ];
        let off = load_export(&env, false, &current, &extra, &format!("aus{i}"));
        assert!(
            off.contains("segment"),
            "Segment-Dateien erwartet (--segment {segment}): {}",
            off.chars().take(500).collect::<String>()
        );
        assert_no_ai(&format!("CLI --segment {segment}, Schalter aus"), &off);
        let on = load_export(&env, true, &current, &extra, &format!("an{i}"));
        assert_has_ai(&format!("CLI --segment {segment}, Schalter an"), &on, true);
    }
}

fn compare_export(
    env: &Env,
    on: bool,
    previous: &Path,
    current: &Path,
    extra: &[&str],
    dir: &str,
) -> String {
    let mut list = vec![
        "--crawl-comparison".to_string(),
        previous.display().to_string(),
        current.display().to_string(),
    ];
    list.extend(args(extra));
    list.extend([
        "--output-folder".to_string(),
        out(env, dir).display().to_string(),
    ]);
    let r = run(env, on, list);
    assert_eq!(r.code, 0, "{}", r.dump());
    dir_text(&out(env, dir))
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 „Vergleich“: `--crawl-comparison` zweier Crawls, „Crawl Overview“ im Vergleichsmodus.
#[test]
fn crawl_comparison_overview_follows_the_switch() {
    let (env, previous, current) = env_with_crawls();
    let extra = ["--save-report", "Crawl Overview"];
    let off = compare_export(&env, false, &previous, &current, &extra, "aus");
    assert!(
        off.contains("Current"),
        "Vergleichs-Overview erwartet: {}",
        off.chars().take(300).collect::<String>()
    );
    assert_no_ai("CLI --crawl-comparison Crawl Overview, Schalter aus", &off);
    let on = compare_export(&env, true, &previous, &current, &extra, "an");
    assert_has_ai(
        "CLI --crawl-comparison Crawl Overview, Schalter an",
        &on,
        false,
    );
}

// spec: UI-004 [M4]
// acceptance: independent
// Vollständigkeit (Punkt 6): im Vergleichsmodus weitere Reports mit Tab-/Issue-Aufzählung („Sidebar:Overview“,
// „Sidebar:Issues“), auch mit `--segment all`.
#[test]
fn crawl_comparison_sidebar_reports_follow_the_switch() {
    let (env, previous, current) = env_with_crawls();
    let extra = [
        "--save-report",
        "Sidebar:Overview",
        "--save-report",
        "Sidebar:Issues",
    ];
    let off = compare_export(&env, false, &previous, &current, &extra, "aus");
    assert_no_ai("CLI --crawl-comparison Sidebar-Reports, Schalter aus", &off);
    let on = compare_export(&env, true, &previous, &current, &extra, "an");
    assert_has_ai(
        "CLI --crawl-comparison Sidebar-Reports, Schalter an",
        &on,
        true,
    );
    let seg = ["--segment", "all", "--save-report", "Sidebar:Issues"];
    let off = compare_export(&env, false, &previous, &current, &seg, "aus-seg");
    assert_no_ai(
        "CLI --crawl-comparison --segment all Sidebar:Issues, Schalter aus",
        &off,
    );
}

/// stderr ohne die Zeilen, die nur die Eingabe wiederholen (der genannte Name selbst darf vorkommen).
fn stderr_without_input(run: &Run, input: &str) -> String {
    run.stderr.replace(input, "<EINGABE>")
}

// spec: OUT-203
// spec: UI-004 [M4]
// acceptance: independent
// Regressionswächter (OUT-203, OS-Festlegung Schalter „KI (Vorschau)“, schon vor dem Paket umgesetzt): bei Schalter aus
// sind ausdrücklich genannte KI-Namen unbekannt – Exit-Code 2 vor jeder Ausgabe, Meldung für einen unbekannten Namen,
// weder Vorschlag noch Liste nennt einen KI-Namen. Zeitreihen-Kennzahl eines KI-Tabs (`--export-custom-summary`) →
// Meldung für einen unbekannten Namen (nicht „noch nicht unterstützt“). Schalter an: der Tab-Export ist gültig.
#[test]
fn ai_names_are_unknown_when_off_and_valid_when_on() {
    let (env, _, current) = env_with_crawls();
    let file = current.display().to_string();
    for (flag, name) in [
        ("--export-tabs", "AI Search:All"),
        ("--export-tabs", "AI Search:Invalid llms.txt"),
        ("--save-report", "AI:AI Crawler Access"),
        ("--export-custom-summary", "AI Search:All"),
    ] {
        let dir = out(&env, "unbekannt");
        let r = run(
            &env,
            false,
            args(&[
                "--load-crawl",
                &file,
                flag,
                name,
                "--output-folder",
                &dir.display().to_string(),
            ]),
        );
        assert_eq!(r.code, 2, "{flag} {name}: {}", r.dump());
        assert!(
            r.stderr.to_ascii_lowercase().contains("unknown"),
            "{flag} {name}: Meldung für einen unbekannten Namen: {}",
            r.dump()
        );
        assert!(
            !r.stderr.contains("noch nicht unterstützt"),
            "{flag} {name}: bei Schalter aus gilt der Name als unbekannt: {}",
            r.dump()
        );
        assert_no_ai(
            &format!("{flag} {name}: Vorschlag/Liste"),
            &stderr_without_input(&r, name),
        );
        assert!(
            common::file_names(&dir).is_empty(),
            "{flag} {name}: keine Ausgabe bei Exit 2"
        );
    }
    let text = load_export(
        &env,
        true,
        &current,
        &["--export-tabs", "AI Search:All"],
        "an",
    );
    let path = find_file(&out(&env, "an"), "ai_search_all.csv")
        .unwrap_or_else(|| panic!("ai_search_all.csv fehlt: {text}"));
    assert!(
        read_csv(&path).len() > 1,
        "Tab „AI Search“ mit Grundmenge bei Schalter an"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// MCP über STDIO (`openspider mcp`) gegen die Kommandozeile

struct Mcp {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    rx: mpsc::Receiver<String>,
    next: i64,
}

impl Mcp {
    fn start(env: &Env, extra: &[&str]) -> Mcp {
        let mut cmd = env.command();
        cmd.arg("mcp").args(extra);
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("openspider mcp startet");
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
        let mut m = Mcp {
            child,
            stdin,
            rx,
            next: 1,
        };
        m.request("initialize", json!({"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "f02b-abnahme", "version": "0"}}));
        writeln!(
            m.stdin,
            "{}",
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        )
        .unwrap();
        m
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

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        self.request("tools/call", json!({"name": name, "arguments": arguments}))
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 (MCP-Werkzeug `export` und Kommandozeile bei gleicher Schalterstellung): „Crawl Overview“ aus `export` des
// STDIO-Servers ist byteweise gleich `--save-report "Crawl Overview"` derselben Datei – Schalter aus (ohne KI) und an
// (mit KI). Der laufende Server folgt dabei dem Schalterwechsel ohne Neustart.
#[test]
fn mcp_export_equals_the_cli_report_bytewise_in_both_switch_states() {
    let (env, _, current) = env_with_crawls();
    let exports = env.work.path().join("exports");
    std::fs::create_dir_all(&exports).unwrap();
    let mut s = os_model::settings::AppSettings::load(env.home.path()).unwrap();
    s.export.directory = Some(exports.display().to_string());
    s.save(env.home.path()).unwrap();
    let id = crawl_id(&current);
    let mut mcp = Mcp::start(&env, &["--allow", "write"]);
    for (i, on) in [false, true, false].into_iter().enumerate() {
        set_switch(env.home.path(), on);
        let target = format!("mcp{i}/crawl_overview.csv");
        let answer = mcp.call(
            "export",
            json!({"crawl_id": id, "kind": "report", "name": "Crawl Overview", "format": "csv", "path": target}),
        );
        assert_ne!(
            answer["result"]["isError"],
            json!(true),
            "MCP export: {answer}"
        );
        let mcp_bytes = std::fs::read(exports.join(&target))
            .unwrap_or_else(|e| panic!("{target}: {e} – {answer}"));
        let dir = format!("cli{i}");
        load_export(
            &env,
            on,
            &current,
            &["--save-report", "Crawl Overview"],
            &dir,
        );
        let cli_bytes =
            std::fs::read(find_file(&out(&env, &dir), "crawl_overview.csv").unwrap()).unwrap();
        let text = String::from_utf8_lossy(&mcp_bytes).into_owned();
        if on {
            assert!(
                text.contains("AI Search"),
                "MCP-Export mit „AI Search“ bei Schalter an"
            );
        } else {
            assert_no_ai(&format!("MCP-Export, Schritt {i}"), &text);
        }
        assert!(
            mcp_bytes == cli_bytes,
            "Schritt {i} (Schalter {on}): MCP und CLI unterscheiden sich\n--- MCP ---\n{text}\n--- CLI ---\n{}",
            String::from_utf8_lossy(&cli_bytes)
        );
    }
}

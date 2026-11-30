//! M4-F02b (Klärung K4-89): Schalter „KI (Vorschau)“ der App-Einstellungen in den MCP-Werkzeugen des STDIO-Servers
//! (05 UI-004, Nachtrag 29.11.2026, zweites [M4]-Kriterium; AGENT-030 regelt nur das Werkzeugangebot). Über den
//! Prozess von außen: JSON-RPC über STDIO, Datenordner über `OPENSPIDER_HOME`.
//!
//! Fixture: `out-basic-site` (lokale Testsite), gecrawlt und gespeichert wie `openspider --crawl`; danach trägt die
//! Crawl-Datei die Marke `Invalid llms.txt` einer llms.txt-Prüfung (gespeichert mit
//! `os_analyze::ai_search::llms_txt::save` wie die Prüfung der App bei Schalter an). Kein KI-Anbieter.
#[path = "tools_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use os_analyze::ai_search::llms_txt::{self, FileKind, LlmsFile, LlmsOptions, StoredLlms};
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::World;

const BIN: &str = env!("CARGO_BIN_EXE_openspider-mcp");
const WAIT: Duration = Duration::from_secs(120);

/// Datenordner mit `settings.toml`; `on` setzt den Schalter.
fn home_with(on: bool) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let mut settings = os_model::settings::AppSettings::default();
    settings.ai_app.preview_enabled = on;
    settings.save(home.path()).unwrap();
    home
}

/// Marke `Invalid llms.txt` an der Host-Zeile; Rückgabe der Kennung dieser Zeile.
fn mark_invalid_llms(path: &Path) -> i64 {
    let conn = os_store::ai::suggestions::Connection::open(path).unwrap();
    let origins = llms_txt::internal_origins(&conn).unwrap();
    let parsed = llms_txt::check_llms(b"no heading here\n");
    let files = origins
        .iter()
        .map(|o| {
            LlmsFile::checked(
                o,
                FileKind::Llms,
                &format!("{o}/llms.txt"),
                200,
                "text/plain",
                16,
                16,
                &parsed,
            )
        })
        .collect();
    let stored = StoredLlms {
        schema: llms_txt::SCHEMA,
        checked_at: "2026-11-30T00:00:00Z".into(),
        options: LlmsOptions::default(),
        files,
    };
    llms_txt::save(&conn, &stored).unwrap();
    llms_txt::host_row(&conn, &origins[0])
        .unwrap()
        .expect("Host-Zeile")
}

/// Startet den Server, ruft die Werkzeuge `calls` auf und liefert die Antworten in Reihenfolge.
fn session(home: &Path, crawl_dir: &Path, calls: &[(&str, Value)]) -> Vec<Value> {
    session_with(home, crawl_dir, &[], calls)
}

/// Wie [`session`] mit weiteren Schaltern des Servers (`--allow write`).
fn session_with(
    home: &Path,
    crawl_dir: &Path,
    args: &[&str],
    calls: &[(&str, Value)],
) -> Vec<Value> {
    let mut child = Command::new(BIN)
        .arg("--crawl-dir")
        .arg(crawl_dir)
        .args(args)
        .env("OPENSPIDER_HOME", home)
        .env("OPENSPIDER_SECRET_STORE", "memory")
        .env_remove("OPENSPIDER_LOG")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("openspider-mcp startet");
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut requests = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "f02b", "version": "0"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ];
    for (i, (name, arguments)) in calls.iter().enumerate() {
        requests.push(
            json!({"jsonrpc": "2.0", "id": 10 + i as i64, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}}),
        );
    }
    for r in &requests {
        writeln!(stdin, "{r}").unwrap();
    }
    stdin.flush().unwrap();
    let mut by_id = BTreeMap::new();
    while by_id.len() < 1 + calls.len() {
        let line = rx.recv_timeout(WAIT).expect("Antwort auf stdout");
        let v: Value = serde_json::from_str(&line).expect("JSON-RPC");
        if let Some(id) = v["id"].as_i64() {
            by_id.insert(id, v);
        }
    }
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    (0..calls.len())
        .map(|i| by_id[&(10 + i as i64)].clone())
        .collect()
}

fn is_error(answer: &Value) -> bool {
    answer["result"]["isError"] == json!(true) || answer.get("error").is_some()
}

/// Antwort als Text (Zusammenfassung und Untrusted-Block).
fn text(answer: &Value) -> String {
    answer["result"]["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_else(|| answer.to_string())
}

fn assert_no_ai(name: &str, body: &str) {
    for needle in ["AI Search", "AI Suggestions", "AI Decisions", "llms.txt"] {
        assert!(
            !body.contains(needle),
            "{name}: {needle:?} in der Antwort:\n{body}"
        );
    }
}

// spec: UI-004 [M4]
// spec: AGENT-030
// spec: UI-064
// Nachtrag 29.11.2026 (K4-89), zweites [M4]-Kriterium: Schalter aus → `crawl_overview`, `list_issues` und
// `url_details` nennen keinen KI-Tab und kein KI-Issue, `query_urls` mit einem KI-Tab liefert den Fehler für einen
// unbekannten Tab; Schalter an → enthalten bzw. gültig.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_tools_hide_ai_tabs_and_issues_while_the_switch_is_off() {
    let world = World::new();
    let mut cfg = CrawlConfig::default();
    cfg.http.retries_network = 0;
    cfg.robots.retries = 0;
    cfg.robots.retry_delay_s = 0;
    let stored = world.add("out-basic-site", "/", cfg, 1).await;
    let path = world.dir.path().join(format!("{}.ospider", stored.id));
    let url_id = mark_invalid_llms(&path);
    let id = stored.id.clone();
    let calls = [
        ("crawl_overview", json!({"crawl_id": id})),
        ("list_issues", json!({"crawl_id": id, "limit": 500})),
        (
            "url_details",
            json!({"crawl_id": id, "url_id": url_id, "sections": ["issues"]}),
        ),
        (
            "query_urls",
            json!({"crawl_id": id, "tab": "AI Search", "filter": "Invalid llms.txt"}),
        ),
        (
            "query_urls",
            json!({"crawl_id": id, "tab": "Kein Solcher Tab"}),
        ),
    ];

    let off_home = home_with(false);
    let off = session(off_home.path(), world.dir.path(), &calls);
    for (i, name) in ["crawl_overview", "list_issues", "url_details"]
        .iter()
        .enumerate()
    {
        assert!(!is_error(&off[i]), "{name}: {}", off[i]);
        assert_no_ai(name, &text(&off[i]));
    }
    assert!(text(&off[0]).contains("Internal"), "{}", text(&off[0]));
    let ai_tab = text(&off[3]);
    let unknown = text(&off[4]);
    assert!(is_error(&off[3]), "query_urls mit KI-Tab: {ai_tab}");
    assert!(is_error(&off[4]), "{unknown}");
    let lead = |s: &str| s.split('"').next().unwrap_or_default().to_string();
    assert_eq!(lead(&ai_tab), lead(&unknown), "{ai_tab}\n---\n{unknown}");
    assert_no_ai("query_urls", &ai_tab.replace("\"AI Search\"", "\"<TAB>\""));

    let on_home = home_with(true);
    let on = session(on_home.path(), world.dir.path(), &calls);
    for (i, name) in ["crawl_overview", "list_issues", "url_details", "query_urls"]
        .iter()
        .enumerate()
    {
        assert!(!is_error(&on[i]), "{name}: {}", on[i]);
        assert!(
            text(&on[i]).contains("AI Search"),
            "{name}: {}",
            text(&on[i])
        );
    }
    assert!(
        text(&on[1]).contains("Invalid llms.txt"),
        "{}",
        text(&on[1])
    );
}

/// Inhalt der Dateien, die ein Aufruf von `export` gemeldet hat.
fn exported(answer: &Value) -> String {
    let envelope: Value = serde_json::from_str(
        answer["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{answer}")),
    )
    .unwrap();
    let files = envelope["summary"]["files"]
        .as_array()
        .unwrap_or_else(|| panic!("{envelope}"));
    assert!(!files.is_empty(), "{envelope}");
    files
        .iter()
        .map(|f| {
            let path = f.as_str().unwrap();
            format!("== {path}\n{}", std::fs::read_to_string(path).unwrap())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// spec: UI-004 [M4]
// spec: AGENT-030
// spec: OUT-203
// spec: OUT-142
// Nachtrag 29.11.2026 (K4-89), owns-Zusatz 30.11.2026: Schalter aus → `export` (Crawl Overview, Issues-Export)
// schreibt keinen KI-Tab und kein KI-Issue, ein KI-Name ist unbekannt; `compare_crawls` nennt keinen KI-Tab (Crawls mit
// `ai.enabled = true`, Ergebnis einer früheren KI-Auswertung). Schalter an → enthalten bzw. gültig.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_export_and_compare_hide_ai_tabs_while_the_switch_is_off() {
    let world = World::new();
    let mut cfg = CrawlConfig::default();
    cfg.http.retries_network = 0;
    cfg.robots.retries = 0;
    cfg.robots.retry_delay_s = 0;
    cfg.ai.enabled = true;
    let first = world.add("out-basic-site", "/", cfg.clone(), 1).await;
    let second = world.add("out-basic-site", "/", cfg, 2).await;
    for id in [&first.id, &second.id] {
        mark_invalid_llms(&world.dir.path().join(format!("{id}.ospider")));
    }
    let id = second.id.clone();
    let calls = [
        (
            "export",
            json!({"crawl_id": id, "kind": "report", "name": "Crawl Overview", "format": "csv"}),
        ),
        (
            "export",
            json!({"crawl_id": id, "kind": "bulk", "name": "Issues:All Issues", "format": "csv"}),
        ),
        (
            "export",
            json!({"crawl_id": id, "kind": "tab", "name": "AI Search:All", "format": "csv"}),
        ),
    ];
    let home = |on: bool| {
        let home = home_with(on);
        let mut s = os_model::settings::AppSettings::load(home.path()).unwrap();
        s.export.directory = Some(home.path().join("exports").to_string_lossy().into_owned());
        s.save(home.path()).unwrap();
        home
    };

    let off_home = home(false);
    let off = session_with(
        off_home.path(),
        world.dir.path(),
        &["--allow", "write"],
        &calls,
    );
    let overview = exported(&off[0]);
    assert!(overview.contains("Internal"), "{overview}");
    assert_no_ai("export Crawl Overview", &overview);
    assert_no_ai("export Issues", &exported(&off[1]));
    assert!(
        is_error(&off[2]),
        "KI-Tab-Export bei Schalter aus: {}",
        off[2]
    );

    let on_home = home(true);
    let on = session_with(
        on_home.path(),
        world.dir.path(),
        &["--allow", "write"],
        &calls,
    );
    assert!(exported(&on[0]).contains("AI Search"));
    assert!(exported(&on[1]).contains("llms.txt"));
    assert!(!is_error(&on[2]), "{}", on[2]);

    // `compare_crawls` im Prozess: über STDIO kürzt der Server die Antwort beider Crawls auf 50 000 Zeichen (AGENT-005),
    // die KI-Tabs stehen am Ende der Filterliste. Schalterquelle wie im Server: `ToolContext::ai_preview`.
    let tool = os_mcp::tools::all()
        .into_iter()
        .find(|t| t.name() == "compare_crawls")
        .unwrap();
    for on in [false, true] {
        let mut ctx = os_mcp::ToolContext::new(world.dir.path().to_path_buf());
        ctx.ai_preview = std::sync::Arc::new(move || {
            if on {
                os_ai::PreviewSwitch::ON
            } else {
                os_ai::PreviewSwitch::OFF
            }
        });
        let out = tool
            .call(&ctx, json!({"a": second.id, "b": first.id}))
            .unwrap();
        let body = out.summary.to_string();
        assert!(body.contains("Internal"), "{body}");
        if on {
            assert!(body.contains("AI Search"), "{body}");
        } else {
            assert_no_ai("compare_crawls", &body);
        }
    }
}

// spec: UI-004 [M4]
// Die Bauform für Produktivcode übernimmt die Quelle; `new` bleibt die ausdrücklich so dokumentierte Testvariante.
#[test]
fn for_server_takes_the_switch_source() {
    let ctx = os_mcp::ToolContext::for_server(
        std::path::PathBuf::from("unused-f02b"),
        std::sync::Arc::new(|| os_ai::PreviewSwitch::OFF),
    );
    assert_eq!((ctx.ai_preview)(), os_ai::PreviewSwitch::OFF);
    let ctx = os_mcp::ToolContext::new(std::path::PathBuf::from("unused-f02b"));
    assert_eq!((ctx.ai_preview)(), os_ai::PreviewSwitch::ON);
}

// spec: UI-004 [M4]
// spec: AGENT-030
// Nacharbeit 30.11.2026 (Befund B2 der Abnahme): `list_catalog` folgt dem Schalter beim Aufruf in jeder Art und in
// jeder Meldung – `kind: tabs`/`reports`/`bulk_exports`, `kind: columns` ohne `tab` (Fehlermeldung mit der Tab-Liste)
// und mit einem KI-Tab (unbekannter Tab). Schalter an: unverändert mit den KI-Tabs.
#[test]
fn list_catalog_follows_the_switch_in_every_kind_and_message() {
    let tool = os_mcp::tools::all()
        .into_iter()
        .find(|t| t.name() == "list_catalog")
        .unwrap();
    for on in [false, true] {
        let ctx = os_mcp::ToolContext::for_server(
            std::path::PathBuf::from("unused-f02b"),
            std::sync::Arc::new(move || {
                if on {
                    os_ai::PreviewSwitch::ON
                } else {
                    os_ai::PreviewSwitch::OFF
                }
            }),
        );
        let names = |kind: &str| -> String {
            let out = tool
                .call(&ctx, json!({"kind": kind, "limit": 500}))
                .unwrap();
            out.untrusted.unwrap().to_string()
        };
        let missing_tab = tool
            .call(&ctx, json!({"kind": "columns"}))
            .unwrap_err()
            .to_string();
        let ai_tab = tool.call(&ctx, json!({"kind": "columns", "tab": "AI Search"}));
        let all = format!(
            "{}\n{}\n{}\n{missing_tab}",
            names("tabs"),
            names("reports"),
            names("bulk_exports")
        );
        assert!(all.contains("Internal"), "{all}");
        if on {
            assert!(missing_tab.contains("AI Search"), "{missing_tab}");
            assert!(names("tabs").contains("AI Search"));
            assert!(ai_tab.is_ok(), "{ai_tab:?}");
        } else {
            assert_no_ai("list_catalog", &all);
            let err = ai_tab.unwrap_err().to_string();
            assert_no_ai(
                "list_catalog columns",
                &err.replace("AI Search\"", "<TAB>\""),
            );
        }
    }
}

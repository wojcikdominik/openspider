//! K4-19 (05 UI-004, Nachtrag 01.12.2026), viertes Kriterium: `openspider-mcp` ohne Oberfläche folgt derselben
//! Einstellung und demselben Standard wie die App – Datenordner ohne `settings.toml` (neue Installation) und
//! Einstellungsdatei einer 1.0.x-Installation ohne den Schlüssel → Schalter an; gespeichertes „aus“ → aus. Geprüft über
//! den Prozess von außen (JSON-RPC über STDIO) an `list_catalog` (`kind: tabs`); `tools/list` nennt die
//! gebauten KI-Werkzeuge nur bei Schalter an (AGENT-030), den Platzhalter `suggest_metadata` nie (PLUGIN-N1).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_openspider-mcp");
const WAIT: Duration = Duration::from_secs(60);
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

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/k4-19")
        .join(name)
}

/// `initialize`, `tools/list` (id 2) und `list_catalog` mit `kind: tabs` (id 3); Antworten nach id.
fn session(home: &Path) -> BTreeMap<i64, Value> {
    let mut child = Command::new(BIN)
        .args(["--allow", "cost"])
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
    let requests = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "k4-19", "version": "0"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
               "params": {"name": "list_catalog", "arguments": {"kind": "tabs", "limit": 500}}}),
    ];
    for r in &requests {
        writeln!(stdin, "{r}").unwrap();
    }
    stdin.flush().unwrap();
    let mut by_id = BTreeMap::new();
    while by_id.len() < 3 {
        let line = rx.recv_timeout(WAIT).expect("Antwort auf stdout");
        let v: Value = serde_json::from_str(&line).expect("JSON-RPC");
        if let Some(id) = v["id"].as_i64() {
            by_id.insert(id, v);
        }
    }
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    by_id
}

fn tool_names(list: &Value) -> Vec<String> {
    list["result"]["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("tools/list ohne tools: {list}"))
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

/// Kennungen der Tabs aus der Antwort von `list_catalog` (als Text, alle Inhaltsteile).
fn catalog_text(answer: &Value) -> String {
    answer["result"].to_string()
}

// spec: UI-004 [M4]
// spec: AGENT-030
// Nachtrag 01.12.2026 (K4-19): Standard an ohne Datei und bei einer 1.0.x-Datei ohne den Schlüssel; gespeichertes „aus“
// bleibt aus – in `list_catalog` (die vier KI-Tabs).
#[test]
fn openspider_mcp_follows_the_switch_default_and_a_stored_off() {
    for (case, file, on) in [
        ("neue Installation", None, true),
        ("1.0.x ohne Schlüssel", Some("settings-1.0.x.toml"), true),
        ("gespeichertes aus", Some("settings-stored-off.toml"), false),
    ] {
        let home = tempfile::tempdir().unwrap();
        if let Some(file) = file {
            std::fs::copy(fixture(file), home.path().join("settings.toml")).unwrap();
        }
        let answers = session(home.path());
        let names = tool_names(&answers[&2]);
        for tool in AI_TOOLS {
            assert_eq!(
                names.iter().any(|n| n == tool),
                on && BUILT_AI_TOOLS.contains(&tool),
                "{case}: {tool} in tools/list: {names:?}"
            );
        }
        let catalog = catalog_text(&answers[&3]);
        assert!(catalog.contains("Internal"), "{case}: {catalog}");
        for tab in AI_TABS {
            assert_eq!(
                catalog.contains(&format!("\\\"{tab}\\\""))
                    || catalog.contains(&format!("\"{tab}\"")),
                on,
                "{case}: KI-Tab {tab} in list_catalog: {catalog}"
            );
        }
    }
}

/// Tab-Namen aus einer Antwort von `list_catalog` (`kind: tabs`), nur die KI-Tabs.
fn ai_tabs_in(result: &rmcp::model::CallToolResult) -> Vec<String> {
    let text = serde_json::to_string(result).unwrap();
    AI_TABS
        .iter()
        .filter(|tab| {
            text.contains(&format!("\\\"{tab}\\\"")) || text.contains(&format!("\"{tab}\""))
        })
        .map(|tab| tab.to_string())
        .collect()
}

// spec: UI-004 [M4]
// SCHALTER-N3 (Befund B1 der Abnahme K4-19; 05 UI-004, K4-89 „zum Zeitpunkt der Ausgabe“): Ein laufender Server mit der
// Werkzeugliste der ausgelieferten Server (`tools::offered_live`) und einer Schalterquelle folgt dem Schalter bei jedem
// Aufruf von `list_catalog` – aus → an → aus, ohne Neustart. Die Werkzeugliste bleibt dabei dieselbe.
#[tokio::test]
async fn a_running_server_follows_the_switch_aus_an_aus_in_list_catalog() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let on = Arc::new(AtomicBool::new(false));
    let source = on.clone();
    let dir = tempfile::tempdir().unwrap();
    let ctx = os_mcp::ToolContext::for_server(
        dir.path().to_path_buf(),
        Arc::new(move || {
            if source.load(Ordering::SeqCst) {
                os_ai::PreviewSwitch::ON
            } else {
                os_ai::PreviewSwitch::OFF
            }
        }),
    );
    let permissions =
        os_mcp::permissions::Permissions::resolve(&[], false, &os_mcp::McpSettings::default())
            .unwrap();
    let server = os_mcp::server::McpServer::new(os_mcp::tools::offered_live(), permissions, ctx);
    let names_before = server.exposed_tool_names();
    let args = serde_json::json!({"kind": "tabs", "limit": 500})
        .as_object()
        .cloned();
    let mut seen = Vec::new();
    for state in [false, true, false] {
        on.store(state, Ordering::SeqCst);
        seen.push(ai_tabs_in(&server.call("list_catalog", args.clone()).await));
    }
    let all: Vec<String> = AI_TABS.iter().map(|t| t.to_string()).collect();
    assert_eq!(
        seen,
        vec![Vec::<String>::new(), all, Vec::new()],
        "aus → an → aus"
    );
    assert_eq!(
        server.exposed_tool_names(),
        names_before,
        "Werkzeugliste unverändert"
    );
}

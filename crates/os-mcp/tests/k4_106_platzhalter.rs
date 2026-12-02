//! K4-106 (05 UI-004, Nachtrag 01.12.2026): In Release 1.1 keine Platzhalter – MCP-Katalog (`list_catalog`) bei Schalter
//! „KI“ an.
use serde_json::json;

const HIDDEN_TABS: [&str; 1] = ["AI"];
const HIDDEN_NAMES: [&str; 6] = [
    "AI:Embeddings",
    "AI:All Generated Images",
    "AI:All Generated Audio",
    "AI:Action Plan",
    "AI:AI Crawler Accessibility",
    "AI:AI Search Readiness",
];
const HIDDEN_AI_SEARCH_FILTERS: [&str; 9] = [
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

// spec: UI-004 [M4]
// spec: AGENT-030
// Nachtrag K4-106, erstes Kriterium (MCP): `list_catalog` nennt mit Schalter an weder den Tab „AI“ noch die neun
// Platzhalter-Filter von „AI Search“ noch die sechs Platzhalter-Exporte und -Berichte; die drei KI-Tabs, die llms.txt-
// Filter und „AI Decisions:All Answers“ bleiben.
#[test]
fn list_catalog_names_no_ai_placeholder_with_the_switch_on() {
    let tool = os_mcp::tools::offered_live()
        .into_iter()
        .find(|t| t.name() == "list_catalog")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ctx = os_mcp::ToolContext::for_server(
        dir.path().to_path_buf(),
        std::sync::Arc::new(|| os_ai::PreviewSwitch::ON),
    );
    let items = |kind: &str| -> Vec<serde_json::Value> {
        let out = tool
            .call(&ctx, json!({"kind": kind, "limit": 500}))
            .unwrap();
        out.untrusted.unwrap()["items"].as_array().unwrap().clone()
    };
    let tabs = items("tabs");
    let names: Vec<&str> = tabs.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for tab in HIDDEN_TABS {
        assert!(!names.contains(&tab), "{tab} in {names:?}");
    }
    for tab in ["AI Decisions", "AI Suggestions", "AI Search"] {
        assert!(names.contains(&tab), "{tab} fehlt");
    }
    let search = tabs.iter().find(|t| t["name"] == "AI Search").unwrap();
    let filters: Vec<&str> = search["filters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    assert_eq!(
        filters,
        [
            "All",
            "Missing llms.txt",
            "Invalid llms.txt",
            "llms.txt With Broken Links",
            "llms.txt Links To Non-Indexable"
        ]
    );
    for f in HIDDEN_AI_SEARCH_FILTERS {
        assert!(!filters.contains(&f), "{f}");
    }
    let exports: Vec<String> = items("reports")
        .into_iter()
        .chain(items("bulk_exports"))
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    for name in HIDDEN_NAMES {
        assert!(!exports.iter().any(|e| e == name), "{name}");
    }
    assert!(exports.iter().any(|e| e == "AI Decisions:All Answers"));
    // K4-106-N2: Element-Filter „H1“ und „Alt Text“ von „AI Suggestions“ ohne Funktion in 1.1.
    let suggestions = tabs.iter().find(|t| t["name"] == "AI Suggestions").unwrap();
    let filters: Vec<&str> = suggestions["filters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    for f in ["H1", "Alt Text"] {
        assert!(!filters.contains(&f), "{f} in {filters:?}");
    }
    assert!(filters.contains(&"Titles") && filters.contains(&"Meta Descriptions"));
}

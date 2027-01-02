//! M4-R0a (docs/plan/M4.md 4.7.1): `list_catalog` kennt keinen vorbereiteten Eintrag (05 UI-004, K4-106).
use os_export::catalog::prepared::{BULK, REPORTS};
use serde_json::{json, Value};

// spec: UI-004 [M4]
// spec: AGENT-030
#[test]
fn list_catalog_names_no_prepared_entry() {
    let tool = os_mcp::tools::offered_live()
        .into_iter()
        .find(|t| t.name() == "list_catalog")
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ctx = os_mcp::ToolContext::for_server(
        dir.path().to_path_buf(),
        std::sync::Arc::new(|| os_ai::PreviewSwitch::ON),
    );
    let items = |kind: &str| -> Vec<Value> {
        let out = tool
            .call(&ctx, json!({"kind": kind, "limit": 500}))
            .unwrap();
        out.untrusted.unwrap()["items"].as_array().unwrap().clone()
    };
    let tabs = items("tabs");
    for (tab, filter, ..) in os_analyze::tabs::prepared::FILTERS {
        let offered = tabs.iter().find(|t| t["name"] == *tab);
        assert!(
            offered.is_none_or(|t| !t["filters"].as_array().unwrap().contains(&json!(filter))),
            "{tab}:{filter}"
        );
    }
    let exports: Vec<Value> = items("bulk_exports")
        .into_iter()
        .chain(items("reports"))
        .collect();
    for e in BULK.iter().chain(REPORTS) {
        assert!(!exports.contains(&json!(e.name)), "{}", e.name);
    }
    for tab in os_analyze::tabs::prepared::TABS {
        assert!(!tabs.iter().any(|t| t["name"] == tab), "{tab}");
        let error = tool
            .call(&ctx, json!({"kind": "columns", "tab": tab}))
            .unwrap_err()
            .to_string();
        assert!(!error.contains(tab), "{error}");
    }
}

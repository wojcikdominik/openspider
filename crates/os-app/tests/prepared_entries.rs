//! M4-R0a (docs/plan/M4.md 4.7.1): Die Kataloge der App kennen keinen vorbereiteten Eintrag (05 UI-004, K4-106).
use os_app::{App, AppConfig, CallCtx};
use os_export::catalog::prepared::{BULK, REPORTS};
use serde_json::{json, Value};

async fn call(app: &App, name: &str, args: Value) -> Result<Value, os_app::dto::CmdError> {
    app.dispatch(CallCtx::for_window("main"), name, args).await
}

// spec: UI-004 [M4]
#[tokio::test]
async fn tabs_and_export_menus_name_no_prepared_entry() {
    let dir = tempfile::tempdir().unwrap();
    let app = App::new(AppConfig::new(dir.path())).unwrap();
    let tabs = call(&app, "catalog.tabs", Value::Null).await.unwrap();
    let tabs = tabs.as_array().unwrap();
    assert!(tabs.iter().any(|t| t["id"] == "Images"));
    for id in os_analyze::tabs::prepared::TABS {
        assert!(!tabs.iter().any(|t| t["id"] == id), "{id}");
        let columns = |tab: &str| call(&app, "catalog.columns", json!({ "tab": tab }));
        let (prepared, unknown) = (columns(id).await, columns("Zzzz").await);
        let class = |r: Result<Value, os_app::dto::CmdError>| {
            r.map_err(|e| (format!("{:?}", e.code), e.message_key))
        };
        assert_eq!(class(prepared), class(unknown), "{id}");
    }
    for (tab, filter, ..) in os_analyze::tabs::prepared::FILTERS {
        let offered = tabs.iter().find(|t| t["id"] == *tab);
        let has = offered.is_some_and(|t| {
            let filters = t["filters"].as_array().unwrap();
            filters.iter().any(|f| f["id"] == *filter)
        });
        assert!(!has, "{tab}:{filter}");
    }
    let menus = call(&app, "export.catalog", Value::Null).await.unwrap();
    let names: Vec<&str> = ["bulk", "reports"]
        .iter()
        .flat_map(|k| menus[k].as_array().unwrap())
        .flat_map(|g| g["items"].as_array().unwrap())
        .filter_map(|i| i["name"].as_str())
        .collect();
    assert!(!names.is_empty());
    for e in BULK.iter().chain(REPORTS) {
        assert!(!names.contains(&e.name), "{}", e.name);
    }
}

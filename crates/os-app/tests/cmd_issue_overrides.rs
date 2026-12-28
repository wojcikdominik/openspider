//! Angepasste Issues in der App (UI-151): Issues-Tab, Übersicht, Katalog und Speichern auf `fx-ui-basic`.
#[path = "cmd_catalog_fixture.rs"]
mod fixture;
use fixture::*;
use os_model::CrawlState;
use serde_json::{json, Value};

const DUPLICATE: &str = "page-titles-duplicate";
const ALT_TEXT: &str = "images-missing-alt-text";

fn world() -> Fx {
    let fx = Fx::new();
    // Ein Bild mit leerem alt- und ohne title-Attribut: beide Befunde haben eine URL.
    fx.write(
        "UPDATE image_instances SET alt_present = 1, alt_len = 0, title_present = 0 \
         WHERE image_id = 5",
    );
    fx
}
fn custom() -> Value {
    json!([
        {"id": DUPLICATE, "enabled": false},
        {"id": ALT_TEXT, "type": "Issue", "priority": "High"},
    ])
}
/// `config.set` mit diesen Einträgen; alles andere bleibt.
async fn set(fx: &Fx, overrides: Value) -> Value {
    let mut dto = fx.call("config.get", Value::Null).await;
    dto["config"]["issues"]["overrides"] = overrides;
    fx.call("config.set", dto).await
}
async fn issues(fx: &Fx, show: &str) -> Vec<Value> {
    fx.call("sidebar.issues", json!({"show": show}))
        .await
        .as_array()
        .unwrap()
        .clone()
}
fn row<'a>(rows: &'a [Value], id: &str) -> Option<&'a Value> {
    let entry = os_analyze::issues::catalog().iter().find(|e| e.id == id);
    let entry = entry.unwrap();
    rows.iter()
        .find(|r| r["id"] == format!("{}/{}", entry.tab, entry.filter))
}
async fn badge(fx: &Fx, tab: &str, template: &str) -> Value {
    let counts = fx.call("catalog.filterCounts", json!({})).await;
    counts["filters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["tab"] == tab && r["filter"]["labelTemplate"] == template)
        .unwrap()["filter"]
        .clone()
}

// spec: UI-151, UI-061, UI-062
#[tokio::test]
async fn disabling_moves_the_row_and_keeps_the_count_and_the_filter() {
    let fx = world();
    let before = issues(&fx, "found").await;
    assert_eq!(
        json!(before),
        fx.call("sidebar.issues", json!({})).await,
        "ohne Angabe gilt „Im Crawl gefunden“"
    );
    let count = row(&before, DUPLICATE).unwrap()["count"].clone();
    let filter = badge(&fx, "Page Titles", "Duplicate").await;
    assert_eq!(filter["issue"]["issueType"], "opportunity");

    let result = set(&fx, custom()).await;
    assert_eq!(result["invalidatedSteps"], json!([]));
    assert_eq!(result["deferred"], json!([]));

    assert!(row(&issues(&fx, "found").await, DUPLICATE).is_none());
    let disabled = issues(&fx, "disabled").await;
    let moved = row(&disabled, DUPLICATE).unwrap();
    assert_eq!(moved["count"], count);
    assert_eq!(moved["disabled"], true);
    assert!(disabled.iter().all(|r| r["disabled"] == true));

    // Der Filter bleibt mit demselben Zähler nutzbar, nur ohne Typ-Symbol.
    let after = badge(&fx, "Page Titles", "Duplicate").await;
    assert_eq!(after["count"], filter["count"]);
    assert!(after.get("issue").is_none_or(Value::is_null), "{after}");
}

// spec: UI-151, UI-061
#[tokio::test]
async fn a_new_classification_acts_in_tab_overview_and_type_filter() {
    let fx = world();
    set(&fx, custom()).await;
    let found = issues(&fx, "found").await;
    let changed = row(&found, ALT_TEXT).unwrap();
    assert_eq!(changed["type"], "issue");
    assert_eq!(changed["priority"], "high");
    assert_eq!(
        changed["standard"],
        json!({"issueType": "issue", "priority": "low"})
    );
    let first_other = found
        .iter()
        .position(|r| r["type"] != "issue" || r["priority"] != "high");
    let own = found
        .iter()
        .position(|r| r["id"] == "Images/Missing Alt Text");
    assert!(first_other.is_none_or(|i| own.unwrap() < i), "Sortierung");
    assert_eq!(
        badge(&fx, "Images", "Missing Alt Text").await["issue"],
        json!({"issueType": "issue", "priority": "high"})
    );
    let high = fx
        .call(
            "sidebar.issues",
            json!({"show": "all", "type": "issue", "priority": "high"}),
        )
        .await;
    assert!(row(high.as_array().unwrap(), ALT_TEXT).is_some());
}

// spec: UI-151, ONPAGE-182
#[tokio::test]
async fn all_names_zero_url_issues_and_entries_off_by_default() {
    const TITLE_ATTRIBUTE: &str = "images-missing-title-attribute";
    let fx = world();
    let all = issues(&fx, "all").await;
    assert!(all.iter().any(|r| r["count"] == 0));
    // Fehlende Voraussetzung (etwa JavaScript-Rendering): Der Eintrag fehlt auch unter „Alle“.
    let counts = fx.call("catalog.filterCounts", json!({})).await;
    let blocked: Vec<&Value> = counts["filters"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["filter"]["state"]["kind"] == "needsRendering")
        .collect();
    assert!(!blocked.is_empty(), "{counts}");
    assert!(!all.iter().any(|r| blocked
        .iter()
        .any(|b| b["tab"] == r["tab"] && b["filter"]["labelTemplate"] == r["filter"])));
    assert_eq!(row(&all, TITLE_ATTRIBUTE).unwrap()["disabled"], true);
    assert!(row(&issues(&fx, "disabled").await, TITLE_ATTRIBUTE).is_some());
    assert!(row(&issues(&fx, "found").await, TITLE_ATTRIBUTE).is_none());

    set(&fx, json!([{"id": TITLE_ATTRIBUTE, "enabled": true}])).await;
    let found = issues(&fx, "found").await;
    let enabled = row(&found, TITLE_ATTRIBUTE).unwrap();
    assert!(enabled.get("disabled").is_none());
    assert_eq!(enabled["standard"]["issueType"], enabled["type"]);
}

// spec: UI-151, OUT-220
#[tokio::test]
async fn resetting_removes_the_entry_and_the_section() {
    let fx = world();
    let plain = fx.call("config.get", Value::Null).await;
    assert!(plain["config"]["issues"].get("overrides").is_none());
    set(&fx, custom()).await;
    // Werte des Katalogs werden nicht geschrieben.
    let stored = fx.call("config.get", Value::Null).await;
    assert_eq!(
        stored["config"]["issues"]["overrides"],
        json!([{"id": DUPLICATE, "enabled": false}, {"id": ALT_TEXT, "priority": "High"}])
    );
    set(
        &fx,
        json!([{"id": DUPLICATE, "enabled": true}, {"id": ALT_TEXT, "priority": "High"}]),
    )
    .await;
    let one = fx.call("config.get", Value::Null).await;
    assert_eq!(
        one["config"]["issues"]["overrides"],
        json!([{"id": ALT_TEXT, "priority": "High"}])
    );
    set(&fx, json!([])).await;
    assert_eq!(fx.call("config.get", Value::Null).await, plain);
}

// spec: UI-151, OUT-221
#[tokio::test]
async fn an_unknown_id_is_a_warning_and_never_blocks() {
    let fx = world();
    let mut dto = fx.call("config.get", Value::Null).await;
    dto["config"]["issues"]["overrides"] = json!([{"id": "not-a-known-issue", "enabled": false}]);
    let report = fx.call("config.validate", dto.clone()).await;
    let text = report.to_string();
    assert!(text.contains("issues.overrides[0].id"), "{text}");
    fx.call("config.set", dto).await;
    let stored = fx.call("config.get", Value::Null).await;
    assert_eq!(
        stored["config"]["issues"]["overrides"][0]["id"],
        "not-a-known-issue"
    );
    // Profil speichern und laden erhält die Einträge.
    let saved = json!({"name": "eigene", "config": stored, "overwrite": false});
    fx.call("profile.save", saved).await;
    let loaded = fx.call("profile.load", json!({"name": "eigene"})).await;
    assert_eq!(loaded["config"]["issues"], stored["config"]["issues"]);
}

// spec: UI-151, CRAWL-126, UI-018
#[tokio::test]
async fn a_running_crawl_takes_the_change_at_once() {
    let fx = world();
    let window = os_app::WindowId("main".into());
    let mut session = fx.app.sessions().current(&window).unwrap();
    session.state = CrawlState::Running;
    fx.app.sessions().set_current(window.clone(), session);
    issues(&fx, "found").await;

    let result = set(&fx, custom()).await;
    assert_eq!(result["deferred"], json!([]), "keine Pause nötig");
    assert_eq!(
        fx.app.sessions().current(&window).unwrap().state,
        CrawlState::Running
    );
    let found = issues(&fx, "found").await;
    assert!(row(&found, DUPLICATE).is_none());
    assert_eq!(row(&found, ALT_TEXT).unwrap()["priority"], "high");
}

// spec: UI-151
#[tokio::test]
async fn the_catalog_lists_every_entry_with_its_standard_values() {
    let fx = world();
    set(&fx, custom()).await;
    let rows = fx.call("config.issueCatalog", Value::Null).await;
    let rows = rows.as_array().unwrap();
    assert!(rows.len() >= os_analyze::issues::catalog().len() - 20);
    let entry = |id: &str| rows.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(entry(DUPLICATE)["enabled"], true, "Standard, nicht wirksam");
    assert_eq!(entry(ALT_TEXT)["priority"], "low");
    assert_eq!(entry("images-missing-title-attribute")["enabled"], false);
    assert_eq!(
        entry("page-titles-over-max-chars")["filter"],
        "Over 60 Characters"
    );
}

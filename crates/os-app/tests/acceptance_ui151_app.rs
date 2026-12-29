//! Unabhängige Abnahme UI-151 (App-Befehle): `sidebar.issues` mit der Auswahl „Anzeigen“, Typsymbol der Overview, `config.set` samt
//! Aufräumen der Liste, Warnungen, Profile und Wirkung während eines laufenden Crawls.
//!
//! Fixtures: `ui/fx-ui-basic`, `ui/fx-issues-acceptance`; für den laufenden Crawl eine Seite, die erst spät antwortet.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
// acceptance: independent

#[path = "session_common.rs"]
mod common;

use std::time::Duration;

use common::*;
use os_app::dto::OpState;
use os_app::App;
use os_engine::testing::crawl_fixture;
use os_model::{CancelToken, CrawlState};
use serde_json::{json, Value};

const TWINS: &str = "page-titles-duplicate";
const ALT: &str = "images-missing-alt-text";
const IMAGE_TITLE: &str = "images-missing-title-attribute";

/// Crawlt die Fixture mit Analyse und öffnet die Datei in der App.
async fn opened(scenario: &str) -> (tempfile::TempDir, App) {
    let home = tempfile::tempdir().unwrap();
    let fx = crawl_fixture(scenario, cfg()).await;
    os_analyze::analysis::run_after_crawl(fx.file.path(), &CancelToken::new()).unwrap();
    let path = home.path().join("ui151.ospider");
    fx.file.save_as(&path).unwrap();
    drop(fx);
    let app = app(home.path());
    open(&app, &path).await;
    (home, app)
}

/// Setzt `issues.overrides` wie die Oberfläche: aktuelle Konfiguration lesen, ändern, schreiben. Antwort von `config.set`.
async fn customise(app: &App, overrides: Value) -> Value {
    let mut dto = call(app, "config.get", Value::Null).await;
    dto["config"]["issues"]["overrides"] = overrides;
    call(app, "config.set", dto).await
}

async fn stored(app: &App) -> Value {
    call(app, "config.get", Value::Null).await["config"]["issues"].clone()
}

async fn rows(app: &App, args: Value) -> Vec<Value> {
    call(app, "sidebar.issues", args)
        .await
        .as_array()
        .unwrap()
        .clone()
}

fn find<'a>(rows: &'a [Value], tab: &str, filter: &str) -> Option<&'a Value> {
    rows.iter()
        .find(|r| r["tab"] == tab && r["filter"] == filter)
}

/// Typsymbol eines Filters in der Overview.
async fn badge(app: &App, tab: &str, filter: &str) -> (Value, Value) {
    let overview = call(app, "sidebar.overview", json!({})).await;
    let tabs = overview["tabs"].as_array().unwrap();
    let tab = tabs.iter().find(|t| t["tab"] == tab).unwrap();
    let f = tab["filters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == filter)
        .unwrap();
    (f["issue"].clone(), f["count"].clone())
}

// spec: UI-151
// spec: UI-061
// spec: UI-062
// acceptance: independent
// Kriterium 1 an `fx-ui-basic`: weg aus „Im Crawl gefunden“, unter „Abgeschaltet“ mit derselben Anzahl; der Filter behält Zähler und
// Zeilen und verliert nur sein Typsymbol. Ohne Neucrawl und ohne neue Analyse.
#[tokio::test]
async fn turning_an_issue_off_hides_it_everywhere_but_keeps_its_filter() {
    let (_home, app) = opened("ui/fx-ui-basic").await;
    let (tab, filter) = ("Page Titles", "Duplicate");
    let before = rows(&app, json!({})).await;
    let row = find(&before, tab, filter).unwrap().clone();
    assert_eq!(row["count"], 2);
    let (symbol, count) = badge(&app, tab, filter).await;
    assert_eq!(
        symbol,
        json!({"issueType": "opportunity", "priority": "medium"})
    );

    let reply = customise(&app, json!([{"id": TWINS, "enabled": false}])).await;
    assert_eq!(reply["invalidatedSteps"], json!([]), "keine neue Analyse");
    let after = rows(&app, json!({"show": "found"})).await;
    assert!(find(&after, tab, filter).is_none());
    assert_eq!(after.len(), before.len() - 1);
    let disabled = rows(&app, json!({"show": "disabled"})).await;
    let hit = find(&disabled, tab, filter).unwrap();
    assert_eq!(
        (&hit["count"], &hit["pct"], &hit["disabled"]),
        (&row["count"], &row["pct"], &json!(true))
    );
    assert!(disabled.iter().all(|r| r["disabled"] == true));
    assert_eq!(badge(&app, tab, filter).await, (Value::Null, count));

    // Auswahl, Typ-, Prioritätsfilter und Suche wirken zusammen.
    let combined = |ty: &str, search: &str| json!({"show": "disabled", "type": ty, "priority": "medium", "search": search});
    let hits = rows(&app, combined("opportunity", "page titles")).await;
    assert_eq!(hits.len(), 1);
    assert!(rows(&app, combined("issue", "page titles"))
        .await
        .is_empty());
    assert!(rows(&app, combined("opportunity", "canonical"))
        .await
        .is_empty());
}

// spec: UI-151
// spec: UI-061
// acceptance: independent
// Kriterium 2: neue Einstufung in Liste und Overview, mit den Standardwerten für den Tooltip „Standard: <Typ>/<Priorität>“.
#[tokio::test]
async fn a_new_rating_reaches_list_and_overview_with_its_default_values() {
    let (_home, app) = opened("ui/fx-issues-acceptance").await;
    let (tab, filter) = ("Images", "Missing Alt Text");
    customise(
        &app,
        json!([{"id": ALT, "type": "Issue", "priority": "High"}]),
    )
    .await;
    let list = rows(&app, json!({})).await;
    let row = find(&list, tab, filter).unwrap();
    assert_eq!(
        (&row["type"], &row["priority"]),
        (&json!("issue"), &json!("high"))
    );
    assert_eq!(
        row["standard"],
        json!({"issueType": "issue", "priority": "low"})
    );
    assert!(list
        .iter()
        .filter(|r| *r != row)
        .all(|r| r.get("standard").is_none_or(Value::is_null)));
    let first_other = list.iter().position(|r| r["priority"] != "high").unwrap();
    assert!(list.iter().position(|r| r == row).unwrap() < first_other);
    let (symbol, count) = badge(&app, tab, filter).await;
    assert_eq!(symbol, json!({"issueType": "issue", "priority": "high"}));
    assert_eq!(count, 1);
    // Der Prioritätsfilter arbeitet mit dem wirksamen Wert.
    let high = rows(&app, json!({"priority": "high"})).await;
    assert!(find(&high, tab, filter).is_some());
    let low = rows(&app, json!({"priority": "low"})).await;
    assert!(find(&low, tab, filter).is_none());
}

// spec: UI-151
// spec: ONPAGE-182
// acceptance: independent
// Kriterien 3 und 6: „Alle“ mit 0 URLs; das ab Werk abgeschaltete Issue nur unter „Alle“/„Abgeschaltet“, eingeschaltet im Standard.
// Der Katalog der Konfigurationsseite nennt die Standardwerte, auch wenn das Profil abweicht.
#[tokio::test]
async fn all_shows_empty_issues_and_the_factory_disabled_one_can_be_enabled() {
    let (_home, app) = opened("ui/fx-issues-acceptance").await;
    let (tab, filter) = ("Images", "Missing Title Attribute");
    let all = rows(&app, json!({"show": "all"})).await;
    assert_eq!(find(&all, "Page Titles", "Missing").unwrap()["count"], 0);
    assert_eq!(find(&all, tab, filter).unwrap()["disabled"], true);
    let disabled = rows(&app, json!({"show": "disabled"})).await;
    assert_eq!(disabled.len(), 1, "ab Werk ist genau ein Issue aus");
    assert_eq!(find(&disabled, tab, filter).unwrap()["count"], 1);
    assert!(find(&rows(&app, json!({})).await, tab, filter).is_none());
    assert_eq!(badge(&app, tab, filter).await, (Value::Null, json!(1)));

    customise(&app, json!([{"id": IMAGE_TITLE, "enabled": true}])).await;
    let found = rows(&app, json!({})).await;
    let row = find(&found, tab, filter).unwrap();
    assert_eq!(
        (&row["type"], &row["priority"], &row["count"]),
        (&json!("opportunity"), &json!("low"), &json!(1))
    );
    assert!(rows(&app, json!({"show": "disabled"})).await.is_empty());
    let catalog = call(&app, "config.issueCatalog", Value::Null).await;
    let entry = catalog
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == IMAGE_TITLE)
        .unwrap()
        .clone();
    assert_eq!(
        (&entry["type"], &entry["priority"], &entry["enabled"]),
        (&json!("opportunity"), &json!("low"), &json!(false))
    );
}

// spec: UI-151
// acceptance: independent
// „geschrieben werden nur Abweichungen vom Katalog“; Kriterium 4: Zurück auf den Katalogwert entfernt den Eintrag, und ohne Einträge
// fehlt der Abschnitt.
#[tokio::test]
async fn only_deviations_are_stored() {
    let (_home, app) = opened("ui/fx-issues-acceptance").await;
    assert!(stored(&app).await.get("overrides").is_none());
    customise(
        &app,
        json!([
            {"id": TWINS, "enabled": false, "type": "Opportunity", "priority": "Medium"},
            {"id": ALT, "enabled": true, "type": "Issue", "priority": "High"},
            {"id": "h1-missing", "enabled": true}
        ]),
    )
    .await;
    assert_eq!(
        stored(&app).await["overrides"],
        json!([{"id": TWINS, "enabled": false}, {"id": ALT, "priority": "High"}])
    );
    customise(&app, json!([{"id": ALT, "priority": "Low"}])).await;
    assert!(stored(&app).await.get("overrides").is_none());
}

// spec: UI-151
// spec: OUT-220
// spec: OUT-221
// acceptance: independent
// Kriterium 5: Speichern, Austauschen (Export, Import) und Laden übertragen die Anpassungen; die unbekannte Kennung meldet sich mit
// ihrem Feldpfad und hält nichts auf.
#[tokio::test]
async fn profiles_carry_the_changes_and_an_unknown_id_only_warns() {
    let home = tempfile::tempdir().unwrap();
    let app = app(home.path());
    let mut dto = call(&app, "config.get", Value::Null).await;
    let known = json!([
        {"id": TWINS, "enabled": false},
        {"id": ALT, "type": "Warning", "priority": "High"}
    ]);
    dto["config"]["issues"]["overrides"] = known.clone();
    let save = |name: &str, dto: &Value| json!({"name": name, "config": dto, "overwrite": false});
    call(&app, "profile.save", save("Shop", &dto)).await;
    let loaded = call(&app, "profile.load", json!({"name": "Shop"})).await;
    assert_eq!(loaded["config"]["issues"]["overrides"], known);
    let file = home.path().join("tausch.osconfig");
    call(
        &app,
        "profile.export",
        json!({"name": "Shop", "path": file}),
    )
    .await;

    // Beim Austausch steht eine Kennung aus einer neueren Version in der Datei.
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("[[issues.overrides]]").count(), 2);
    let newer = home.path().join("neuer.osconfig");
    let extra = "\n[[issues.overrides]]\nid = \"from-a-newer-version\"\nenabled = false\n";
    let at = text.rfind("[[issues.overrides]]").unwrap();
    let end = text[at..].find("\n\n").map_or(text.len(), |n| at + n + 1);
    std::fs::write(&newer, format!("{}{extra}{}", &text[..end], &text[end..])).unwrap();
    let info = call(&app, "profile.import", json!({"path": newer})).await;
    app.assemble_tick();
    let loaded = call(&app, "profile.load", json!({"name": info["name"]})).await;
    let list = loaded["config"]["issues"]["overrides"].as_array().unwrap();
    assert_eq!(list[..2], known.as_array().unwrap()[..]);
    let notices = app.assemble_tick().expect("Meldung beim Laden").notices;
    assert!(
        notices.iter().any(|n| n.args.values().any(|v| v
            .as_str()
            .is_some_and(|s| s.contains("issues.overrides[2]")))),
        "{notices:?}"
    );

    let mut with_unknown = dto.clone();
    with_unknown["config"]["issues"]["overrides"] =
        json!([{"id": TWINS, "enabled": false}, {"id": "from-a-newer-version", "enabled": false}]);
    let report = call(&app, "config.validate", with_unknown.clone()).await;
    let hits: Vec<&Value> = report
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["path"].as_str().unwrap().starts_with("issues.overrides"))
        .collect();
    assert_eq!(hits.len(), 1, "{report}");
    assert!(hits[0]["path"]
        .as_str()
        .unwrap()
        .starts_with("issues.overrides[1]"));
    assert_eq!(hits[0]["warning"], true);
    call(&app, "config.set", with_unknown).await;
}

/// RFC-4180-Zeilen (Anführungszeichen, Umbrüche in Feldern), BOM verworfen.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut field) = (Vec::new(), Vec::new(), String::new());
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            other => field.push(other),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

// spec: UI-151
// spec: OUT-025
// acceptance: independent
// Der Export aus dem Issues-Tab trägt dieselbe Einstufung wie die Liste und keine abgeschalteten Issues.
#[tokio::test]
async fn the_panel_export_matches_the_list() {
    let (home, app) = opened("ui/fx-issues-acceptance").await;
    customise(
        &app,
        json!([{"id": TWINS, "enabled": false}, {"id": ALT, "type": "Warning", "priority": "High"}]),
    )
    .await;
    let path = home.path().join("issues.csv");
    let result = operation(
        &app,
        "export.issues",
        json!({"which": "issues", "path": path, "format": "csv"}),
    )
    .await;
    assert_eq!(result.state, OpState::Done, "{result:?}");
    let mut lines = parse_csv(&std::fs::read_to_string(&path).unwrap());
    let header = lines.remove(0);
    let cells = |name: &str| {
        let row = lines.iter().find(|l| l.iter().any(|c| c == name))?;
        Some(
            ["Issue Type", "Issue Priority", "URLs", "Customised"]
                .map(|c| row[header.iter().position(|h| h == c).unwrap()].to_string()),
        )
    };
    assert_eq!(
        cells("Images: Missing Alt Text").unwrap(),
        ["Warning", "High", "1", "Yes"]
    );
    assert!(cells("Page Titles: Duplicate").is_none());
    let shown = rows(&app, json!({})).await;
    assert_eq!(lines.len(), shown.len());
}

const LIVE: &str = r#"
[[route]]
path = "/"
body = '<html><head><title>Start</title></head><body><a href="/a">a</a><a href="/b">b</a><a href="/slow">s</a></body></html>'

[[route]]
path = "/a"
body = '<html><head><title>Twin title</title></head><body>a</body></html>'

[[route]]
path = "/b"
body = '<html><head><title>Twin title</title></head><body>b</body></html>'

[[route]]
path = "/slow"
delay_ms = 15000
body = '<html><head><title>Slow</title></head><body>s</body></html>'
"#;

/// Wartet (höchstens 10 s), bis der laufende Crawl das Issue zeigt bzw. nicht mehr zeigt; er darf dabei nicht anhalten.
async fn live(app: &App, expected: bool) {
    let wait = async {
        loop {
            os_app::session::poll(app).await.unwrap();
            app.assemble_tick();
            let state = app.sessions().current(&window()).unwrap().state;
            assert_eq!(state, CrawlState::Running, "ohne Pause");
            let list = rows(app, json!({})).await;
            if find(&list, "Page Titles", "Duplicate").is_some() == expected {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .unwrap_or_else(|_| panic!("Issue sichtbar = {expected} trat nicht ein"));
}

// spec: UI-151
// spec: UI-018
// spec: CRAWL-126
// acceptance: independent
// Kriterium 7: Änderungen während eines laufenden Crawls werden angenommen, wirken ohne Pause und warten nicht auf das Ende.
#[tokio::test]
async fn a_change_during_a_running_crawl_takes_effect_without_a_pause() {
    let site_dir = tempfile::tempdir().unwrap();
    std::fs::write(site_dir.path().join("scenario.toml"), LIVE).unwrap();
    let site = os_testsite::TestSite::start_dir(site_dir.path(), 0)
        .await
        .unwrap();
    let home = tempfile::tempdir().unwrap();
    let app = app(home.path());
    cfg().save_default(&app.config().paths.settings).unwrap();
    call(
        &app,
        "crawl.start",
        serde_json::to_value(request(site.url("/"))).unwrap(),
    )
    .await;
    live(&app, true).await;

    let reply = customise(&app, json!([{"id": TWINS, "enabled": false}])).await;
    let deferred = reply["deferred"].to_string();
    assert!(!deferred.contains("issues"), "{deferred}");
    live(&app, false).await;
    let off = rows(&app, json!({"show": "disabled"})).await;
    assert_eq!(find(&off, "Page Titles", "Duplicate").unwrap()["count"], 2);

    customise(&app, json!([])).await;
    live(&app, true).await;
    call(&app, "crawl.stop", Value::Null).await;
}

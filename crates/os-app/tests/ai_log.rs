//! M4-U02: Ansicht „KI-Protokoll“ in der Service-Schicht (08 AI-014 „Eingaben/Konfiguration“ und Nachtrag 28.11.2026):
//! `ai.costLog` mit den Spalten des Protokolls, Filtern nach Aufgabe, Modell, Status und Zeitraum, Summenzeile je Aufgabe
//! und Modell, Abgleich mit dem KI-Anteil des Statusleistenfelds `Kosten`, Export über `AI:Request Log` und Schalter
//! „KI (Vorschau)“. Fixture: `tests/fixtures/ai/log/requests.json` (Zeilen wie ai-mock-Antworten mit fester `usage`).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_log_support.rs"]
mod support;

use os_app::dto::OpState;
use os_app::{App, CmdError, ErrorCode};
use os_store::ai::requests::COLUMNS;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

async fn view(app: &App, args: Value) -> Value {
    call(app, "ai.costLog", args).await.expect("ai.costLog")
}

/// Summenzeile der Gruppe (`task`, `model`).
fn group<'a>(v: &'a Value, task: &str, model: &str) -> &'a Value {
    v["totals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["task"] == task && t["model"] == model)
        .unwrap_or_else(|| panic!("Summenzeile {task}/{model} in {}", v["totals"]))
}

fn n(v: &Value) -> u64 {
    v.as_u64().unwrap()
}

async fn opened(scenario: &str) -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "log.ospider", scenario, true);
    let app = app(&dir.path().join("home"), true);
    open_in(&app, &path);
    (dir, app)
}

// spec: AI-014 [M4]
// Kriterium (1): Nach 3 Mock-Antworten mit je 1.000 Eingabe- und 200 Ausgabe-Tokens auf `mock-claude` (1/5 USD je 1M)
// zeigt die Summenzeile `Input Tokens 3000`, `Output Tokens 600`, `Cost 0.006000`. Fixture `three`.
#[tokio::test]
async fn sum_row_of_three_mock_claude_answers() {
    let (_dir, app) = opened("three").await;
    let v = view(&app, Value::Null).await;
    assert_eq!(v["rows"].as_array().unwrap().len(), 3);
    assert_eq!(v["totals"].as_array().unwrap().len(), 1);
    let g = group(&v, "decision", "mock-claude");
    assert_eq!(n(&g["requests"]), 3);
    assert_eq!(n(&g["inputTokens"]), 3000);
    assert_eq!(n(&g["outputTokens"]), 600);
    assert_eq!(n(&g["costMicroUsd"]), 6_000);
    assert_eq!(usd6(n(&g["costMicroUsd"])), "0.006000");
    // Die Zeilen zeigen die Beträge wie die Exportdatei.
    for row in v["rows"].as_array().unwrap() {
        assert_eq!(cell(&v, row, "Cost (USD)"), "0.002000");
        assert_eq!(cell(&v, row, "Input Tokens"), "1000");
        assert_eq!(cell(&v, row, "Model"), "mock-claude");
    }
}

// spec: AI-014 [M4]
// Kriterium (2): dasselbe mit `reasoning=120` → zusätzlich `Reasoning Tokens 360`, `Cost 0.006000` (Reasoning nicht
// doppelt berechnet). Fixture `reasoning`.
#[tokio::test]
async fn sum_row_with_reasoning_counts_reasoning_once() {
    let (_dir, app) = opened("reasoning").await;
    let v = view(&app, Value::Null).await;
    let g = group(&v, "suggest-title", "mock-claude");
    assert_eq!(n(&g["inputTokens"]), 3000);
    assert_eq!(n(&g["outputTokens"]), 600);
    assert_eq!(n(&g["reasoningTokens"]), 360);
    assert_eq!(usd6(n(&g["costMicroUsd"])), "0.006000");
    for row in v["rows"].as_array().unwrap() {
        assert_eq!(cell(&v, row, "Reasoning Tokens"), "120");
        assert_eq!(cell(&v, row, "Reasoning Level"), "low");
    }
}

// spec: AI-014 [M4]
// spec: UI-013 [M4]
// Kriterium (3): Summen der Ansicht und KI-Anteil im Tooltip des Statusleistenfelds `Kosten` (`ai.costBudget`,
// `aiMicroUsd`) stimmen auf 1 µUSD überein – ohne Filter für die ganze Datei und als Summe der Summenzeilen.
#[tokio::test]
async fn view_sum_matches_the_ai_share_of_the_cost_field() {
    let (_dir, app) = opened("mixed").await;
    let v = view(&app, Value::Null).await;
    let budget = call(&app, "ai.costBudget", Value::Null).await.unwrap();
    let ai = n(&budget["aiMicroUsd"]);
    let total = n(&v["total"]["costMicroUsd"]);
    let by_groups: u64 = v["totals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| n(&g["costMicroUsd"]))
        .sum();
    assert!(
        total.abs_diff(ai) <= 1,
        "Ansicht {total} µUSD, Tooltip {ai} µUSD"
    );
    assert_eq!(total, by_groups);
    // 3 × 2.000 µUSD (mock-claude) + 2.000 × 2 + 300 × 8 = 6.400 µUSD (mock-gpt); Fehler und Cache-Treffer kosten 0.
    assert_eq!(total, 12_400);
    // Die Zeilen summieren sich zur selben Zahl (Beträge nur aus den protokollierten Zeilen).
    let from_rows: u64 = v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let t = cell(&v, r, "Cost (USD)").replace('.', "");
            t.parse::<u64>().unwrap()
        })
        .sum();
    assert_eq!(from_rows, total);
}

/// Prüft, dass Zeilen und Summenzeilen dieselbe Menge beschreiben: Anzahl, Tokens und Kosten.
fn assert_rows_match_totals(v: &Value) {
    let rows = v["rows"].as_array().unwrap();
    assert_eq!(n(&v["rowCount"]), rows.len() as u64);
    assert_eq!(n(&v["total"]["requests"]), rows.len() as u64, "{v}");
    let sum = |column: &str| -> u64 {
        rows.iter()
            .map(|r| {
                let t = cell(v, r, column).replace('.', "");
                if t.is_empty() {
                    0
                } else {
                    t.parse::<u64>().unwrap()
                }
            })
            .sum()
    };
    assert_eq!(sum("Input Tokens"), n(&v["total"]["inputTokens"]));
    assert_eq!(sum("Output Tokens"), n(&v["total"]["outputTokens"]));
    assert_eq!(sum("Reasoning Tokens"), n(&v["total"]["reasoningTokens"]));
    assert_eq!(sum("Cost (USD)"), n(&v["total"]["costMicroUsd"]));
    // Jede Summenzeile gehört zu Zeilen der Ansicht.
    for g in v["totals"].as_array().unwrap() {
        let k = rows
            .iter()
            .filter(|r| cell(v, r, "Task") == g["task"] && cell(v, r, "Model") == g["model"])
            .count() as u64;
        assert_eq!(k, n(&g["requests"]), "{g}");
    }
}

// spec: AI-014 [M4]
// Kriterium (4): jeder Filter (Aufgabe, Modell, Status, Zeitraum) schränkt Zeilen und Summenzeile gleich ein.
#[tokio::test]
async fn every_filter_restricts_rows_and_sum_rows_alike() {
    let (_dir, app) = opened("mixed").await;
    let all = view(&app, json!({})).await;
    assert_eq!(all["rows"].as_array().unwrap().len(), 6);
    assert_rows_match_totals(&all);
    assert_eq!(
        all["options"]["tasks"],
        json!(["decision", "suggest-title"])
    );
    assert_eq!(all["options"]["models"], json!(["mock-claude", "mock-gpt"]));
    assert_eq!(
        all["options"]["statuses"].as_array().unwrap().len(),
        3,
        "{}",
        all["options"]
    );

    let cases = [
        (json!({"task": "suggest-title"}), 2, 6_400),
        (json!({"model": "mock-claude"}), 4, 6_000),
        (json!({"status": "Success"}), 4, 12_400),
        (json!({"from": "2026-11-25", "to": "2026-11-25"}), 3, 8_400),
        (json!({"from": "2026-11-25T09:05:00Z"}), 3, 6_400),
        (json!({"to": "2026-11-24"}), 2, 4_000),
        (
            json!({"task": "decision", "status": "Success (cached)"}),
            1,
            0,
        ),
    ];
    for (filter, rows, cost) in cases {
        let v = view(&app, filter.clone()).await;
        assert_eq!(v["rows"].as_array().unwrap().len(), rows, "{filter}");
        assert_eq!(n(&v["total"]["costMicroUsd"]), cost, "{filter}");
        assert_rows_match_totals(&v);
        // Die Werte der Filterlisten bleiben die der ganzen Datei.
        assert_eq!(v["options"], all["options"], "{filter}");
    }
    // Zeitraum: Summenzeile der Gruppe decision/mock-claude nur mit der Zeile vom 25.11.
    let day = view(&app, json!({"from": "2026-11-25", "to": "2026-11-25"})).await;
    let g = group(&day, "decision", "mock-claude");
    assert_eq!(
        (
            n(&g["requests"]),
            n(&g["inputTokens"]),
            n(&g["outputTokens"])
        ),
        (1, 1000, 200)
    );
    // Ein Filter ohne Treffer liefert keine Zeile und keine Summenzeile.
    let none = view(&app, json!({"task": "decision", "model": "mock-gpt"})).await;
    assert!(none["rows"].as_array().unwrap().is_empty());
    assert!(none["totals"].as_array().unwrap().is_empty());
    assert_eq!(n(&none["total"]["costMicroUsd"]), 0);
}

/// Zeitstempel der Zeilen einer Ansicht.
fn stamps(v: &Value) -> Vec<String> {
    v["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| cell(v, r, "Timestamp").to_string())
        .collect()
}

async fn times(app: &App, args: Value) -> Vec<String> {
    let v = view(app, args).await;
    assert_rows_match_totals(&v);
    stamps(&v)
}

// spec: AI-014 [M4]
// U02-N1, gleiche Sekunde mit Bruchteil: Die Grenzen vergleichen Zeitpunkte, nicht Zeichenketten. `from=…T09:30:00Z`
// schließt `…T09:30:00.250Z` ein; `to=…T09:30:00Z` schließt sie aus, `to=…T09:30:00.250Z` wieder ein. Zeilen und
// Summenzeile gleich (Fixture `times`).
#[tokio::test]
async fn time_bounds_compare_instants_including_fractions_of_a_second() {
    let (_dir, app) = opened("times").await;
    let c = "2026-11-25T09:30:00.250Z".to_string();
    let from = times(&app, json!({"from": "2026-11-25T09:30:00Z"})).await;
    assert_eq!(from.first(), Some(&c), "{from:?}");
    assert_eq!(from.len(), 3);
    let to = times(&app, json!({"to": "2026-11-25T09:30:00Z"})).await;
    assert!(!to.contains(&c), "{to:?}");
    assert_eq!(to.len(), 2);
    let to = times(&app, json!({"to": "2026-11-25T09:30:00.250Z"})).await;
    assert_eq!(to.last(), Some(&c));
    let exact = times(
        &app,
        json!({"from": "2026-11-25T09:30:00.250Z", "to": "2026-11-25T09:30:00.250Z"}),
    )
    .await;
    assert_eq!(exact, vec![c.clone()]);
    // Unterhalb einer Millisekunde: Untergrenze .2501 liegt nach der Zeile, Obergrenze .2499 davor.
    assert!(!times(&app, json!({"from": "2026-11-25T09:30:00.2501Z"}))
        .await
        .contains(&c));
    assert!(!times(&app, json!({"to": "2026-11-25T09:30:00.2499Z"}))
        .await
        .contains(&c));
}

// spec: AI-014 [M4]
// U02-N1, Grenzen mit Zeitzonenoffset: `…T10:30:00+01:00` ist derselbe Zeitpunkt wie `…T09:30:00Z` und liefert dieselben
// Zeilen; ein negativer Offset ebenso.
#[tokio::test]
async fn time_bounds_with_offsets_are_honoured() {
    let (_dir, app) = opened("times").await;
    let z = times(&app, json!({"from": "2026-11-25T09:30:00Z"})).await;
    let cet = times(&app, json!({"from": "2026-11-25T10:30:00+01:00"})).await;
    let est = times(&app, json!({"from": "2026-11-25T04:30:00-05:00"})).await;
    assert_eq!(cet, z);
    assert_eq!(est, z);
    assert_eq!(z.len(), 3);
    let upper = times(&app, json!({"to": "2026-11-25T10:30:00.250+01:00"})).await;
    assert_eq!(upper.len(), 3, "{upper:?}");
}

// spec: AI-014 [M4]
// U02-N1, Wechsel über Mitternacht in lokaler Zeit: Die Oberfläche schickt einen Tag in Ortszeit als
// `T00:00:00.000+01:00` … `T23:59:59.999+01:00`. Für den 25.11. (MEZ) gehören `24.11. 23:00:00.000Z` (00:00 MEZ) bis
// `25.11. 22:59:59.999Z` (23:59:59.999 MEZ) dazu, nicht `24.11. 22:59:59.999Z` und nicht `25.11. 23:00:00.000Z`. Ein Tag ohne
// Offset ist der UTC-Tag.
#[tokio::test]
async fn a_local_day_crosses_midnight_utc_correctly() {
    let (_dir, app) = opened("times").await;
    let local = times(
        &app,
        json!({"from": "2026-11-25T00:00:00.000+01:00", "to": "2026-11-25T23:59:59.999+01:00"}),
    )
    .await;
    assert_eq!(
        local,
        vec![
            "2026-11-24T23:00:00.000Z",
            "2026-11-25T09:30:00.250Z",
            "2026-11-25T22:59:59.999Z"
        ]
    );
    let utc = times(&app, json!({"from": "2026-11-25", "to": "2026-11-25"})).await;
    assert_eq!(
        utc,
        vec![
            "2026-11-25T09:30:00.250Z",
            "2026-11-25T22:59:59.999Z",
            "2026-11-25T23:00:00.000Z"
        ]
    );
}

// spec: AI-014 [M4]
// U02-N1: Eine Grenze, die sich nicht als Zeitpunkt lesen lässt, wird mit Feldfehler abgelehnt (auch ohne Offset, mit
// ungültiger Uhrzeit oder ungültigem Tag); `from` nach `to` ist ein Feldfehler an `to`.
#[tokio::test]
async fn unreadable_bounds_and_from_after_to_are_field_errors() {
    let (_dir, app) = opened("times").await;
    for (field, value) in [
        ("from", "2026-11-25T10:00:00"),
        ("to", "2026-11-25T25:00:00Z"),
        ("from", "2026-11-25T10:00+01:00"),
        ("to", "2026-02-30"),
        ("from", "gestern"),
    ] {
        let mut args = serde_json::Map::new();
        args.insert(field.to_string(), json!(value));
        let err = call(&app, "ai.costLog", Value::Object(args))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{value}");
        assert_eq!(err.message_key, "err-ai-log-date", "{value}");
        assert_eq!(err.field.as_deref(), Some(field), "{value}");
        assert_eq!(err.args.get("value"), Some(&json!(value)));
    }
    let err = call(
        &app,
        "ai.costLog",
        json!({"from": "2026-11-25T10:00:00+01:00", "to": "2026-11-25T08:59:59.999Z"}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.message_key, "err-ai-log-range");
    assert_eq!(err.field.as_deref(), Some("to"));
    // Gleicher Zeitpunkt in zwei Schreibweisen ist kein Fehler.
    assert!(call(
        &app,
        "ai.costLog",
        json!({"from": "2026-11-25T10:30:00.250+01:00", "to": "2026-11-25T09:30:00.250Z"})
    )
    .await
    .is_ok());
}

// spec: AI-014 [M4]
// Ungültiger Zeitraum wird mit Feldangabe abgewiesen; ohne geöffneten Crawl `NoCrawl`.
#[tokio::test]
async fn invalid_dates_and_missing_crawl_are_reported() {
    let (_dir, app) = opened("three").await;
    let err = call(&app, "ai.costLog", json!({"from": "24.11.2026"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.message_key, "err-ai-log-date");
    assert_eq!(err.field.as_deref(), Some("from"));

    let home = tempfile::tempdir().unwrap();
    let empty = support::app(home.path(), true);
    let err = call(&empty, "ai.costLog", Value::Null).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::NoCrawl);
}

async fn op(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    let handle = app.dispatch(ctx(), name, args).await?;
    let id = handle["opId"].as_str().expect("OpHandle").to_string();
    let status = app.ops().wait(&id).await.expect("Operation bekannt");
    match status.state {
        OpState::Done => Ok(status.result.unwrap_or(Value::Null)),
        _ => Err(status.error.expect("Fehler")),
    }
}

// spec: AI-014 [M4]
// Kriterium (5): Der Export der Ansicht ist der vorhandene Export `AI:Request Log` (derselbe Auftrag, den der Knopf der
// Ansicht über den Exportdialog stellt): `ai_request_log.csv` mit den Spalten aus AI-014 (`COLUMNS`), eine Zeile je
// Protokollzeile, ohne Summenzeile; die Zellen sind die der Ansicht.
#[tokio::test]
async fn export_of_the_view_is_the_request_log_without_sum_row() {
    let (dir, app) = opened("mixed").await;
    let v = view(&app, Value::Null).await;
    let out = dir.path().join("export");
    std::fs::create_dir_all(&out).unwrap();
    op(
        &app,
        "export.bulk",
        json!({"name": "AI:Request Log", "dir": out, "format": "csv", "singleWorkbook": false}),
    )
    .await
    .expect("export.bulk");
    let text = std::fs::read_to_string(out.join("ai_request_log.csv")).expect("ai_request_log.csv");
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lines[0].split(',').collect::<Vec<_>>(), COLUMNS.to_vec());
    assert_eq!(
        v["columns"].as_array().unwrap().len(),
        COLUMNS.len(),
        "Ansicht und Export haben dieselben Spalten"
    );
    assert_eq!(
        lines.len() - 1,
        v["rows"].as_array().unwrap().len(),
        "keine Summenzeile"
    );
    for (line, row) in lines[1..].iter().zip(v["rows"].as_array().unwrap()) {
        let cells: Vec<String> = row
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().to_string())
            .collect();
        assert_eq!(line.split(',').collect::<Vec<_>>(), cells, "{line}");
    }
    assert!(!text.contains("0.012400"), "keine Summe in der Datei");
}

// spec: AI-014 [M4]
// spec: AI-015 [M4]
// Kriterium (6), Kernseite: Schalter „KI (Vorschau)“ aus → `ai.costLog`, `ai.cacheImport` und `ai.cacheClear` antworten
// wie die übrigen KI-Commands mit `err-ai-preview-off` und lesen bzw. schreiben nichts; nach dem Einschalten liefern sie.
#[tokio::test]
async fn switch_off_answers_every_log_command_with_preview_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "log.ospider", "mixed", true);
    let other = crawl(dir.path(), "other.ospider", "three", true);
    let app = app(&dir.path().join("home"), false);
    open_in(&app, &path);
    let before = std::fs::read(&path).unwrap();
    for (name, args) in [
        ("ai.costLog", Value::Null),
        ("ai.costLog", json!({"task": "decision"})),
        ("ai.cacheImport", json!({"path": other})),
        ("ai.cacheClear", json!({"definitionId": "t-page-type"})),
    ] {
        let err = call(&app, name, args).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Unsupported, "{name}");
        assert_eq!(err.message_key, "err-ai-preview-off", "{name}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), before, "Datei unverändert");
    call(
        &app,
        "settings.set",
        json!({"patch": {"aiApp": {"previewEnabled": true}}}),
    )
    .await
    .unwrap();
    assert_eq!(
        view(&app, Value::Null).await["rows"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
}

// spec: AI-014 [M4]
// Die Zeilen tragen die Spalten des Protokolls in der Reihenfolge von AI-014 (`COLUMNS`, `Flags` zuletzt), Adresse aus
// `urls`, leere Tokenwerte bei Fehlern leer, `Cache Hit = true` mit `Cost = 0` für den Cache-Treffer.
#[tokio::test]
async fn rows_carry_the_ai014_columns() {
    let (_dir, app) = opened("mixed").await;
    let v = view(&app, Value::Null).await;
    assert_eq!(
        v["columns"],
        serde_json::to_value(COLUMNS.to_vec()).unwrap()
    );
    let rows = v["rows"].as_array().unwrap();
    assert_eq!(cell(&v, &rows[0], "Address"), "http://ai.test:8080/a/");
    assert_eq!(cell(&v, &rows[4], "Input Tokens"), "");
    assert_eq!(cell(&v, &rows[4], "HTTP Status"), "500");
    assert_eq!(cell(&v, &rows[4], "Retries"), "5");
    assert_eq!(cell(&v, &rows[4], "Cost (USD)"), "0.000000");
    assert_eq!(cell(&v, &rows[5], "Cache Hit"), "true");
    assert_eq!(cell(&v, &rows[5], "Status"), "Success (cached)");
    assert_eq!(cell(&v, &rows[5], "Cost (USD)"), "0.000000");
    assert_eq!(cell(&v, &rows[3], "Flags"), "");
    assert_eq!(
        n(&v["rowLimit"]),
        os_app::commands::ai_log::ROW_LIMIT as u64
    );
    assert_eq!(v["writable"], json!(true));
}

// Crawl-Datei der E2E-Tests (`apps/desktop/e2e/ai-log`): mit `UPDATE_GOLDEN=1` neu erzeugt, sonst geprüft.
// spec: AI-014 [M4]
#[test]
fn e2e_fixture_crawl_is_current() {
    let target = repo("tests/fixtures/ai/log/e2e/log.ospider");
    if std::env::var("UPDATE_GOLDEN").is_ok_and(|v| !v.is_empty() && v != "0") {
        let _ = std::fs::remove_file(&target);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        let made = crawl(target.parent().unwrap(), "log.ospider", "mixed", true);
        assert_eq!(made, target);
        for ext in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", target.display()));
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("copy.ospider");
    std::fs::copy(&target, &copy).expect("Fixture fehlt (UPDATE_GOLDEN=1)");
    let file = CrawlFile::open(&copy, OpenMode::ReadOnly).unwrap();
    let totals = os_store::ai::requests::totals_by_task_and_model(file.conn()).unwrap();
    assert_eq!(totals.len(), 2);
    assert_eq!(
        os_store::ai::requests::total_cost(file.conn()).unwrap().0,
        12_400
    );
    assert_eq!(os_store::ai::cache::stats(file.conn()).unwrap().entries, 5);
}

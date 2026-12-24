//! Unabhängige Abnahme M4-N01 (os-app): Entscheidungslauf über `ai.decisionsRun` mit den Nachträgen vom 27. und
//! 28.11.2026 – Fragen mit Segment-Bereich (AI-020, N01 E19 mit K4-56, Ergänzungen (a)–(d) zu Teil 3), Bildfragen
//! (AI-030, N01 E17, Auslegung (b)), kalibrierter Voranschlag (AI-012), Bereichsprüfung der Vorschlagsoptionen (AI-070,
//! K4-35) und die Datenflussübersicht des zuletzt fokussierten Hauptfensters (AI-018, Nachtrag 26.11.2026).
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md`; gelesen wurde nur die öffentliche Schnittstelle (Commands, DTOs,
//! Tabellen der Crawl-Datei). Alle KI-Requests gehen an den ai-mock (`os-testsite`), der Testschlüssel liegt nur im
//! Arbeitsspeicher. Fixture: `tests/fixtures/ai/site/` (Host `ai.test`, |G| = 25, |S| = 22).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use acceptance_d05_support::*;
use os_app::dto::config::CrawlConfigDto;
use os_app::{App, CallCtx, CmdError, WindowId};
use os_model::{CrawlConfig, CrawlState};
use serde_json::{json, Value};

/// Hinweis zu Fragen mit Segment-Bereich (08 AI-020, Nachtrag 28.11.2026, N01 E19, „Hinweis“).
const SEGMENT_HINT_DE: &str =
    "Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten).";
const SEGMENT_HINT_EN: &str =
    "Questions limited to a segment run after the crawl (Start AI analysis).";

// ---------------------------------------------------------------------------------------------------------------
// Hilfen

/// Seitenfrage (AI-030) `predicate` mit `url` und `title`; optional ein Geltungsbereich.
fn page_question(id: &str, scope: Option<Value>) -> Value {
    let mut q = json!({
        "id": id,
        "version": "1.0.0",
        "name": format!("N01 {id}"),
        "type": "predicate",
        "instructions": "Abnahmefrage N01: trifft die Aussage auf die Seite zu?",
        "subject": "page",
        "inputs": ["url", "title"],
    });
    if let Some(scope) = scope {
        q["scope"] = scope;
    }
    q
}

/// Frage mit Segment-Bereich (`scope.segment`).
fn segment_question(id: &str, segment: &str) -> Value {
    page_question(id, Some(json!({ "segment": segment })))
}

/// Segment über die Adresse (CRAWL-134, Operator „enthält“).
fn address_segment(name: &str, contains: &str) -> Value {
    json!({
        "name": name,
        "color": "#3366cc",
        "groups": [{ "conditions": [{ "field": "Address", "op": "contains", "value": contains }] }],
    })
}

/// Setzt die Segmentliste des Profils.
fn with_segments(cfg: &CrawlConfig, list: Vec<Value>) -> CrawlConfig {
    let mut v = serde_json::to_value(cfg).unwrap();
    v["segments"] = json!({ "list": list });
    serde_json::from_value(v).expect("Profil mit Segmenten")
}

fn auto_off(cfg: &mut CrawlConfig) {
    cfg.ai.auto_run.0 = false;
}

/// An den Anbieter gesendeter Fragenname (AI-030: aus der `id` abgeleitet, `-` → `_`).
fn sent_name(id: &str) -> String {
    id.replace('-', "_")
}

/// Decisions-Requests (ab Index `from`), die die Frage `id` enthalten.
fn requests_for(mock: &Mock, from: usize, id: &str) -> Vec<Value> {
    let name = sent_name(id);
    mock.decisions()
        .iter()
        .skip(from)
        .map(body)
        .filter(|b| question_names(b).contains(&name))
        .collect()
}

/// Adressen der Requests (ab `from`) für die Frage `id`.
fn sent_urls(mock: &Mock, from: usize, id: &str) -> Vec<String> {
    requests_for(mock, from, id)
        .iter()
        .filter_map(request_url)
        .collect()
}

/// Einträge (Adresse → Status) einer Frage.
fn entries(path: &std::path::Path, question: &str) -> BTreeMap<String, String> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT u.address, a.status FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = ?1",
        )
        .unwrap();
    let rows = stmt
        .query_map([question], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap()
        .collect::<Result<BTreeMap<_, _>, _>>()
        .unwrap();
    rows
}

/// Wartet, bis die Frage `question` `total` Einträge hat und keiner mehr offen ist (KI-Warteschlange leer).
async fn wait_drained(path: &std::path::Path, question: &str, total: usize) {
    wait_until("KI-Warteschlange leer", Duration::from_secs(90), || {
        let e = entries(path, question);
        e.len() == total && e.values().all(|s| s != "Pending")
    })
    .await;
}

async fn config_get(app: &App, window: &str) -> CrawlConfig {
    let dto = app
        .dispatch(CallCtx::for_window(window), "config.get", Value::Null)
        .await
        .expect("config.get");
    serde_json::from_value(dto["config"].clone()).expect("CrawlConfig")
}

async fn config_set(app: &App, window: &str, cfg: &CrawlConfig) -> Result<Value, CmdError> {
    let set = serde_json::to_value(CrawlConfigDto {
        schema_version: cfg.schema_version,
        generator: cfg.generator.clone(),
        config: serde_json::to_value(cfg).unwrap(),
    })
    .unwrap();
    app.dispatch(CallCtx::for_window(window), "config.set", set)
        .await
}

/// Meldungen eines Laufs (`notices` der Antwort von `ai.decisionsRun`, 08 AI-020, Ergänzung (d)).
fn notices(result: &Value) -> Vec<Value> {
    result["notices"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("Antwort von ai.decisionsRun ohne `notices`: {result}"))
}

/// Summe `Items` aller Zeilen des Voranschlags (`ai.costEstimate`).
fn estimate_rows(v: &Value) -> Vec<Value> {
    v["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .collect()
}

fn estimate_items(v: &Value) -> u64 {
    estimate_rows(v)
        .iter()
        .map(|r| r["items"].as_u64().unwrap_or(0))
        .sum()
}

/// Kaufmännisch gerundetes `value × num / den` (AI-012, Nachtrag 26.11.2026).
fn round_ratio(value: u64, num: u64, den: u64) -> u64 {
    (value * num + den / 2) / den
}

/// Prüft die Regel „im Segment gesendet, außerhalb `Skipped (segment)` bzw. `Skipped (scope)`“ (AI-030, Nachtrag
/// 26.11.2026; AI-020, Nachtrag 28.11.2026) für die Adressen `universe`.
fn assert_segment_rule(
    path: &std::path::Path,
    question: &str,
    universe: &BTreeSet<String>,
    in_segment: impl Fn(&str) -> bool,
) {
    let scope = in_scope_addresses(path);
    let e = entries(path, question);
    for a in universe {
        let want = if !scope.contains(a) {
            "Skipped (scope)"
        } else if in_segment(a) {
            "Success"
        } else {
            "Skipped (segment)"
        };
        assert_eq!(
            e.get(a).map(String::as_str),
            Some(want),
            "{question}: Eintrag {a}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AI-020, Nachtrag 28.11.2026 (N01 E19): keine Einträge während des Crawls, Lauf nach dem Crawl

// spec: AI-020 [M4]
// spec: AI-030 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn e19_segment_question_has_no_entries_during_the_crawl_and_runs_after_it() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let plain = "n01-plain";
    let seg = "n01-seg";
    let cfg = with_segments(
        &profile(
            &site,
            &[
                page_question(plain, None),
                segment_question(seg, "Produkte"),
            ],
        ),
        vec![address_segment("Produkte", "/products/")],
    );
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_drained(&path, plain, 25).await;
    let universe: BTreeSet<String> = entries(&path, plain).into_keys().collect();

    // Während des Crawls (automatische Ausführung): keine Einträge, kein Request, kein `Skipped (segment)`.
    assert!(
        entries(&path, seg).is_empty(),
        "Frage mit Segment-Bereich hat nach dem Crawl keine Einträge: {:?}",
        entries(&path, seg)
    );
    assert!(
        requests_for(&mock, 0, seg).is_empty(),
        "kein Request für die Frage mit Segment-Bereich während des Crawls"
    );
    assert_eq!(
        count_status(&path, plain, "Success"),
        22,
        "die Frage ohne Segment-Bereich läuft wie bisher: {:?}",
        statuses(&path, plain)
    );
    assert_eq!(count_status(&path, plain, "Skipped (scope)"), 3);
    let before = mock.decisions().len();

    // Voranschlag vor dem ersten Lauf nach dem Crawl (AI-012; AI-020 (b): Voranschlag und Lauf mit derselben Zuordnung).
    let estimate = call(&h.app, "ai.costEstimate", Value::Null).await;

    // „KI-Analyse starten“ nach dem Crawl.
    let result = run_ai(&h.app, true).await.expect("KI-Lauf nach dem Crawl");
    assert!(notices(&result).is_empty(), "notices leer: {result}");
    assert_segment_rule(&path, seg, &universe, |a| a.contains("/products/"));
    let scope = in_scope_addresses(&path);
    let want: BTreeSet<String> = scope
        .iter()
        .filter(|a| a.contains("/products/"))
        .cloned()
        .collect();
    assert!(!want.is_empty(), "Vorbedingung: Produktseiten in S");
    let sent: Vec<String> = sent_urls(&mock, before, seg);
    assert_eq!(
        sent.iter().cloned().collect::<BTreeSet<_>>(),
        want,
        "gesendet werden genau die URLs des Segments"
    );
    assert_eq!(sent.len(), want.len(), "jede URL genau einmal");
    assert_eq!(
        count_status(&path, plain, "Success"),
        22,
        "fertige Einträge der anderen Frage bleiben unverändert"
    );
    assert_spec_statuses(&path);
    assert_eq!(
        estimate_items(&estimate),
        want.len() as u64,
        "Voranschlag zählt die Einträge, die der Lauf sendet: {estimate}"
    );
}

// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k4_56_new_run_reevaluates_skipped_segment_and_keeps_finished_entries() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let seg = "n01-reeval";
    let mut cfg = with_segments(
        &profile(&site, &[segment_question(seg, "Auswahl")]),
        vec![address_segment("Auswahl", "/products/")],
    );
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    run_ai(&h.app, true).await.expect("erster Lauf");
    let universe: BTreeSet<String> = entries(&path, seg).into_keys().collect();
    assert_eq!(universe.len(), 25, "Einträge für alle URLs aus G");
    assert_segment_rule(&path, seg, &universe, |a| a.contains("/products/"));
    let first = entries(&path, seg);
    let before = mock.decisions().len();

    // Segmentregel auf „/guides/“ ändern (Segmentdialog, `segment.save`).
    let defs = call(&h.app, "segment.list", Value::Null).await;
    let changed: Value =
        serde_json::from_str(&defs.to_string().replace("/products/", "/guides/")).unwrap();
    assert_ne!(defs, changed, "Vorbedingung: Regel geändert");
    call(&h.app, "segment.save", json!({ "segments": changed })).await;

    let scope = in_scope_addresses(&path);
    let guides: BTreeSet<String> = scope
        .iter()
        .filter(|a| a.contains("/guides/"))
        .cloned()
        .collect();
    assert!(!guides.is_empty(), "Vorbedingung: Ratgeberseiten in S");
    // Der Voranschlag eines neuen Laufs zählt die Einträge, die der Lauf neu öffnen würde (Ergänzung (c) 5).
    let estimate = call(&h.app, "ai.costEstimate", Value::Null).await;
    assert_eq!(
        estimate_items(&estimate),
        guides.len() as u64,
        "Voranschlag zählt die neu offenen Einträge: {estimate}"
    );
    let result = run_ai(&h.app, true).await.expect("zweiter Lauf");
    assert!(notices(&result).is_empty(), "{result}");
    let sent = sent_urls(&mock, before, seg);
    assert_eq!(
        sent.iter().cloned().collect::<BTreeSet<_>>(),
        guides,
        "nur die neu offenen Einträge werden gesendet"
    );
    assert_eq!(
        sent.len(),
        guides.len(),
        "Mock-Log zählt nur die neu offenen Einträge"
    );
    let second = entries(&path, seg);
    for (a, status) in &first {
        if guides.contains(a) {
            assert_eq!(second[a], "Success", "{a} jetzt im Segment → gesendet");
        } else {
            // Fertige Einträge bleiben unverändert – auch `Success` der URL, die das Segment verlassen hat, und jedes
            // `Skipped (scope)`.
            assert_eq!(&second[a], status, "{a} bleibt unverändert");
        }
    }
    assert_spec_statuses(&path);
}

// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn e19_b_stale_assignment_is_refreshed_before_estimate_and_run() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let seg = "n01-stale";
    let mut cfg = with_segments(
        &profile(&site, &[segment_question(seg, "Wechsel")]),
        vec![address_segment("Wechsel", "/products/")],
    );
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    let before = mock.decisions().len();

    // Regel nach dem Crawl über das Profil (Konfigurationsdialog, `config.set`) geändert; direkt danach Voranschlag und
    // Lauf – die gespeicherte Zuordnung ist zu diesem Zeitpunkt veraltet bzw. höchstens gerade erneuert.
    let current = config_get(&h.app, "main").await;
    let changed = with_segments(&current, vec![address_segment("Wechsel", "/guides/")]);
    config_set(&h.app, "main", &changed)
        .await
        .expect("Segmentregel im Profil geändert");
    let estimate = call(&h.app, "ai.costEstimate", Value::Null).await;
    let result = run_ai(&h.app, true).await.expect("Lauf");
    assert!(notices(&result).is_empty(), "{result}");

    let scope = in_scope_addresses(&path);
    let guides: BTreeSet<String> = scope
        .iter()
        .filter(|a| a.contains("/guides/"))
        .cloned()
        .collect();
    let sent = sent_urls(&mock, before, seg);
    assert_eq!(
        sent.iter().cloned().collect::<BTreeSet<_>>(),
        guides,
        "gesendet werden die URLs des Segments nach der neuen Regel"
    );
    let universe: BTreeSet<String> = entries(&path, seg).into_keys().collect();
    assert_eq!(universe.len(), 25, "Einträge für alle URLs aus G");
    assert_segment_rule(&path, seg, &universe, |a| a.contains("/guides/"));
    // Die geänderte Regel bleibt in der Crawl-Datei (die Neuzuordnung stellt die alte Regel nicht wieder her).
    let stored = serde_json::to_string(&ro(&path).config().unwrap().segments).unwrap();
    assert!(
        stored.contains("/guides/") && !stored.contains("/products/"),
        "Segmentregel der Datei nach dem Lauf: {stored}"
    );
    assert_eq!(
        estimate_items(&estimate),
        sent.len() as u64,
        "Voranschlag und Lauf zählen dieselben Einträge: {estimate}"
    );
}

// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn e19_c3_segment_name_is_compared_exactly() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let seg = "n01-exact";
    let mut cfg = with_segments(
        &profile(&site, &[segment_question(seg, "Shop")]),
        vec![address_segment("shop", "/products/")],
    );
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    let before = mock.decisions().len();
    let _ = run_ai(&h.app, true).await;
    assert!(
        sent_urls(&mock, before, seg).is_empty() && requests_for(&mock, before, seg).is_empty(),
        "„Shop“ trifft das Segment „shop“ nicht: keine URL wird gesendet"
    );
    assert_eq!(
        count_status(&path, seg, "Success"),
        0,
        "{:?}",
        statuses(&path, seg)
    );
}

// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn e19_pending_conditions_hold_the_question_back_until_the_analysis_is_complete() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let seg = "n01-pending";
    let mut cfg = with_segments(
        &profile(&site, &[segment_question(seg, "Stark")]),
        vec![json!({
            "name": "Stark",
            "color": "#cc3366",
            "groups": [{ "conditions": [{ "field": "Link Score", "op": "greater_than", "value": "0" }] }],
        })],
    );
    auto_off(&mut cfg);
    cfg.analysis.auto_at_end = false;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    assert_ne!(
        meta(&path, "analysis_state").as_deref(),
        Some("completed"),
        "Vorbedingung: Crawl-Analyse nicht abgeschlossen"
    );
    let before = mock.decisions().len();

    let held = run_ai(&h.app, true).await;
    let held_text = format!("{held:?}");
    assert!(
        requests_for(&mock, before, seg).is_empty(),
        "kein Request für die zurückgehaltene Frage"
    );
    assert!(
        entries(&path, seg).is_empty(),
        "keine Einträge für die zurückgehaltene Frage: {:?}",
        entries(&path, seg)
    );
    let result = held.unwrap_or_else(|e| panic!("Lauf meldet die Frage, statt abzubrechen: {e:?}"));
    let n = notices(&result);
    let notice = n
        .iter()
        .find(|x| x["question"] == seg)
        .cloned()
        .unwrap_or_else(|| panic!("notices enthalten die Frage: {held_text}"));
    assert!(
        notice["de"]
            .as_str()
            .is_some_and(|t| t.contains(SEGMENT_HINT_DE))
            && notice["en"]
                .as_str()
                .is_some_and(|t| t.contains(SEGMENT_HINT_EN)),
        "Meldung enthält den Hinweis (de/en): {notice}"
    );

    // Analyse abschließen, erneut starten → Einträge wie nach AI-030.
    outcome(&h.app, "analysis.start", json!({ "steps": null }))
        .await
        .expect("Crawl-Analyse");
    assert_eq!(
        meta(&path, "analysis_state").as_deref(),
        Some("completed"),
        "Vorbedingung: Crawl-Analyse abgeschlossen"
    );
    let again = run_ai(&h.app, true).await.expect("Lauf nach der Analyse");
    assert!(
        notices(&again).iter().all(|x| x["question"] != seg),
        "nach der Analyse keine Zurückhaltung: {again}"
    );
    let e = entries(&path, seg);
    assert_eq!(e.len(), 25, "Einträge für alle URLs aus G: {e:?}");
    let allowed = ["Success", "Skipped (segment)", "Skipped (scope)"];
    assert!(
        e.values().all(|s| allowed.contains(&s.as_str())),
        "{:?}",
        statuses(&path, seg)
    );
    assert_eq!(
        requests_for(&mock, before, seg).len() as u64,
        count_status(&path, seg, "Success"),
        "gesendet werden genau die Einträge im Segment"
    );
    // Text der Meldung = Hinweis aus 08 AI-020 (Nachtrag 28.11.2026), je Meldung Frage und Text getrennt (Punkt (d)).
    assert_eq!(notice["de"], SEGMENT_HINT_DE, "Text der Meldung (de)");
    assert_eq!(notice["en"], SEGMENT_HINT_EN, "Text der Meldung (en)");
}

// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn e19_a_run_in_the_crawl_pause_counts_as_a_run_after_the_crawl() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let seg = "n01-pause";
    let mut cfg = with_segments(
        &profile(&site, &[segment_question(seg, "Produkte")]),
        vec![address_segment("Produkte", "/products/")],
    );
    auto_off(&mut cfg);
    cfg.speed.max_urls_per_sec = Some(3.0);
    h.profile(&cfg);
    start_crawl(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_until("gecrawlte Produktseite", Duration::from_secs(60), || {
        q_i64(&path, CRAWLED) >= 10
            && in_scope_addresses(&path)
                .iter()
                .any(|a| a.contains("/products/"))
    })
    .await;
    call(&h.app, "crawl.pause", Value::Null).await;
    wait_state(&h.app, CrawlState::Paused, Duration::from_secs(30)).await;
    let crawled = q_i64(&path, CRAWLED);
    let scope_before = in_scope_addresses(&path);
    assert!(
        scope_before.len() < 22,
        "Vorbedingung: Pause vor dem Ende ({} URLs in S)",
        scope_before.len()
    );

    let result = run_ai(&h.app, true).await.expect("KI-Lauf in der Pause");
    assert!(notices(&result).is_empty(), "notices leer: {result}");
    let universe: BTreeSet<String> = entries(&path, seg).into_keys().collect();
    assert!(
        scope_before.is_subset(&universe),
        "Einträge für die gecrawlten URLs: {universe:?}"
    );
    assert_segment_rule(&path, seg, &universe, |a| a.contains("/products/"));
    let want: BTreeSet<String> = in_scope_addresses(&path)
        .into_iter()
        .filter(|a| a.contains("/products/"))
        .collect();
    assert_eq!(
        sent_urls(&mock, 0, seg)
            .into_iter()
            .collect::<BTreeSet<_>>(),
        want
    );
    assert_eq!(q_i64(&path, CRAWLED), crawled, "gecrawlte URLs unverändert");
    assert_eq!(state(&h.app), Some(CrawlState::Paused));
}

// ---------------------------------------------------------------------------------------------------------------
// AI-030, Nachtrag 22.12.2026 (hebt N01 E17 auf) – Bildfragen ab 1.2

fn image_question(id: &str) -> Value {
    json!({
        "id": id,
        "version": "1.0.0",
        "name": format!("N01 {id}"),
        "type": "predicate",
        "instructions": "Abnahmefrage N01: zeigt das Bild ein Produkt?",
        "subject": "image",
        "inputs": ["image", "alt"],
    })
}

fn has_image_part(v: &Value) -> bool {
    match v {
        Value::Object(map) => {
            map.get("type").and_then(Value::as_str) == Some("input_image")
                || map.values().any(has_image_part)
        }
        Value::Array(items) => items.iter().any(has_image_part),
        _ => false,
    }
}

// spec: AI-030 [M4]
// Umgeschrieben auf das Verhalten ab 1.2 (08 AI-030, Nachtrag 22.12.2026): Ja des Nutzers vom 22.12.2026 (K2-63).
// Während des Crawls hat die Bildfrage weiter keine Einträge (AI-026); im KI-Lauf danach läuft sie, je Request ein Bild.
// Ohne bildfähiges Modell hat jeder Eintrag den Grund als Status, ohne Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn image_question_in_the_profile_runs_after_the_crawl() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let page = "n01-page";
    let image = "n01-image";
    let cfg = profile(&site, &[page_question(page, None), image_question(image)]);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_drained(&path, page, 25).await;
    assert_eq!(
        count_status(&path, page, "Success"),
        22,
        "{:?}",
        statuses(&path, page)
    );
    assert!(
        entries(&path, image).is_empty(),
        "keine Zeile der Bildfrage in ai_answers: {:?}",
        entries(&path, image)
    );
    assert_eq!(
        q_i64(
            &path,
            "SELECT COUNT(*) FROM ai_answers WHERE question_id = 'n01-image'"
        ),
        0
    );
    let image_requests = mock
        .log()
        .iter()
        .filter(|r| {
            let b = body(r);
            has_image_part(&b) || question_names(&b).contains(&sent_name(image))
        })
        .count();
    assert_eq!(image_requests, 0, "Mock-Log ohne Bild-Request");

    // Der Datenfluss mit Bildern verlangt eine eigene Einwilligung (AI-018).
    let view = call(&h.app, "ai.consentStatus", Value::Null).await;
    let keys: Vec<Value> = view["requests"]
        .as_array()
        .expect("offene Anfragen")
        .iter()
        .map(|r| r["row"]["key"].clone())
        .collect();
    assert_eq!(keys[0]["task"], "decision-vision", "{view}");
    call(&h.app, "ai.consentGrant", json!({ "grant": keys })).await;

    // Lauf nach dem Crawl: sechs Bilder der Startseite, vier davon sendefähig; Zählpixel und SVG mit eigenem Grund.
    let result = run_ai(&h.app, true).await.expect("Lauf");
    assert_eq!(result["end"], "Completed", "{result}");
    let e = entries(&path, image);
    let with = |status: &str| e.values().filter(|s| *s == status).count();
    assert_eq!(e.len(), 6, "{e:?}");
    assert_eq!(with("Success"), 4, "{e:?}");
    assert_eq!(with("Skipped (image too small)"), 1, "{e:?}");
    assert_eq!(with("Skipped (unsupported format)"), 1, "{e:?}");
    assert!(
        e.keys().all(|a| a.contains("/images/")),
        "an der Bild-URL: {e:?}"
    );
    let image_bodies: Vec<Value> = mock.log().iter().map(body).filter(has_image_part).collect();
    assert_eq!(image_bodies.len(), 4);
    assert_eq!(
        count_status(&path, page, "Success"),
        22,
        "Seitenfrage unverändert"
    );

    // Ohne bildfähiges Modell: Status mit Grund, kein Request.
    let blind = "n01-blind";
    let mut only = config_get(&h.app, "main").await;
    only.ai.questions.push(image_question(blind));
    only.ai.active_questions = vec![blind.into()];
    only.ai
        .tasks
        .entry("decision-vision".into())
        .or_default()
        .model = Some(os_model::config::ModelChoice {
        provider: "openai".into(),
        model: "text-embedding-3-small".into(),
        endpoint: "embeddings".into(),
    });
    config_set(&h.app, "main", &only)
        .await
        .expect("Profil nur mit Bildfrage");
    let requests = mock.provider_requests();
    run_ai(&h.app, true).await.expect("Lauf ohne Modell");
    let e = entries(&path, blind);
    assert_eq!(
        e.values()
            .filter(|s| *s == "Skipped (no capable model)")
            .count(),
        5,
        "{e:?}"
    );
    assert_eq!(mock.provider_requests(), requests, "kein Request");
}

// ---------------------------------------------------------------------------------------------------------------
// AI-012 – Voranschlag unkalibriert ±25 %, nach 20 Requests kalibriert ±5 %

fn logged_cost(path: &std::path::Path) -> u64 {
    q_i64(
        path,
        "SELECT COALESCE(SUM(cost_microusd), 0) FROM ai_requests",
    ) as u64
}

fn single_row(estimate: &Value) -> Value {
    let rows = estimate_rows(estimate);
    assert_eq!(rows.len(), 1, "eine Zeile (Aufgabe, Modell): {estimate}");
    rows[0].clone()
}

fn deviation(expected: u64, actual: u64) -> f64 {
    (expected as f64 - actual as f64).abs() / actual as f64
}

// spec: AI-012 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ai_012_estimate_is_within_25_then_5_percent_of_the_logged_cost() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    // Zwei gleich gebaute Fragen (gleich lange Namen und Anweisungen): Die erste liefert die 22 Protokollzeilen der
    // Kalibrierung, die zweite wird danach geschätzt und gesendet.
    let (a, b) = ("n01-cal-a", "n01-cal-b");
    let mut cfg = profile(&site, &[page_question(a, None), page_question(b, None)]);
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);

    let est_a = call(&h.app, "ai.costEstimate", json!({ "tasks": [a] })).await;
    let row_a = single_row(&est_a);
    assert_eq!(row_a["items"], 22, "Items = |S|: {row_a}");
    assert_eq!(row_a["calibrated"], false, "{row_a}");
    let expected_a = row_a["expectedMicroUsd"].as_u64().expect("Preis bekannt");
    assert_eq!(
        row_a["lowMicroUsd"].as_u64(),
        Some(round_ratio(expected_a, 75, 100))
    );
    assert_eq!(
        row_a["highMicroUsd"].as_u64(),
        Some(round_ratio(expected_a, 125, 100))
    );
    outcome(
        &h.app,
        "ai.decisionsRun",
        json!({ "confirmed": true, "tasks": [a] }),
    )
    .await
    .expect("Lauf Frage a");
    let cost_a = logged_cost(&path);
    assert_eq!(q_i64(&path, "SELECT COUNT(*) FROM ai_requests"), 22);
    assert!(
        deviation(expected_a, cost_a) <= 0.25,
        "unkalibriert ±25 %: erwartet {expected_a}, Ist {cost_a}"
    );

    let est_b = call(&h.app, "ai.costEstimate", json!({ "tasks": [b] })).await;
    let row_b = single_row(&est_b);
    assert_eq!(row_b["items"], 22, "{row_b}");
    assert_eq!(
        row_b["calibrated"], true,
        "nach 22 Protokollzeilen kalibriert: {row_b}"
    );
    let expected_b = row_b["expectedMicroUsd"].as_u64().expect("Preis bekannt");
    assert_eq!(
        row_b["lowMicroUsd"].as_u64(),
        Some(round_ratio(expected_b, 9, 10))
    );
    assert_eq!(
        row_b["highMicroUsd"].as_u64(),
        Some(round_ratio(expected_b, 11, 10))
    );
    outcome(
        &h.app,
        "ai.decisionsRun",
        json!({ "confirmed": true, "tasks": [b] }),
    )
    .await
    .expect("Lauf Frage b");
    let cost_b = logged_cost(&path) - cost_a;
    assert!(
        deviation(expected_b, cost_b) <= 0.05,
        "kalibriert ±5 %: erwartet {expected_b}, Ist {cost_b} (unkalibriert wäre {expected_a})"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// AI-070, Nachtrag 28.11.2026 (K4-35) – Optionen der Vorschläge: Bereichsprüfung beim Speichern

// spec: AI-070 [M4]
// spec: AI-075 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn k4_35_suggestion_options_are_range_checked_when_saving() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let original = config_get(&h.app, "main").await;
    let with = |f: &dyn Fn(&mut Value)| -> CrawlConfig {
        let mut v = serde_json::to_value(&original).unwrap();
        f(&mut v["ai"]["suggestions"]);
        serde_json::from_value(v).unwrap()
    };
    let cases: Vec<(&str, CrawlConfig)> = vec![
        (
            "ai.suggestions.candidates",
            with(&|s| s["candidates"] = json!(6)),
        ),
        (
            "ai.suggestions.candidates",
            with(&|s| s["candidates"] = json!(0)),
        ),
        (
            "ai.suggestions.repair_rounds",
            with(&|s| s["repair_rounds"] = json!(4)),
        ),
        (
            "ai.suggestions.rules",
            with(&|s| s["rules"]["pixel_width"] = json!(false)),
        ),
    ];
    for (field, cfg) in &cases {
        let err = config_set(&h.app, "main", cfg)
            .await
            .expect_err("Speicherfehler");
        let text = format!("{err:?}");
        assert!(
            err.field.as_deref().is_some_and(|f| f.starts_with(field)) || text.contains(field),
            "Feldangabe {field}: {text}"
        );
        assert_eq!(
            config_get(&h.app, "main").await,
            original,
            "Profil bleibt unverändert ({field})"
        );
    }

    // Gültige Werte (Grenzen eingeschlossen) werden gespeichert und stehen im Profil.
    let ok = with(&|s| {
        s["candidates"] = json!(2);
        s["repair_rounds"] = json!(0);
        s["rules"]["language"] = json!(false);
    });
    config_set(&h.app, "main", &ok)
        .await
        .expect("gültige Optionen");
    let saved = config_get(&h.app, "main").await;
    assert_eq!(saved.ai.suggestions.candidates, 2);
    assert_eq!(saved.ai.suggestions.repair_rounds, 0);
    assert!(!saved.ai.suggestions.rules.language.0);
    assert!(saved.ai.suggestions.rules.pixel_width.0);
    for (c, r) in [(1, 3), (5, 0)] {
        let edge = with(&|s| {
            s["candidates"] = json!(c);
            s["repair_rounds"] = json!(r);
        });
        config_set(&h.app, "main", &edge)
            .await
            .unwrap_or_else(|e| panic!("Grenzwerte {c}/{r} gültig: {e:?}"));
    }
}

// spec: AI-070 [M4]
#[test]
fn k4_35_profile_validation_reports_the_field_of_each_out_of_range_option() {
    let path = repo_file("tests/fixtures/config/default.osconfig");
    let loaded = CrawlConfig::load_file(&path).expect("Fixture-Profil");
    assert!(
        loaded.config.validate().errors.is_empty(),
        "Vorbedingung: Fixture-Profil gültig: {:?}",
        loaded.config.validate()
    );
    let mut cfg = loaded.config.clone();
    cfg.ai.suggestions.candidates = 6;
    cfg.ai.suggestions.repair_rounds = 4;
    cfg.ai.suggestions.rules.pixel_width.0 = false;
    let report = format!("{:?}", cfg.validate());
    for field in [
        "ai.suggestions.candidates",
        "ai.suggestions.repair_rounds",
        "ai.suggestions.rules.pixel_width",
    ] {
        assert!(report.contains(field), "Feldangabe {field}: {report}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AI-018, Nachtrag 26.11.2026 (B3-5) – Übersicht „KI-Datenfluss“ des zuletzt fokussierten Hauptfensters

// spec: AI-018 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ai_018_data_flow_overview_shows_the_last_focused_main_window() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let mut a = profile(&site, &[page_question("n01-flow-a", None)]);
    a.ai.questions[0]["inputs"] = json!(["url", "title"]);
    let mut b = profile(&site, &[page_question("n01-flow-b", None)]);
    b.ai.questions[0]["inputs"] = json!(["url", "h1", "page_text"]);
    config_set(&h.app, "main", &a)
        .await
        .expect("Entwurf Fenster 1");
    config_set(&h.app, "second", &b)
        .await
        .expect("Entwurf Fenster 2");
    let status = |w: &'static str| {
        let app = h.app.clone();
        async move {
            app.dispatch(CallCtx::for_window(w), "ai.consentStatus", Value::Null)
                .await
                .expect("ai.consentStatus")
        }
    };
    let main = status("main").await;
    let second = status("second").await;
    assert_ne!(
        main, second,
        "Vorbedingung: unterschiedliche aktive Aufgaben"
    );

    os_app::commands::ai_consent::note_main_focus(&h.app, WindowId("main".into()));
    assert_eq!(
        status("settings").await,
        main,
        "zuletzt fokussiert: Fenster 1"
    );
    os_app::commands::ai_consent::note_main_focus(&h.app, WindowId("second".into()));
    assert_eq!(
        status("settings").await,
        second,
        "nach dem Fokuswechsel: Fenster 2"
    );
    // Das Einstellungsfenster selbst zählt nicht als Hauptfenster.
    os_app::commands::ai_consent::note_main_focus(&h.app, WindowId("settings".into()));
    assert_eq!(status("settings").await, second);
}

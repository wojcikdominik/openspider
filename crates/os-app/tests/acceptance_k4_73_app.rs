//! Unabhängige Abnahme der Klärung K4-73 über die App: echter Crawl der Fixture-Site (bzw. einer Site mit
//! `tests/fixtures/ai/site/fields.html`), automatische Ausführung während des Crawls, Kostenvoranschlag `ai.costEstimate`
//! und Lauf nach dem Crawl `ai.decisionsRun` gegen den ai-mock.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md`: AI-032 „Nachtrag 01.12.2026 (Klärung K4-73 …) – nicht erhobene
//! Opt-in-Felder werden weggelassen“ samt Kriterien, das angepasste K4-26-Kriterium, K4-62 (Pflichtfelder), AI-050
//! (Bibliotheksfrage `page-type`) und AI-012 „Nachtrag 01.12.2026 … der Voranschlag schreibt nichts“. Der Produktcode wurde
//! nur gelesen, um die öffentliche Schnittstelle zu finden; Hilfen aus `acceptance_d05_support` (unverändert eingebunden).
//! Testschlüssel nur im Arbeitsspeicher (`MemorySecretStore`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use acceptance_d05_support::*;
use os_app::App;
use os_model::CrawlConfig;
use os_testsite::TestSite;
use serde_json::{json, Value};

const PAGE_TYPE: &str = "page-type";
const SD_LABEL: &str = "Structured Data Types";

/// Profil: ein Thread, `*.test` → Site, Fragen `ids` aktiv (eigene in `own`), automatische Ausführung `auto`,
/// JSON-LD-Extraktion `extraction` (sonst Standard: aus).
fn k_profile(
    site: &TestSite,
    ids: &[&str],
    own: &[Value],
    auto: bool,
    extraction: bool,
) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.analysis.auto_at_end = false;
    c.speed.threads = 1;
    c.network.resolve = vec![format!("*.test=127.0.0.1:{}", site.port())];
    c.ai.enabled = true;
    c.ai.questions = own.to_vec();
    c.ai.active_questions = ids.iter().map(|s| s.to_string()).collect();
    c.ai.auto_run.0 = auto;
    if extraction {
        c.extraction.structured_data.json_ld = true;
    }
    c
}

/// Eigene Seitenfrage (`predicate`) mit den Eingaben `inputs` (Dateiform aus AI-030 samt `required`, K4-62).
fn own_question(id: &str, inputs: Value) -> Value {
    json!({
        "id": id,
        "version": "1.0.0",
        "name": format!("K4-73 {id}"),
        "type": "predicate",
        "instructions": format!("Abnahmefrage {id}: trifft die Aussage auf die Seite zu?"),
        "subject": "page",
        "inputs": inputs,
    })
}

/// Einträge der Frage auf Seiten des Standard-Geltungsbereichs S.
fn in_scope_rows(path: &Path, question: &str, extra: &str) -> i64 {
    q_i64(
        path,
        &format!(
            "SELECT COUNT(*) FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = '{question}' AND u.is_internal = 1 AND lower(u.content_class) = 'html' \
             AND u.status_code = 200 AND u.indexability = 'Indexable' {extra}"
        ),
    )
}

/// Statuszählung der Frage auf Seiten von S.
fn in_scope_counts(path: &Path, question: &str) -> BTreeMap<String, u64> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT a.status, COUNT(*) FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = ?1 AND u.is_internal = 1 AND lower(u.content_class) = 'html' \
             AND u.status_code = 200 AND u.indexability = 'Indexable' GROUP BY a.status",
        )
        .unwrap();
    let rows = stmt
        .query_map([question], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows
}

/// Wartepunkt (kein Zeitbudget): Die Sitzung meldet `Completed`, bevor die KI-Warteschlange leer ist. Gewartet wird, bis
/// keine Laufzeile mehr offen ist und jede Seite von S für die Frage einen Eintrag ohne `Pending…` hat.
async fn wait_ai_end(path: &Path, question: &str) {
    let scope = q_i64(path, IN_SCOPE);
    wait_until("KI-Läufe beendet", Duration::from_secs(180), || {
        q_i64(path, "SELECT COUNT(*) FROM ai_runs WHERE ended_at IS NULL") == 0
            && in_scope_rows(path, question, "") == scope
            && in_scope_rows(path, question, "AND a.status LIKE 'Pending%'") == 0
    })
    .await;
}

/// Inhalt aller KI-Tabellen (`ai…`) und der Metadaten der Crawl-Datei als Text (Zeilen sortiert).
fn ai_tables(path: &Path) -> BTreeMap<String, Vec<String>> {
    let f = ro(path);
    let c = f.conn();
    let mut stmt = c
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND (name LIKE 'ai%' OR name = 'crawl_meta') ORDER BY name",
        )
        .unwrap();
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut out = BTreeMap::new();
    for t in tables {
        let mut cols_stmt = c.prepare("SELECT name FROM pragma_table_info(?1)").unwrap();
        let cols: Vec<String> = cols_stmt
            .query_map([t.as_str()], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        if cols.is_empty() {
            continue;
        }
        let expr = cols
            .iter()
            .map(|c| format!("quote(\"{c}\")"))
            .collect::<Vec<_>>()
            .join(" || '|' || ");
        let mut rows_stmt = c.prepare(&format!("SELECT {expr} FROM \"{t}\"")).unwrap();
        let mut rows: Vec<String> = rows_stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows.sort();
        out.insert(t, rows);
    }
    out
}

/// Voranschlag über `ai.costEstimate` (Abschnitt „KI“): (Einträge, Requests, alle Zeilen ausführbar).
async fn estimate(app: &App) -> (u64, u64, bool) {
    let v = call(app, "ai.costEstimate", Value::Null).await;
    let rows: Vec<Value> = v["sections"]
        .as_array()
        .unwrap_or_else(|| panic!("Abschnitte: {v}"))
        .iter()
        .filter(|s| s["id"] == "ai")
        .flat_map(|s| s["rows"].as_array().cloned().unwrap_or_default())
        .collect();
    let items = rows.iter().map(|r| r["items"].as_u64().unwrap_or(0)).sum();
    let requests = rows
        .iter()
        .map(|r| {
            r["requests"]
                .as_u64()
                .unwrap_or_else(|| panic!("Requestzahl im Voranschlag: {r}"))
        })
        .sum();
    let executable = rows.iter().all(|r| r["executable"] == true);
    (items, requests, executable)
}

fn has_sd_field(body: &Value) -> bool {
    let text = input_text(body).to_lowercase();
    text.contains(&SD_LABEL.to_lowercase()) || text.contains("structured_data_types")
}

/// Decisions-Requests je Adresse (Zeile `URL:` des Textblocks).
fn bodies_by_url(mock: &Mock) -> BTreeMap<String, Vec<Value>> {
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for r in mock.decisions() {
        let b = body(&r);
        let url = request_url(&b).unwrap_or_default();
        out.entry(url).or_default().push(b);
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 1 während des Crawls (automatische Ausführung), Standardprofil

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// spec: AI-039 [M4]
// acceptance: independent
#[tokio::test]
async fn auto_run_in_the_standard_profile_gives_22_results_without_the_field() {
    let _s = serial().await;
    let sd = CrawlConfig::default().extraction.structured_data;
    assert!(
        !sd.json_ld && !sd.microdata && !sd.rdfa,
        "Standardprofil: Extraktion strukturierter Daten aus (K4-26)"
    );
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    h.profile(&k_profile(&site, &[PAGE_TYPE], &[], true, false));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_ai_end(&path, PAGE_TYPE).await;

    assert_eq!(q_i64(&path, IN_SCOPE), 22, "|S| = 22");
    let bodies = mock.decisions();
    assert_eq!(bodies.len(), 22, "22 Requests am Mock");
    for r in &bodies {
        let b = body(r);
        assert!(!has_sd_field(&b), "ohne Feld: {}", input_text(&b));
    }
    let counts = in_scope_counts(&path, PAGE_TYPE);
    assert_eq!(counts.get("Success").copied(), Some(22), "{counts:?}");
    assert!(!counts.contains_key("Skipped (input unavailable)"));
    assert_spec_statuses(&path);
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 1 nach dem Crawl: Voranschlag 22, schreibt nichts, Lauf sendet genau so viele; erneuter Lauf

// spec: AI-032 [M4]
// spec: AI-012 [M4]
// spec: AI-050 [M4]
// acceptance: independent
#[tokio::test]
async fn after_the_crawl_estimate_equals_run_writes_nothing_and_rerun_matches() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    h.profile(&k_profile(&site, &[PAGE_TYPE], &[], false, false));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    assert_eq!(mock.decisions().len(), 0, "ohne automatische Ausführung");

    let before = ai_tables(&path);
    let (items, requests, executable) = estimate(&h.app).await;
    assert_eq!(
        ai_tables(&path),
        before,
        "der Voranschlag schreibt nichts (AI-012, Nachtrag 01.12.2026)"
    );
    assert_eq!(items, 22, "Voranschlag nennt 22 Einträge");
    assert!(executable, "ausführbar");
    assert_eq!(requests, 22);
    assert_eq!(mock.decisions().len(), 0, "Voranschlag sendet nichts");

    run_ai(&h.app, true).await.expect("ai.decisionsRun");
    let sent = mock.decisions().len() as u64;
    assert_eq!(
        sent, requests,
        "Lauf sendet die im Voranschlag genannte Zahl"
    );
    for r in mock.decisions() {
        assert!(!has_sd_field(&body(&r)));
    }
    let counts = in_scope_counts(&path, PAGE_TYPE);
    assert_eq!(counts.get("Success").copied(), Some(22), "{counts:?}");

    // Erneuter Lauf über die Datei mit Ergebnissen.
    let before = ai_tables(&path);
    let (_, requests2, _) = estimate(&h.app).await;
    assert_eq!(ai_tables(&path), before, "der Voranschlag schreibt nichts");
    run_ai(&h.app, true).await.expect("erneuter Lauf");
    assert_eq!(
        mock.decisions().len() as u64 - sent,
        requests2,
        "erneuter Lauf: Voranschlag = Lauf"
    );
    assert_eq!(in_scope_counts(&path, PAGE_TYPE), counts);
    assert_spec_statuses(&path);
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 2 und Gegenprobe zum Weglassen: Seite mit JSON-LD (`fields.html`) und Startseite ohne strukturierte Daten

// spec: AI-032 [M4]
// spec: AI-050 [M4]
// acceptance: independent
#[tokio::test]
async fn extraction_on_sends_the_types_and_the_page_without_data_runs_without_the_field() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let site = fields_site(dir.path()).await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    h.profile(&k_profile(&site, &[PAGE_TYPE], &[], true, true));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_ai_end(&path, PAGE_TYPE).await;

    let by_url = bodies_by_url(&mock);
    let fields = by_url
        .get("http://ai.test/fields")
        .unwrap_or_else(|| panic!("Request für /fields: {:?}", by_url.keys()));
    assert_eq!(fields.len(), 1);
    let line = labelled(&input_text(&fields[0]), SD_LABEL)
        .unwrap_or_else(|| panic!("Feld gesendet: {}", input_text(&fields[0])));
    assert!(
        line.contains("Product") && line.contains("MARK-SD"),
        "Typen der Seite: {line}"
    );
    let start = by_url
        .get("http://ai.test/")
        .unwrap_or_else(|| panic!("Request für /: {:?}", by_url.keys()));
    assert_eq!(
        start.len(),
        1,
        "Seite ohne strukturierte Daten: Frage läuft"
    );
    assert!(
        !has_sd_field(&start[0]),
        "leere Liste → ohne Feld: {}",
        input_text(&start[0])
    );
    let counts = in_scope_counts(&path, PAGE_TYPE);
    assert_eq!(counts.get("Success").copied(), Some(2), "{counts:?}");
}

// spec: AI-032 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test]
async fn standard_profile_omits_the_field_even_for_a_page_with_json_ld_during_and_after() {
    let _s = serial().await;
    // Während des Crawls.
    {
        let dir = tempfile::tempdir().unwrap();
        let site = fields_site(dir.path()).await;
        let mock = Mock::start().await;
        let h = home(&mock, Opts::default());
        h.profile(&k_profile(&site, &[PAGE_TYPE], &[], true, false));
        crawl_to_end(&h.app, START).await;
        let path = crawl_path(&h.app);
        wait_ai_end(&path, PAGE_TYPE).await;
        let by_url = bodies_by_url(&mock);
        let fields = by_url
            .get("http://ai.test/fields")
            .expect("Request für /fields");
        assert!(!has_sd_field(&fields[0]), "{}", input_text(&fields[0]));
        assert_eq!(mock.decisions().len(), 2);
        let counts = in_scope_counts(&path, PAGE_TYPE);
        assert_eq!(counts.get("Success").copied(), Some(2), "{counts:?}");
    }
    // Nach dem Crawl.
    {
        let dir = tempfile::tempdir().unwrap();
        let site = fields_site(dir.path()).await;
        let mock = Mock::start().await;
        let h = home(&mock, Opts::default());
        h.profile(&k_profile(&site, &[PAGE_TYPE], &[], false, false));
        crawl_to_end(&h.app, START).await;
        let path = crawl_path(&h.app);
        let before = ai_tables(&path);
        let (items, requests, _) = estimate(&h.app).await;
        assert_eq!(ai_tables(&path), before, "der Voranschlag schreibt nichts");
        assert_eq!((items, requests), (2, 2));
        run_ai(&h.app, true).await.expect("ai.decisionsRun");
        assert_eq!(
            mock.decisions().len() as u64,
            requests,
            "Voranschlag = Lauf"
        );
        let by_url = bodies_by_url(&mock);
        let fields = by_url
            .get("http://ai.test/fields")
            .expect("Request für /fields");
        assert!(!has_sd_field(&fields[0]), "{}", input_text(&fields[0]));
        assert!(labelled(&input_text(&fields[0]), "Title").is_some());
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 3: Pflichtfeld – während des Crawls und danach kein Request

// spec: AI-032 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test]
async fn required_field_in_the_standard_profile_is_input_unavailable_without_request() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let q = own_question(
        "k473-required",
        json!([{ "field": "structured_data_types", "required": true }, "url", "title"]),
    );
    h.profile(&k_profile(&site, &["k473-required"], &[q], true, false));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_ai_end(&path, "k473-required").await;
    assert_eq!(mock.decisions().len(), 0, "kein Request");
    let counts = in_scope_counts(&path, "k473-required");
    assert_eq!(
        counts.get("Skipped (input unavailable)").copied(),
        Some(22),
        "{counts:?}"
    );

    // Nach dem Crawl: Voranschlag und Lauf senden nichts, die Einträge bleiben.
    let before = ai_tables(&path);
    let (items, requests, executable) = estimate(&h.app).await;
    assert_eq!(ai_tables(&path), before, "der Voranschlag schreibt nichts");
    assert_eq!(requests, 0);
    assert!(
        items == 0 || !executable,
        "nicht als ausführbar gezählt (items {items}, ausführbar {executable})"
    );
    let _ = run_ai(&h.app, true).await;
    assert_eq!(mock.decisions().len(), 0);
    assert_eq!(in_scope_counts(&path, "k473-required"), counts);
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 4: einziges Feld → `Skipped (empty input)`

// spec: AI-032 [M4]
// acceptance: independent
#[tokio::test]
async fn only_field_in_the_standard_profile_is_empty_input() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let q = own_question("k473-only", json!(["structured_data_types"]));
    h.profile(&k_profile(&site, &["k473-only"], &[q], true, false));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_ai_end(&path, "k473-only").await;
    assert_eq!(mock.decisions().len(), 0, "nichts wird gesendet");
    let counts = in_scope_counts(&path, "k473-only");
    assert_eq!(
        counts.get("Skipped (empty input)").copied(),
        Some(22),
        "{counts:?}"
    );
    let (_, requests, _) = estimate(&h.app).await;
    assert_eq!(requests, 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Vorhandene `Skipped (input unavailable)` einer älteren Datei werden nicht umgestellt; Voranschlag = Lauf

// spec: AI-032 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test]
async fn old_input_unavailable_entries_stay_and_the_estimate_matches_the_run() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    h.profile(&k_profile(&site, &[PAGE_TYPE], &[], false, false));
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    close(&h.app).await;

    let old = [
        "http://ai.test/products/1",
        "http://ai.test/products/2",
        "http://ai.test/guides/1",
    ];
    {
        let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
        let version = os_ai::decisions::library::bundled()
            .unwrap()
            .into_iter()
            .find(|q| q.id == PAGE_TYPE)
            .unwrap()
            .version
            .to_string();
        let rows: Vec<_> = old
            .iter()
            .map(|a| {
                let id: i64 = f
                    .conn()
                    .query_row("SELECT id FROM urls WHERE address = ?1", [a], |r| r.get(0))
                    .unwrap_or_else(|e| panic!("{a}: {e}"));
                os_store::ai::answers::AnswerRow::status_only(
                    id,
                    PAGE_TYPE,
                    &version,
                    "",
                    "{}",
                    "Skipped (input unavailable)",
                )
            })
            .collect();
        os_store::ai::answers::upsert_all(f.conn(), &rows).unwrap();
    }
    open(&h.app, &path).await;

    let before = ai_tables(&path);
    let (_, requests, _) = estimate(&h.app).await;
    assert_eq!(ai_tables(&path), before, "der Voranschlag schreibt nichts");
    assert_eq!(requests, 19);
    run_ai(&h.app, true).await.expect("ai.decisionsRun");
    assert_eq!(
        mock.decisions().len() as u64,
        requests,
        "Voranschlag = Lauf"
    );
    for a in old {
        assert_eq!(
            status_of(&path, a, PAGE_TYPE).as_deref(),
            Some("Skipped (input unavailable)"),
            "{a} wird nicht nachträglich umgestellt"
        );
    }
    let counts = in_scope_counts(&path, PAGE_TYPE);
    assert_eq!(counts.get("Success").copied(), Some(19), "{counts:?}");
}

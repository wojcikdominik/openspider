//! Unabhängige Abnahme M4-D02b (os-app): Laufsteuerung über die Commands der App – Auswahl der Einträge je Aktion über
//! `ai.decisionsRun` (Matrix „Aktion × Status“), Voranschlag = Lauf über `ai.costEstimate`, „Budget erhöhen und
//! fortsetzen“ mit echtem Budgetende, „Neu analysieren“ mit `Skipped (input unavailable)`, „Stoppen“, während nur noch die
//! KI-Warteschlange läuft, Bestätigung während des Crawls, Sperren (laufend, unterbrochen, fremd geführt), Schalter aus
//! und der Pausenhinweis über `ai.runStatus`.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` (AI-012, AI-013, AI-015, AI-017, AI-020 mit den Nachträgen
//! 26.11./28.11.2026, AI-031, AI-038, AI-039, AI-010 Klärung K4-100) und `docs/spec/05-ui.md` UI-004 (Nachträge 29.11.2026)
//! sowie den Auflagen E14 (1) – (5) aus `docs/plan/M4-reports/n01-auflagen.md`. Echter Crawl der Fixture-Site
//! `tests/fixtures/ai/site/`, ai-mock, nur erfundene Schlüssel.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;
#[path = "../../os-store/tests/acceptance_k11_support/mod.rs"]
mod k11;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acceptance_d05_support::*;
use os_app::dto::config::CrawlConfigDto;
use os_model::budget::{BudgetLimits, MicroUsd};
use os_model::{Clock, CrawlConfig, CrawlState, SystemClock};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;
use serde_json::{json, Value};

const QA: &str = "d02b-a";
const QB: &str = "d02b-b";

/// Statuswerte aus der Tabelle von AI-020 (Nachträge 24.11. und 26.11.2026), die der Test von Hand setzt; `Refusal`
/// entsteht echt, `Skipped (scope)` tragen die drei URLs außerhalb von S, die übrigen Paare bleiben `Success`.
const SET: [&str; 24] = [
    "Success (cached)",
    "Pending",
    "Pending (batch)",
    "Pending (confirmation)",
    "Pending (consent)",
    "Skipped (segment)",
    "Skipped (empty input)",
    "Skipped (policy)",
    "Skipped (no capable model)",
    "Skipped (image too large)",
    "Skipped (unsupported format)",
    "Skipped (no declared language)",
    "Skipped (price unknown)",
    "Skipped (input unavailable)",
    "Budget exceeded",
    "Quota exceeded",
    "Error: Missing API key",
    "Error: Timeout nach 30 s",
    "Error: Invalid output",
    "Error: Missing answer",
    "Error: Batch expired",
    "Error: Connection failed",
    "Error: Output limit reached",
    "Error: 500 Internal Server Error",
];

/// Die Aktionen dieses Pakets als Argumente von `ai.decisionsRun` (`selection`, optional `model`).
const SELECTIONS: [&str; 4] = ["open", "failed", "budgetExceeded", "refusals"];

fn other_model() -> Value {
    json!({ "provider": "openai", "model": "gpt-6-luna", "endpoint": "responses" })
}

/// Seitenfrage `predicate` mit Version und Anweisung.
fn q(id: &str, inputs: &[&str], version: &str, instructions: &str) -> Value {
    json!({
        "id": id,
        "version": version,
        "name": format!("D02b {id}"),
        "type": "predicate",
        "instructions": instructions,
        "subject": "page",
        "inputs": inputs,
    })
}

fn q1(id: &str, inputs: &[&str]) -> Value {
    q(
        id,
        inputs,
        "1.0.0",
        &format!("Abnahmefrage {id}: trifft die Aussage auf die Seite zu?"),
    )
}

fn args(selection: &str, model: Option<&Value>) -> Value {
    let mut a =
        json!({ "tasks": [], "sample": null, "budgetMicroUsd": null, "selection": selection });
    if let Some(m) = model {
        a["model"] = m.clone();
    }
    a
}

fn run_args(selection: &str, model: Option<&Value>) -> Value {
    let mut a = args(selection, model);
    a["confirmed"] = json!(true);
    a
}

fn error_text(e: &os_app::CmdError) -> String {
    serde_json::to_string(e).unwrap_or_else(|_| format!("{e:?}"))
}

/// Soll aus der Spec: sendet die Aktion einen Eintrag mit Status `status`?
fn soll(selection: &str, status: &str) -> bool {
    match selection {
        "open" => matches!(
            status,
            "Pending" | "Pending (confirmation)" | "Pending (consent)" | "Skipped (price unknown)"
        ),
        "failed" => {
            status.starts_with("Error: ")
                || status == "Quota exceeded"
                || status == "Budget exceeded"
        }
        "budgetExceeded" => status == "Budget exceeded",
        "refusals" => status == "Refusal",
        other => panic!("{other}"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    version: String,
    status: String,
    source: String,
    model: String,
}

/// Alle Einträge der Datei je (Adresse, Frage, Version).
fn rows(path: &Path) -> BTreeMap<(String, String), Row> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT u.address, a.question_id, a.question_version, a.status, IFNULL(a.source, ''), IFNULL(a.model, '') \
             FROM ai_answers a JOIN urls u ON u.id = a.url_id",
        )
        .unwrap();
    let out = stmt
        .query_map([], |r| {
            Ok((
                (
                    r.get::<_, String>(0)?,
                    format!("{}@{}", r.get::<_, String>(1)?, r.get::<_, String>(2)?),
                ),
                Row {
                    version: r.get::<_, String>(2)?,
                    status: r.get::<_, String>(3)?,
                    source: r.get::<_, String>(4)?,
                    model: r.get::<_, String>(5)?,
                },
            ))
        })
        .unwrap()
        .collect::<Result<BTreeMap<_, _>, _>>()
        .unwrap();
    out
}

fn qid(key: &str) -> &str {
    key.split('@').next().unwrap_or(key)
}

/// POST-Requests an Anbieter-Routen in Eingangsreihenfolge.
fn provider_log(mock: &Mock) -> Vec<os_testsite::mocks::ai::RequestRecord> {
    mock.log()
        .into_iter()
        .filter(|r| {
            r.method == "POST"
                && !r.path.contains("__mock")
                && !r.path.ends_with("/scenario")
                && !r.path.ends_with("/release")
        })
        .collect()
}

/// Gesendete Paare (Adresse, Frage) ab Position `from` des Anbieterprotokolls; Requests ohne Fragenliste (strukturierte
/// Ausgabe) zählen mit der Frage `?`.
fn sent_pairs(mock: &Mock, from: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for r in provider_log(mock).iter().skip(from) {
        let b = body(r);
        let url = request_url(&b).unwrap_or_else(|| format!("? {}", r.path));
        let names = question_names(&b);
        if names.is_empty() {
            out.push((url.clone(), "?".to_string()));
        }
        for n in names {
            // Die Decisions API trägt als `name` die Kennung mit `_` statt `-`.
            out.push((url.clone(), n.replace('_', "-")));
        }
    }
    out
}

/// Summe von `items` und `requests` der KI-Zeilen eines Voranschlags.
fn estimate_counts(view: &Value) -> (u64, u64) {
    let mut items = 0;
    let mut requests = 0;
    for section in view["sections"].as_array().cloned().unwrap_or_default() {
        for row in section["rows"].as_array().cloned().unwrap_or_default() {
            items += row["items"].as_u64().unwrap_or(0);
            requests += row["requests"].as_u64().unwrap_or(0);
        }
    }
    (items, requests)
}

fn auto_off(cfg: &mut CrawlConfig) {
    cfg.ai.auto_run.0 = false;
}

fn sql_text(s: &str) -> String {
    s.replace('\'', "''")
}

// =================================================================================================================
// Matrix „Aktion × Status“ über ai.decisionsRun
// =================================================================================================================

struct Matrix {
    mock: Mock,
    _site: TestSite,
    h: Home,
    path: PathBuf,
    /// Zustand vor der Aktion.
    before: BTreeMap<(String, String), Row>,
}

/// Crawl der Fixture-Site mit zwei Seitenfragen; erster Lauf mit zwei echten Refusals; danach je ein Paar in jedem
/// Statuswert aus AI-020 und die Cache-Einträge der Erfolge gelöscht (jede falsche Auswahl wird im Mock-Log sichtbar).
async fn matrix() -> Matrix {
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(
        &site,
        &[q1(QA, &["url", "title"]), q1(QB, &["url", "title"])],
    );
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    mock.scenario("openai", "refusal", 2).await;
    run_ai(&h.app, true).await.expect("erster Lauf");
    assert_eq!(mock.decisions().len(), 22, "erster Lauf: 22 Requests");
    close(&h.app).await;
    let all = rows(&path);
    let refusals = all.values().filter(|r| r.status == "Refusal").count();
    assert_eq!(refusals, 2, "Vorbedingung: zwei echte Refusals: {all:?}");
    let successes: Vec<(String, String)> = all
        .iter()
        .filter(|(_, r)| r.status == "Success")
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(successes.len(), 42, "Vorbedingung: {all:?}");
    let mut sql = String::new();
    for ((addr, key), st) in successes.iter().zip(SET.iter()) {
        sql.push_str(&format!(
            "UPDATE ai_answers SET status = '{st}' WHERE question_id = '{}' \
             AND url_id = (SELECT id FROM urls WHERE address = '{}');\n",
            qid(key),
            sql_text(addr)
        ));
    }
    sql.push_str("DELETE FROM ai_cache WHERE status <> 'Refusal';\n");
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        f.conn().execute_batch(&sql).unwrap();
    }
    open(&h.app, &path).await;
    let before = rows(&path);
    let distinct: BTreeSet<&str> = before.values().map(|r| r.status.as_str()).collect();
    assert_eq!(
        distinct.len(),
        27,
        "alle Statuswerte vertreten: {distinct:?}"
    );
    Matrix {
        mock,
        _site: site,
        h,
        path,
        before,
    }
}

/// Voranschlag und Lauf einer Aktion auf der Matrix-Datei; Soll/Ist je Status als `MATRIX app …` im Log.
async fn app_matrix(selection: &str, model: Option<Value>) {
    let _s = serial().await;
    let m = matrix().await;
    let label = if model.is_some() {
        format!("{selection}+model")
    } else {
        selection.to_string()
    };
    let est = call(&m.h.app, "ai.costEstimate", args(selection, model.as_ref())).await;
    let after_estimate = rows(&m.path);
    let (items, requests) = estimate_counts(&est);
    let mark = provider_log(&m.mock).len();
    outcome(
        &m.h.app,
        "ai.decisionsRun",
        run_args(selection, model.as_ref()),
    )
    .await
    .unwrap_or_else(|e| panic!("{label}: Lauf: {e:?}"));
    let log = provider_log(&m.mock);
    let new_requests = &log[mark..];
    let sent = sent_pairs(&m.mock, mark);
    let after = rows(&m.path);
    let want: BTreeSet<(String, String)> = m
        .before
        .iter()
        .filter(|(_, r)| soll(selection, &r.status))
        .map(|((a, k), _)| (a.clone(), qid(k).to_string()))
        .collect();
    let mut failures = Vec::new();
    let sent_urls: BTreeSet<String> = sent.iter().map(|(u, _)| u.clone()).collect();
    for ((addr, key), r) in &m.before {
        let pair = (addr.clone(), qid(key).to_string());
        let soll_sent = want.contains(&pair);
        let ist_sent = if model.is_some() {
            (sent_urls.contains(addr) && soll(selection, &r.status))
                || sent.iter().any(|p| p == &pair)
        } else {
            sent.iter().any(|p| p == &pair)
        };
        eprintln!(
            "MATRIX app {label} | {} | soll {soll_sent} | ist {ist_sent}",
            r.status
        );
        if soll_sent != ist_sent {
            failures.push(format!(
                "{} ({addr}, {key}): soll gesendet = {soll_sent}, ist = {ist_sent}",
                r.status
            ));
        }
        let now = after.get(&(addr.clone(), key.clone()));
        match now {
            Some(n) if soll_sent => {
                // Mit anderem Modell liefert der ai-mock für diese Testfrage über die strukturierte Ausgabe keine gültige
                // Antwort (Reparaturrunde, AI-021); geprüft werden dort Auswahl, Ziel und neuer Weg.
                let ok = n.status == "Success"
                    || (model.is_some() && n.status == "Error: Invalid output");
                if !ok {
                    failures.push(format!(
                        "{} ({addr}): danach {} statt Success",
                        r.status, n.status
                    ));
                }
                if model.is_some() && (n.model != "gpt-6-luna" || n.source == r.source) {
                    failures.push(format!(
                        "{} ({addr}): Quelle/Modell zeigen nicht den neuen Weg ({} / {} vorher {} / {})",
                        r.status, n.source, n.model, r.source, r.model
                    ));
                }
            }
            Some(n) if n != r => failures.push(format!(
                "{} ({addr}, {key}): nicht ausgewählt, aber verändert zu {}",
                r.status, n.status
            )),
            None => failures.push(format!("{} ({addr}, {key}): Zeile fehlt", r.status)),
            _ => {}
        }
    }
    if model.is_some() {
        // Urls der Refusals: je Refusal genau ein Request an das gewählte Modell (AI-038).
        let want_urls: BTreeSet<String> = want.iter().map(|(a, _)| a.clone()).collect();
        if sent_urls != want_urls {
            failures.push(format!(
                "mit anderem Modell: Requests {} für {sent_urls:?}, Soll {} für {want_urls:?}",
                new_requests.len(),
                want.len()
            ));
        }
        for r in new_requests {
            let b = body(r);
            if !r.path.ends_with("/v1/responses") || b["model"] != "gpt-6-luna" {
                failures.push(format!(
                    "Request nicht an das gewählte Modell: {} {}",
                    r.path, b["model"]
                ));
            }
        }
    }
    eprintln!(
        "ESTIMATE app {label}: Voranschlag Items {items}, Requests {requests}; Lauf {} Einträge in {} Requests; Soll {}",
        sent.len(),
        new_requests.len(),
        want.len()
    );
    if items != want.len() as u64 {
        failures.push(format!("Voranschlag Items {items} ≠ Soll {}", want.len()));
    }
    if model.is_none() && requests != new_requests.len() as u64 {
        failures.push(format!(
            "Voranschlag Requests {requests} ≠ Requests des Laufs {}",
            new_requests.len()
        ));
    }
    if after_estimate != m.before {
        let changed: Vec<String> = m
            .before
            .iter()
            .filter_map(|(k, r)| match after_estimate.get(k) {
                Some(n) if n != r => Some(format!("{}: {} → {}", k.0, r.status, n.status)),
                None => Some(format!("{}: Zeile entfernt", k.0)),
                _ => None,
            })
            .collect();
        failures.push(format!(
            "Voranschlag verändert die Crawl-Datei ({} Zeilen): {changed:?}",
            changed.len()
        ));
    }
    assert!(failures.is_empty(), "{label}:\n{}", failures.join("\n"));
}

// spec: AI-039 [M4]
// spec: AI-020 [M4]
// spec: AI-012 [M4]
// spec: AI-010 [M4]
// acceptance: independent
// „KI-Analyse starten“ über `ai.decisionsRun`: nur offene bzw. wartende Einträge und `Skipped (price unknown)` mit bekanntem
// Preis (K4-100); kein fertiger Eintrag, kein `Pending (batch)`; Voranschlag = Lauf, ohne Änderung der Datei.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn matrix_start() {
    app_matrix("open", None).await;
}

// spec: AI-020 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn matrix_retry_failed() {
    app_matrix("failed", None).await;
}

// spec: AI-013 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn matrix_raise_budget() {
    app_matrix("budgetExceeded", None).await;
}

// spec: AI-015 [M4]
// spec: AI-038 [M4]
// spec: AI-012 [M4]
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn matrix_retry_refusals() {
    app_matrix("refusals", None).await;
}

// spec: AI-038 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// „Refusals mit anderem Modell erneut versuchen“: genau 1 Request je Refusal an das gewählte Modell; Quelle/Modell zeigen
// den neuen Weg; sonst nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn matrix_retry_refusals_with_another_model() {
    app_matrix("refusals", Some(other_model())).await;
}

// =================================================================================================================
// „Budget erhöhen und fortsetzen“ mit echtem Budgetende (AI-013)
// =================================================================================================================

struct EnvGuard(&'static str);

impl Drop for EnvGuard {
    fn drop(&mut self) {
        std::env::remove_var(self.0);
    }
}

/// Preisdatei für Tests (08 Konventionen, `OPENSPIDER_AI_PRICING_FILE`): wie die mitgelieferte Tabelle, aber
/// `gpt-6-luna` über die Decisions API zu 1.000 USD je 1 Mio. Eingabe-Tokens, damit ein Request messbar Budget kostet.
fn expensive_pricing(dir: &Path) -> EnvGuard {
    let mut doc: Value = serde_json::from_str(
        &std::fs::read_to_string(repo_file("resources/ai/pricing.json")).unwrap(),
    )
    .unwrap();
    let mut found = false;
    for e in doc["prices"].as_array_mut().unwrap() {
        if e["model"] == "gpt-6-luna" && e["endpoint"] == "decisions" {
            e["input_per_million"] = json!(1000);
            found = true;
        }
    }
    assert!(found, "Preiseintrag gpt-6-luna/decisions");
    let file = dir.join("ai-d02b-tests-pricing.json");
    std::fs::write(&file, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    std::env::set_var("OPENSPIDER_AI_PRICING_FILE", &file);
    EnvGuard("OPENSPIDER_AI_PRICING_FILE")
}

// spec: AI-013 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// „Budget erhöhen und fortsetzen sendet nur die Einträge mit `Budget exceeded`; bereits erfolgreiche Einträge werden nicht
// erneut angefragt“: Crawl-Budget 0,40 USD bei rund 0,13 USD je Request → einige `Success`, der Rest `Budget exceeded`;
// Budget über `ai.settingsSet { raiseBudget }` erhöhen, Lauf mit Auswahl `budgetExceeded` → genau diese Einträge, keiner
// der erfolgreichen; der Voranschlag nennt dieselbe Zahl.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn raise_budget_and_continue_after_a_real_budget_end() {
    let _s = serial().await;
    let dir = tempfile::tempdir().unwrap();
    let _env = expensive_pricing(dir.path());
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[q1(QA, &["url", "title"])]);
    auto_off(&mut cfg);
    cfg.ai.budget.crawl = MicroUsd(400_000);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    run_ai(&h.app, true).await.expect("erster Lauf");
    let first = rows(&path);
    let success: BTreeSet<String> = first
        .iter()
        .filter(|(_, r)| r.status == "Success")
        .map(|(k, _)| k.0.clone())
        .collect();
    let exceeded: BTreeSet<String> = first
        .iter()
        .filter(|(_, r)| r.status == "Budget exceeded")
        .map(|(k, _)| k.0.clone())
        .collect();
    assert!(
        !success.is_empty() && !exceeded.is_empty() && success.len() + exceeded.len() == 22,
        "Vorbedingung: Budgetende im ersten Lauf ({} Success, {} Budget exceeded): {:?}",
        success.len(),
        exceeded.len(),
        statuses(&path, QA)
    );
    assert_eq!(mock.decisions().len(), success.len());

    let limits = BudgetLimits {
        crawl: MicroUsd(50_000_000),
        ..BudgetLimits::default()
    };
    call(
        &h.app,
        "ai.settingsSet",
        json!({ "raiseBudget": serde_json::to_value(&limits).unwrap() }),
    )
    .await;
    let est = call(&h.app, "ai.costEstimate", args("budgetExceeded", None)).await;
    let (items, requests) = estimate_counts(&est);
    let mark = mock.decisions().len();
    outcome(&h.app, "ai.decisionsRun", run_args("budgetExceeded", None))
        .await
        .expect("Budget erhöhen und fortsetzen");
    let urls: Vec<String> = mock.decision_urls()[mark..].to_vec();
    let sent: BTreeSet<String> = urls.iter().cloned().collect();
    assert_eq!(sent, exceeded, "genau die Einträge mit `Budget exceeded`");
    assert_eq!(urls.len(), exceeded.len(), "keiner doppelt");
    assert!(
        sent.is_disjoint(&success),
        "kein erfolgreicher Eintrag erneut"
    );
    assert_eq!(
        count_status(&path, QA, "Success"),
        22,
        "{:?}",
        statuses(&path, QA)
    );
    assert_eq!(
        (items, requests),
        (exceeded.len() as u64, exceeded.len() as u64),
        "Voranschlag = Lauf"
    );
}

// =================================================================================================================
// „Neu analysieren“ (AI-031, E14 (4))
// =================================================================================================================

// spec: AI-031 [M4]
// spec: AI-020 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// AI-031: nach einer neuen Fragenversion sendet erst „Neu analysieren“ Requests; E14 (4) / AI-020 Nachtrag 26.11.2026:
// Einträge, deren Eingabefeld nicht verfügbar ist, werden nicht ohne das Feld gesendet, sondern bleiben `Skipped (input
// unavailable)`. Die Oberfläche löst „Neu analysieren“ als Lauf über die veralteten Fragen aus (`tasks` = deren IDs).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reanalyse_after_a_new_version_skips_unavailable_inputs() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let text = "d02b-text";
    let title = "d02b-title";
    let mut cfg = profile(
        &site,
        &[
            q1(text, &["url", "page_text"]),
            q1(title, &["url", "title"]),
        ],
    );
    auto_off(&mut cfg);
    cfg.ai.store_inputs.0 = false;
    cfg.extraction.store_html = false;
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    run_ai(&h.app, true).await.expect("erster Lauf");
    assert_eq!(count_status(&path, text, "Skipped (input unavailable)"), 22);
    assert_eq!(count_status(&path, title, "Success"), 22);
    assert_eq!(mock.decisions().len(), 22);

    // Neue Version beider Fragen (geänderte Anweisung) über den Konfigurationsdialog.
    let dto = call(&h.app, "config.get", Value::Null).await;
    let mut current: CrawlConfig = serde_json::from_value(dto["config"].clone()).unwrap();
    current.ai.questions = vec![
        q(
            text,
            &["url", "page_text"],
            "1.1.0",
            "Neue Anweisung: beschreibt der Text ein Produkt?",
        ),
        q(
            title,
            &["url", "title"],
            "1.1.0",
            "Neue Anweisung: nennt der Title ein Produkt?",
        ),
    ];
    let set = serde_json::to_value(CrawlConfigDto {
        schema_version: current.schema_version,
        generator: current.generator.clone(),
        config: serde_json::to_value(&current).unwrap(),
    })
    .unwrap();
    call(&h.app, "config.set", set).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        mock.decisions().len(),
        22,
        "ohne „Neu analysieren“ kein Request"
    );

    let mut a = args("open", None);
    a["tasks"] = json!([text, title]);
    let est = call(&h.app, "ai.costEstimate", a.clone()).await;
    let (items, requests) = estimate_counts(&est);
    a["confirmed"] = json!(true);
    outcome(&h.app, "ai.decisionsRun", a)
        .await
        .expect("Neu analysieren");
    let new: Vec<Value> = mock.decisions()[22..].iter().map(body).collect();
    assert_eq!(new.len(), 22, "22 Requests für die neue Title-Version");
    for b in &new {
        let names = question_names(b);
        assert!(
            names.len() == 1 && names[0].contains("title") && !names[0].contains("text"),
            "nur die Title-Frage: {names:?}"
        );
        assert!(
            labelled(&input_text(b), "Page Text").is_none(),
            "kein Seitentext gesendet"
        );
    }
    let after = rows(&path);
    let count = |id: &str, v: &str, st: &str| {
        after
            .iter()
            .filter(|((_, k), r)| qid(k) == id && r.version == v && r.status == st)
            .count()
    };
    assert_eq!(count(title, "1.1.0", "Success"), 22, "{after:?}");
    assert_eq!(
        count(text, "1.1.0", "Skipped (input unavailable)"),
        22,
        "{after:?}"
    );
    assert_eq!((items, requests), (22, 22), "Voranschlag = Lauf");
}

// =================================================================================================================
// „Stoppen“, während nur noch die KI-Warteschlange läuft (E14 (2), AI-020 „Gestoppt (endgültig)“)
// =================================================================================================================

async fn run_status(app: &os_app::App) -> Value {
    call(app, "ai.runStatus", Value::Null).await
}

// spec: AI-020 [M4]
// spec: AI-039 [M4]
// spec: AI-012 [M4]
// acceptance: independent
// Automatische Ausführung, Request 1 gehalten, der Crawl endet (`Completed`) → `ai.runStatus` meldet einen laufenden
// KI-Lauf (sonst zeigt die Oberfläche kein „Stoppen“); „Stoppen“ (`crawl.stop`) → der gehaltene Request wird übernommen,
// danach kein weiterer Request; 21 Einträge `Pending`, nichts verloren; „KI-Analyse starten“ danach: Voranschlag über 21
// Einträge, genau 21 Requests, kein Fertiger erneut.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_while_only_the_ai_queue_runs() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let cfg = profile(&site, &[q1(QA, &["url", "title"])]);
    h.profile(&cfg);
    mock.hold(1).await;
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    mock.wait_held(1).await;
    assert_eq!(state(&h.app), Some(CrawlState::Completed));
    let status = run_status(&h.app).await;
    assert_eq!(
        status["running"], true,
        "KI-Warteschlange läuft nach dem Crawl-Ende: {status}"
    );

    let app2 = h.app.clone();
    let stop = tokio::spawn(async move { app2.dispatch(ctx(), "crawl.stop", Value::Null).await });
    tokio::time::sleep(Duration::from_millis(1000)).await;
    mock.release(None).await;
    let stopped = tokio::time::timeout(Duration::from_secs(30), stop)
        .await
        .expect("Stoppen endet")
        .unwrap();
    assert!(stopped.is_ok(), "Stoppen: {stopped:?}");
    let start = Instant::now();
    loop {
        if run_status(&h.app).await["running"] == false {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "KI-Lauf endet nach „Stoppen“"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    mock.release(None).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(
        mock.decisions().len(),
        1,
        "nach dem Stoppen kein weiterer Request"
    );
    assert_eq!(
        count_status(&path, QA, "Success"),
        1,
        "{:?}",
        statuses(&path, QA)
    );
    assert_eq!(
        count_status(&path, QA, "Pending"),
        21,
        "{:?}",
        statuses(&path, QA)
    );
    assert_eq!(count_status(&path, QA, "Skipped (scope)"), 3);

    let est = call(&h.app, "ai.costEstimate", args("open", None)).await;
    let (items, requests) = estimate_counts(&est);
    assert_eq!(
        (items, requests),
        (21, 21),
        "Voranschlag über die offenen Einträge: {est}"
    );
    run_ai(&h.app, true).await.expect("KI-Analyse starten");
    assert_eq!(mock.decisions().len(), 22, "genau 21 weitere Requests");
    let urls = mock.decision_urls();
    let set: BTreeSet<&String> = urls.iter().collect();
    assert_eq!(set.len(), urls.len(), "kein Eintrag doppelt: {urls:?}");
    assert_eq!(count_status(&path, QA, "Success"), 22);
}

// =================================================================================================================
// Bestätigung während des Crawls (E14 (1))
// =================================================================================================================

/// Laufender Crawl mit automatischer Ausführung und Schwelle 1 µUSD: Einträge warten auf die Bestätigung.
async fn awaiting_confirmation(mock: &Mock, site: &TestSite) -> (Home, PathBuf) {
    let h = home(
        mock,
        Opts {
            threshold: 1,
            ..Opts::default()
        },
    );
    let mut cfg = profile(site, &[q1(QA, &["url", "title"])]);
    cfg.speed.max_urls_per_sec = Some(2.0);
    h.profile(&cfg);
    start_crawl(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_until(
        "Einträge warten auf Bestätigung",
        Duration::from_secs(60),
        || count_status(&path, QA, "Pending (confirmation)") >= 2,
    )
    .await;
    (h, path)
}

// spec: AI-012 [M4]
// spec: AI-020 [M4]
// spec: AI-039 [M4]
// acceptance: independent
// E14 (1): Während des Crawls warten Einträge `Pending (confirmation)`; `ai.runStatus` meldet das Warten (die Oberfläche
// zeigt die Bestätigung); ohne Bestätigung geht kein Request hinaus; `ai.decisionsRun` mit `confirmed: true` gibt sie frei
// (Antwort „Confirmed“, keine neue Laufzeile).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn confirmation_during_the_crawl() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let (h, path) = awaiting_confirmation(&mock, &site).await;
    let status = run_status(&h.app).await;
    assert_eq!(status["awaitingConfirmation"], true, "{status}");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(mock.provider_requests(), 0, "ohne Bestätigung kein Request");
    let runs = q_i64(&path, "SELECT COUNT(*) FROM ai_runs");
    let answer = call(&h.app, "ai.decisionsRun", run_args("open", None)).await;
    assert_eq!(answer["end"], "Confirmed", "{answer}");
    wait_until(
        "Requests nach der Bestätigung",
        Duration::from_secs(60),
        || count_status(&path, QA, "Success") >= 1,
    )
    .await;
    assert_eq!(
        q_i64(&path, "SELECT COUNT(*) FROM ai_runs"),
        runs,
        "keine neue Laufzeile"
    );
    call(&h.app, "crawl.stop", Value::Null).await;
}

// spec: AI-020 [M4]
// spec: AI-039 [M4]
// acceptance: independent
// AI-020 Nachtrag 28.11.2026: Bei laufendem Crawl wird jeder Auftrag abgewiesen; „einzige Ausnahme“ ist derselbe Auftrag
// („KI-Analyse starten“) als Antwort auf den Kostenvoranschlag. „Fehlgeschlagene erneut anfragen“, „Budget erhöhen und
// fortsetzen“ und „Refusals erneut versuchen“ sind bei laufendem Crawl deaktiviert (AI-039 K4-13, AI-020) – auch mit
// `confirmed: true` gibt ihr Command die wartenden Einträge nicht frei.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn other_actions_do_not_confirm_a_running_crawl() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let (h, _path) = awaiting_confirmation(&mock, &site).await;
    let mut accepted = Vec::new();
    for selection in ["failed", "budgetExceeded", "refusals"] {
        if let Ok(v) = try_call(&h.app, "ai.decisionsRun", run_args(selection, None)).await {
            accepted.push(format!("{selection}: {v}"));
        }
    }
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let requests = mock.provider_requests();
    call(&h.app, "crawl.stop", Value::Null).await;
    assert!(
        accepted.is_empty() && requests == 0,
        "bei laufendem Crawl angenommen: {accepted:?}; Requests danach {requests}"
    );
}

// =================================================================================================================
// Sperren: laufender, unterbrochener, fremd geführter Crawl
// =================================================================================================================

fn all_actions() -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = SELECTIONS
        .iter()
        .map(|s| (s.to_string(), run_args(s, None)))
        .collect();
    out.push((
        "refusals+model".to_string(),
        run_args("refusals", Some(&other_model())),
    ));
    out
}

// spec: AI-039 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Bei laufendem Crawl (automatische Ausführung aus) lehnt `ai.decisionsRun` jede Aktion dieses Pakets ab, auch mit
// `confirmed: true`; kein Request, keine Laufzeile.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn running_crawl_refuses_every_action() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[q1(QA, &["url", "title"])]);
    auto_off(&mut cfg);
    cfg.speed.max_urls_per_sec = Some(2.0);
    h.profile(&cfg);
    start_crawl(&h.app, START).await;
    let path = crawl_path(&h.app);
    wait_until("einige URLs", Duration::from_secs(60), || {
        q_i64(&path, CRAWLED) >= 3
    })
    .await;
    let runs = q_i64(&path, "SELECT COUNT(*) FROM ai_runs");
    let mut accepted = Vec::new();
    for (name, a) in all_actions() {
        if let Ok(v) = try_call(&h.app, "ai.decisionsRun", a).await {
            accepted.push(format!("{name}: {v}"));
        }
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let requests = mock.provider_requests();
    let runs_after = q_i64(&path, "SELECT COUNT(*) FROM ai_runs");
    call(&h.app, "crawl.stop", Value::Null).await;
    assert!(accepted.is_empty(), "angenommen: {accepted:?}");
    assert_eq!(requests, 0, "kein Request");
    assert_eq!(runs_after, runs, "keine Laufzeile");
}

// spec: AI-020 [M4]
// spec: AI-039 [M4]
// spec: AI-013 [M4]
// acceptance: independent
// „Kein KI-Lauf auf einem unterbrochenen Crawl“: jede Aktion dieses Pakets wird mit „Crawl ist unterbrochen – zuerst
// fortsetzen oder stoppen“ abgelehnt, 0 Requests, die Datei bleibt byte-gleich – auch der erste Schritt von „Budget
// erhöhen und fortsetzen“ (`ai.settingsSet { raiseBudget }`) verändert sie nicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn interrupted_crawl_refuses_every_action() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[q1(QA, &["url", "title"])]);
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    close(&h.app).await;
    let now = SystemClock.now();
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        f.set_meta("state", "Running").unwrap();
        k11::delete_meta(&f, "end_reason");
        k11::delete_meta(&f, "ended_at");
    }
    k11::set_owner(&path, "app", k11::FOREIGN_PID, Some(k11::ago(now, 11_000)));
    open(&h.app, &path).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(state(&h.app), Some(CrawlState::Incomplete));
    let before = k11::file_bytes(&path);
    let mut failures = Vec::new();
    for (name, a) in all_actions() {
        match try_call(&h.app, "ai.decisionsRun", a).await {
            Ok(v) => failures.push(format!("{name}: angenommen {v}")),
            Err(e) => {
                let text = error_text(&e);
                if !(text.contains("Crawl ist unterbrochen – zuerst fortsetzen oder stoppen")
                    || text.contains("Crawl was interrupted – resume or stop it first")
                    || text.contains("err-ai-run-interrupted"))
                {
                    failures.push(format!("{name}: Meldung {text}"));
                }
            }
        }
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    if k11::file_bytes(&path) != before {
        failures.push("Datei nach den Läufen verändert".into());
    }
    let raise = try_call(
        &h.app,
        "ai.settingsSet",
        json!({ "raiseBudget": serde_json::to_value(BudgetLimits { crawl: MicroUsd(9_000_000), ..BudgetLimits::default() }).unwrap() }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    if k11::file_bytes(&path) != before {
        failures.push(format!(
            "„Budget erhöhen“ verändert die Datei des unterbrochenen Crawls (Antwort {raise:?})"
        ));
    }
    if mock.provider_requests() != 0 {
        failures.push(format!("{} Requests", mock.provider_requests()));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// spec: AI-020 [M4]
// spec: AI-039 [M4]
// spec: AGENT-020
// acceptance: independent
// „Crawl in einem fremden Writer-Prozess“: „KI-Analyse starten“, „Fehlgeschlagene erneut anfragen“, „Refusals erneut
// versuchen“, „Budget erhöhen und fortsetzen“ sind deaktiviert; die Commands lehnen ab mit „gestartet von <kind> (PID <n>)
// – Steuerung nur dort“; `raiseBudget` schreibt nicht; die App sendet 0 Requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn foreign_writer_refuses_every_action() {
    let _s = serial().await;
    let site = ai_site().await;
    for kind in ["cli", "mcp-stdio"] {
        let mock = Mock::start().await;
        let h = home(&mock, Opts::default());
        let mut cfg = profile(&site, &[q1(QA, &["url", "title"])]);
        auto_off(&mut cfg);
        h.profile(&cfg);
        crawl_to_end(&h.app, START).await;
        let path = crawl_path(&h.app);
        close(&h.app).await;
        k11::set_owner(&path, kind, k11::FOREIGN_PID, Some(SystemClock.now()));
        open(&h.app, &path).await;
        let mut failures = Vec::new();
        for (name, a) in all_actions() {
            match try_call(&h.app, "ai.decisionsRun", a).await {
                Ok(v) => failures.push(format!("{kind} {name}: angenommen {v}")),
                Err(e) => {
                    let text = error_text(&e);
                    if !(text.contains(kind) && text.contains(k11::FOREIGN_PID)) {
                        failures.push(format!("{kind} {name}: Hinweis ohne Art/PID: {text}"));
                    }
                }
            }
        }
        let limits_before = os_store::ai::budget::load_limits(ro(&path).conn()).unwrap();
        let raise = try_call(
            &h.app,
            "ai.settingsSet",
            json!({ "raiseBudget": serde_json::to_value(BudgetLimits { crawl: MicroUsd(9_000_000), ..BudgetLimits::default() }).unwrap() }),
        )
        .await;
        let limits_after = os_store::ai::budget::load_limits(ro(&path).conn()).unwrap();
        if raise.is_ok() || limits_after != limits_before {
            failures.push(format!("{kind}: raiseBudget angenommen ({raise:?})"));
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        if mock.provider_requests() != 0 {
            failures.push(format!("{kind}: {} Requests", mock.provider_requests()));
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}

// =================================================================================================================
// Schalter „KI (Vorschau)“ aus (UI-004, E-2 b)
// =================================================================================================================

// spec: UI-004 [M4]
// spec: AI-017 [M4]
// spec: AI-039 [M4]
// acceptance: independent
// Schalter aus: `ai.decisionsRun` (jede Auswahl) und `ai.runStatus` antworten mit Fehler; kein Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switch_off_every_command_of_the_package_fails() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(
        &mock,
        Opts {
            preview: false,
            ..Opts::default()
        },
    );
    let mut cfg = profile(&site, &[q1(QA, &["url", "title"])]);
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let mut accepted = Vec::new();
    for (name, a) in all_actions() {
        if let Ok(v) = try_call(&h.app, "ai.decisionsRun", a).await {
            accepted.push(format!("ai.decisionsRun {name}: {v}"));
        }
    }
    if let Ok(v) = try_call(&h.app, "ai.runStatus", Value::Null).await {
        accepted.push(format!("ai.runStatus: {v}"));
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        accepted.is_empty(),
        "mit Schalter aus angenommen: {accepted:?}"
    );
    assert_eq!(mock.provider_requests(), 0);
}

// spec: UI-004 [M4]
// spec: AI-013 [M4]
// acceptance: independent
// Schalter aus: auch der erste Schritt von „Budget erhöhen und fortsetzen“ (`ai.settingsSet { raiseBudget }`) wird
// abgewiesen und schreibt nichts in die Crawl-Datei (E-2 b: keine KI-Oberfläche, kein KI-Schritt).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switch_off_raise_budget_is_refused() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(
        &mock,
        Opts {
            preview: false,
            ..Opts::default()
        },
    );
    let mut cfg = profile(&site, &[q1(QA, &["url", "title"])]);
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    let before = os_store::ai::budget::load_limits(ro(&path).conn()).unwrap();
    let raise = try_call(
        &h.app,
        "ai.settingsSet",
        json!({ "raiseBudget": serde_json::to_value(BudgetLimits { crawl: MicroUsd(9_000_000), ..BudgetLimits::default() }).unwrap() }),
    )
    .await;
    let after = os_store::ai::budget::load_limits(ro(&path).conn()).unwrap();
    assert!(
        raise.is_err() && before == after,
        "Schalter aus: raiseBudget {raise:?}, Grenzen vorher {before:?}, nachher {after:?}"
    );
}

// =================================================================================================================
// Hinweis „<Anbieter> pausiert bis <Uhrzeit> (Rate-Limit)“ (AI-017, INTEG-007) über ai.runStatus
// =================================================================================================================

fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// spec: AI-017 [M4]
// acceptance: independent
// Zwei Anbieter pausieren in einem laufenden KI-Lauf → `ai.runStatus` nennt je Anbieter eine Pause mit Grund Rate-Limit und
// Ende als Uhrzeit; nach dem Ende des Laufs keine.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn run_status_reports_one_pause_per_provider() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[q1(QA, &["url", "title"])]);
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    let limiter = Arc::new(os_ai::limits::Limiter::new(
        os_ai::limits::LimitsConfig::default(),
        Arc::new(os_ai::limits::TokioClock::new()),
    ));
    let snap = |secs: u64| os_ai::limits::RateLimitSnapshot {
        requests_remaining: Some(0),
        requests_reset_in: Some(Duration::from_secs(secs)),
        input_tokens_remaining: None,
        input_tokens_reset_in: None,
        rounding: os_ai::limits::TokenRounding::Exact,
    };
    limiter.observe_rate_limits("openai", &snap(60));
    limiter.observe_rate_limits("anthropic", &snap(120));
    let now = wall_ms();
    let guard = os_ai::run::controls().register_limiter(&path, limiter);
    let status = run_status(&h.app).await;
    let pauses = status["pauses"].as_array().cloned().unwrap_or_default();
    assert_eq!(pauses.len(), 2, "je Anbieter eine Pause: {status}");
    for (provider, secs) in [("anthropic", 120_i64), ("openai", 60)] {
        let p = pauses
            .iter()
            .find(|p| p["provider"] == provider)
            .unwrap_or_else(|| panic!("{provider}: {status}"));
        assert_eq!(p["reason"], "rateLimit", "{p}");
        let until = p["untilUnixMillis"].as_i64().unwrap_or(0);
        assert!(
            (until - (now + secs * 1000)).abs() <= 5_000,
            "{provider}: Ende {until}, erwartet etwa {}",
            now + secs * 1000
        );
    }
    drop(guard);
    let status = run_status(&h.app).await;
    assert_eq!(status["pauses"], json!([]), "{status}");
}

// spec: AI-017 [M4]
// acceptance: independent
// Echter Lauf: der erste Request erhält 429 mit `Retry-After: 7` → während der Pause nennt `ai.runStatus` OpenAI mit Grund
// Rate-Limit und Ende etwa 7 s später; danach läuft der Lauf weiter, und nach seinem Ende ist keine Pause mehr gemeldet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn run_status_shows_a_real_retry_after_pause_and_clears_it() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let site = ai_site().await;
    let h = home(&mock, Opts::default());
    let mut cfg = profile(&site, &[q1(QA, &["url", "title"])]);
    auto_off(&mut cfg);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    let path = crawl_path(&h.app);
    mock.scenario("openai", "retry-after-7", 1).await;
    let started = wall_ms();
    let op = start_ai(&h.app, true).await;
    let start = Instant::now();
    let pause = loop {
        let status = run_status(&h.app).await;
        if let Some(p) = status["pauses"].as_array().and_then(|a| a.first()).cloned() {
            break p;
        }
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "keine Pause gemeldet: {status}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(pause["provider"], "openai", "{pause}");
    assert_eq!(pause["reason"], "rateLimit", "{pause}");
    let until = pause["untilUnixMillis"].as_i64().unwrap_or(0);
    assert!(
        until >= started + 5_000 && until <= wall_ms() + 9_000,
        "Ende der Pause etwa 7 s nach dem Request: {until} (Start {started})"
    );
    wait_op(&h.app, &op).await.expect("Lauf endet");
    let status = run_status(&h.app).await;
    assert_eq!(status["pauses"], json!([]), "{status}");
    assert_eq!(status["running"], false, "{status}");
    assert_eq!(
        count_status(&path, QA, "Success"),
        22,
        "{:?}",
        statuses(&path, QA)
    );
}

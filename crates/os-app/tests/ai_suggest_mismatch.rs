//! M4-V01b (08 AI-070, Nachtrag 29.11.2026, K4-61; AI-072): `Title Not Matching Content (AI)` bzw. `Meta Description Not
//! Matching Content (AI)` im Standard-Geltungsbereich der Vorschläge aus den Prädikat-Antworten der Bibliotheksfragen
//! AI-054/AI-055, wie die Engine sie speichert (`{"type": "predicate", "probability": p}`), `false` nach AI-037
//! (`p < true_at`, Standard 0,5).
//!
//! Die Antworten schreibt ein echter Entscheidungslauf (`ai.decisionsRun`) gegen den ai-mock mit den Bibliotheksfragen
//! (aktiviert nur über `ai.active_questions`, 08 AI-031 Nachtrag K4-63) und den Mock-Antworten aus
//! `tests/fixtures/ai/mock-answers.d/d03.json` (`/wrong-title`: 0,08; `/wrong-description`: 0,1); keine Antwort wird von
//! Hand eingesetzt. Fixture-Site `tests/fixtures/ai/site/` (Host `ai.test`, |S| = 22).
//!
//! Diese Datei nutzt nur Schnittstellen, die es vor M4-V01b schon gab (`ai.suggestPlan`, `scope_ids`), damit sie gegen
//! den alten Stand übersetzt und dort rot ist (Bericht `docs/plan/M4-reports/v01b.md`). Schwellwerte: siehe
//! `ai_suggest_mismatch_threshold.rs`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use acceptance_d05_support::*;
use os_ai::tasks::suggest::Element;
use os_app::commands::ai_suggest::{context_from, scope_ids, Scope};
use os_app::CmdError;
use os_model::CrawlConfig;
use os_store::ai::suggestions as store;
use serde_json::{json, Value};

const TITLE_Q: &str = "title-matches-content";
const META_Q: &str = "meta-description-matches-content";
const WRONG_TITLE: &str = "http://ai.test/wrong-title";
const WRONG_DESCRIPTION: &str = "http://ai.test/wrong-description";

/// Profil: Bibliotheksfragen AI-054/AI-055 aktiv (nur die `id`), Lauf über „KI-Analyse starten“. Die Mindestwerte der
/// Meta Description sind auf 1 gesetzt, damit `/wrong-description` (43 Zeichen) in keinem anderen Filter der Vereinigung
/// steht (AI-072: `Below 70 Characters`, `Below 400 Pixels` mit aktuellen Grenzwerten).
fn mismatch_profile(site: &os_testsite::TestSite) -> CrawlConfig {
    let mut cfg = profile(site, &[]);
    cfg.ai.enabled = true;
    cfg.ai.auto_run.0 = false;
    cfg.ai.active_questions = vec![TITLE_Q.to_string(), META_Q.to_string()];
    cfg.meta_description.min_chars = 1;
    cfg.meta_description.min_px = 1;
    cfg
}

/// Crawl bis „Fertig“, danach Entscheidungslauf (bestätigt) bis zum Ende; Rückgabe: Pfad der Crawl-Datei.
async fn crawl_and_decide(h: &Home, cfg: &CrawlConfig) -> PathBuf {
    h.profile(cfg);
    crawl_to_end(&h.app, START).await;
    run_ai(&h.app, true).await.expect("Entscheidungslauf");
    crawl_path(&h.app)
}

fn url_id(path: &Path, address: &str) -> i64 {
    store::url_id_of(ro(path).conn(), address)
        .unwrap()
        .unwrap_or_else(|| panic!("URL {address}"))
}

/// Status und `answer_json` des Eintrags (Frage, Adresse), so wie der Lauf ihn gespeichert hat.
fn entry(path: &Path, question: &str, address: &str) -> (String, Value) {
    let f = ro(path);
    let (status, json): (String, Option<String>) = f
        .conn()
        .query_row(
            "SELECT a.status, a.answer_json FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = ?1 AND u.address = ?2",
            [question, address],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or_else(|e| panic!("{question} {address}: {e}"));
    let v = json
        .map(|t| serde_json::from_str(&t).unwrap())
        .unwrap_or(Value::Null);
    (status, v)
}

/// URL-IDs des Standard-Geltungsbereichs eines Elements laut `ai.suggestPlan` (Command der App).
async fn plan_ids(app: &os_app::App, element: Element) -> BTreeSet<i64> {
    let v = call(
        app,
        "ai.suggestPlan",
        json!({ "elements": [element.id()], "scope": { "kind": "default" } }),
    )
    .await;
    let el = v["elements"]
        .as_array()
        .and_then(|a| a.iter().find(|e| e["element"] == element.id()))
        .unwrap_or_else(|| panic!("Element {} im Plan: {v}", element.id()));
    el["urlIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_i64().unwrap())
        .collect()
}

/// Nur der KI-Anteil des Standard-Geltungsbereichs: dieselbe Berechnung wie im Command, ohne Mitglieder der
/// Problemfilter (keine Filtermitgliedschaft), also genau die URLs aus `… Not Matching Content (AI)`.
fn ai_part(path: &Path, element: Element) -> BTreeSet<i64> {
    let file = ro(path);
    let ctx = context_from(store::site_data(&file, false).unwrap());
    scope_ids(
        &ctx,
        element,
        &Scope::Default,
        &|_tab, _ids| Ok(Vec::new()),
        &|_segment| Err(CmdError::invalid_input("unused", "segment")),
    )
    .unwrap()
    .into_iter()
    .collect()
}

// spec: AI-070 [M4]
// spec: AI-072 [M4]
// 08 AI-070, Nachtrag 29.11.2026 (K4-61): „Fixture-Site, Lauf der Bibliotheksfragen AI-054 und AI-055 gegen den ai-mock,
// danach Title-Vorschläge mit Standard-Geltungsbereich: Die Seite mit unpassendem Title (Wahrscheinlichkeit 0,08) liegt
// im Geltungsbereich […]. Dasselbe für die Seite mit unpassender Meta Description und die Meta-Description-Vorschläge.“
// Teil `true_at` = 0,05 und die Grenzwerte: `ai_suggest_mismatch_threshold.rs`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn library_answers_bring_mismatching_pages_into_the_default_scope() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let path = crawl_and_decide(&h, &mismatch_profile(&site)).await;

    // Vorbedingung: Die Engine hat die Prädikat-Antworten in ihrem Format gespeichert (kein Wahrheitswert).
    let (status, answer) = entry(&path, TITLE_Q, WRONG_TITLE);
    assert_eq!(status, "Success", "{answer}");
    assert_eq!(answer["type"], "predicate", "{answer}");
    assert!(
        (answer["probability"].as_f64().unwrap() - 0.08).abs() < 1e-9,
        "{answer}"
    );
    let (status, answer) = entry(&path, META_Q, WRONG_DESCRIPTION);
    assert_eq!(status, "Success", "{answer}");
    assert_eq!(answer["type"], "predicate", "{answer}");
    assert!(answer["probability"].as_f64().unwrap() < 0.5, "{answer}");

    let wrong_title = url_id(&path, WRONG_TITLE);
    let wrong_description = url_id(&path, WRONG_DESCRIPTION);

    // KI-Anteil: genau die Seite mit unpassendem Title bzw. unpassender Meta Description (alle anderen Antworten der
    // Fixture haben eine Wahrscheinlichkeit ≥ 0,5).
    assert_eq!(
        ai_part(&path, Element::Title),
        BTreeSet::from([wrong_title]),
        "Title Not Matching Content (AI)"
    );
    assert_eq!(
        ai_part(&path, Element::MetaDescription),
        BTreeSet::from([wrong_description]),
        "Meta Description Not Matching Content (AI)"
    );

    // Standard-Geltungsbereich über den Command der App.
    let titles = plan_ids(&h.app, Element::Title).await;
    assert!(titles.contains(&wrong_title), "Titles: {titles:?}");
    let metas = plan_ids(&h.app, Element::MetaDescription).await;
    assert!(
        metas.contains(&wrong_description),
        "/wrong-description steht in keinem anderen Filter und kommt nur über den KI-Filter in den Geltungsbereich: \
         {metas:?}"
    );
}

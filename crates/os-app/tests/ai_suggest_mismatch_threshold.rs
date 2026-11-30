//! M4-V01b (08 AI-070, Nachtrag 29.11.2026, K4-61; AI-072; AI-037): Schwellwert `true_at` für `Title Not Matching
//! Content (AI)` bzw. `Meta Description Not Matching Content (AI)` im Standard-Geltungsbereich der Vorschläge.
//!
//! `true_at` kommt aus der aktiven Definition der Frage (`mismatch_true_at`, über `os_ai::run::items::active_questions`),
//! sonst 0,5. Die Bibliotheksfragen AI-054/AI-055 setzen keine `thresholds` (AI-030, Nachtrag K4-45), und in 1.1 hat eine
//! Systemfrage keinen einstellbaren Schwellwert (ein Profileintrag mit ihrer `id` wird nicht verwendet, AI-031 Nachtrag
//! K4-63; Ablage je Frage: M4-D02a, K4-72). Die Kriterien mit anderem `true_at` (0,05; Grenzwerte) prüfen deshalb die
//! Berechnung des Commands (`scope_ids_at`, dieselbe Funktion wie in `ai.suggestPlan`) mit ausdrücklichem `true_at`.
//!
//! Die Antworten schreibt ein echter Entscheidungslauf (`ai.decisionsRun`) gegen den ai-mock mit den Bibliotheksfragen
//! und `tests/fixtures/ai/mock-answers.d/d03.json` (`/wrong-title`: 0,08; `/wrong-description`: 0,1). Die Fixture hat für
//! diese Fragen keine Antwort mit 0,50 bzw. 0,4999; das Grenzwertkriterium wird mit denselben Abständen um die echten
//! Wahrscheinlichkeiten geprüft (`true_at` = p → nicht im Geltungsbereich, `true_at` = p + 0,0001 → im Geltungsbereich).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::BTreeSet;
use std::path::PathBuf;

use acceptance_d05_support::*;
use os_ai::tasks::suggest::Element;
use os_app::commands::ai_suggest::{
    context_from, mismatch_true_at, scope_ids_at, Scope, SiteContext, DEFAULT_TRUE_AT,
};
use os_app::CmdError;
use os_model::CrawlConfig;
use os_store::ai::suggestions as store;
use os_store::CrawlFile;
use serde_json::{json, Value};

const TITLE_Q: &str = "title-matches-content";
const META_Q: &str = "meta-description-matches-content";
const WRONG_TITLE: &str = "http://ai.test/wrong-title";
const WRONG_DESCRIPTION: &str = "http://ai.test/wrong-description";
/// Abstand des Grenzwertkriteriums (0,50 / 0,4999).
const STEP: f64 = 0.0001;

/// Profil wie in `ai_suggest_mismatch.rs`: AI-054/AI-055 aktiv (nur die `id`); Mindestwerte der Meta Description 1, damit
/// `/wrong-description` in keinem anderen Filter der Vereinigung steht.
fn mismatch_profile(site: &os_testsite::TestSite) -> CrawlConfig {
    let mut cfg = profile(site, &[]);
    cfg.ai.enabled = true;
    cfg.ai.auto_run.0 = false;
    cfg.ai.active_questions = vec![TITLE_Q.to_string(), META_Q.to_string()];
    cfg.meta_description.min_chars = 1;
    cfg.meta_description.min_px = 1;
    cfg
}

async fn crawl_and_decide(h: &Home, cfg: &CrawlConfig) -> PathBuf {
    h.profile(cfg);
    crawl_to_end(&h.app, START).await;
    run_ai(&h.app, true).await.expect("Entscheidungslauf");
    crawl_path(&h.app)
}

fn url_id(file: &CrawlFile, address: &str) -> i64 {
    store::url_id_of(file.conn(), address)
        .unwrap()
        .unwrap_or_else(|| panic!("URL {address}"))
}

fn probability(file: &CrawlFile, question: &str, address: &str) -> f64 {
    let json: String = file
        .conn()
        .query_row(
            "SELECT a.answer_json FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = ?1 AND u.address = ?2 AND a.status = 'Success'",
            [question, address],
            |r| r.get(0),
        )
        .unwrap_or_else(|e| panic!("{question} {address}: {e}"));
    let v: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["type"], "predicate", "{v}");
    v["probability"].as_f64().unwrap()
}

/// Standard-Geltungsbereich wie im Command (`plan` in `ai_suggest.rs`), mit `true_at`.
fn default_scope(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    ctx: &SiteContext,
    element: Element,
    true_at: f64,
) -> BTreeSet<i64> {
    scope_ids_at(
        ctx,
        element,
        &Scope::Default,
        &|tab, ids| {
            os_analyze::views::filter_members_in(&[tab], file, cfg, ids).map_err(|e| {
                CmdError::invalid_input("err-view-query", "spec").with_detail(e.to_string())
            })
        },
        &|_segment| Err(CmdError::invalid_input("unused", "segment")),
        true_at,
    )
    .unwrap()
    .into_iter()
    .collect()
}

/// Nur der KI-Anteil (`… Not Matching Content (AI)`): ohne Mitglieder der Problemfilter.
fn ai_part(ctx: &SiteContext, element: Element, true_at: f64) -> BTreeSet<i64> {
    scope_ids_at(
        ctx,
        element,
        &Scope::Default,
        &|_tab, _ids| Ok(Vec::new()),
        &|_segment| Err(CmdError::invalid_input("unused", "segment")),
        true_at,
    )
    .unwrap()
    .into_iter()
    .collect()
}

/// Filter des Tabs „Page Titles“, in denen `id` steht.
fn title_filters_of(file: &CrawlFile, cfg: &CrawlConfig, id: i64) -> BTreeSet<String> {
    os_analyze::views::filter_members_in(&[os_analyze::tabs::page_titles::tab()], file, cfg, &[id])
        .unwrap()
        .into_iter()
        .filter(|m| m.ids.contains(&id))
        .map(|m| m.filter)
        .collect()
}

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

// spec: AI-070 [M4]
// spec: AI-072 [M4]
// 08 AI-070, Nachtrag 29.11.2026 (K4-61): „[…] Die Seite mit unpassendem Title (Wahrscheinlichkeit 0,08) liegt im
// Geltungsbereich; mit `true_at` = 0,05 nicht mehr, sofern sie in keinem anderen Filter der Vereinigung steht. Dasselbe
// für die Seite mit unpassender Meta Description und die Meta-Description-Vorschläge.“ und „Eine Antwort mit
// Wahrscheinlichkeit 0,50 bei `true_at` 0,5 bringt die URL nicht in den Geltungsbereich, 0,4999 schon.“
//
// `/wrong-title` steht auf der Fixture zusätzlich in `Same as H1` (Title = H1); dort ist die Bedingung „sofern …“ nicht
// erfüllt, die Seite bleibt mit 0,05 im Geltungsbereich, der KI-Anteil ist leer. `/wrong-description` steht mit den
// Mindestwerten des Profils in keinem anderen Filter und fällt mit 0,05 heraus.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn true_at_decides_the_ai_part_of_the_default_scope() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let cfg = mismatch_profile(&site);
    let path = crawl_and_decide(&h, &cfg).await;
    let file = ro(&path);
    let ctx = context_from(store::site_data(&file, false).unwrap());
    let wrong_title = url_id(&file, WRONG_TITLE);
    let wrong_description = url_id(&file, WRONG_DESCRIPTION);
    let p_title = probability(&file, TITLE_Q, WRONG_TITLE);
    let p_meta = probability(&file, META_Q, WRONG_DESCRIPTION);
    assert!(
        (p_title - 0.08).abs() < 1e-9,
        "Mock-Wahrscheinlichkeit 0,08"
    );

    // Schwellwert der aktiven Definition (Systemfrage ohne `thresholds`) = Standard 0,5; der Command rechnet damit.
    assert_eq!(mismatch_true_at(&cfg, TITLE_Q), DEFAULT_TRUE_AT);
    assert_eq!(mismatch_true_at(&cfg, META_Q), DEFAULT_TRUE_AT);
    for element in Element::ALL {
        assert_eq!(
            plan_ids(&h.app, element).await,
            default_scope(&file, &cfg, &ctx, element, DEFAULT_TRUE_AT),
            "{}: Command und Berechnung mit true_at 0,5",
            element.id()
        );
    }

    // Titles: mit 0,5 im Geltungsbereich und im KI-Anteil; mit 0,05 nicht mehr im KI-Anteil, aber über `Same as H1`
    // weiter im Geltungsbereich.
    assert!(default_scope(&file, &cfg, &ctx, Element::Title, 0.5).contains(&wrong_title));
    assert_eq!(
        ai_part(&ctx, Element::Title, 0.5),
        BTreeSet::from([wrong_title])
    );
    assert!(ai_part(&ctx, Element::Title, 0.05).is_empty());
    let others = title_filters_of(&file, &cfg, wrong_title);
    assert!(
        others.contains("Same as H1"),
        "Vorbedingung der Fixture: /wrong-title steht in `Same as H1`: {others:?}"
    );
    assert!(default_scope(&file, &cfg, &ctx, Element::Title, 0.05).contains(&wrong_title));

    // Meta Descriptions: nur über den KI-Filter im Geltungsbereich.
    assert!(
        default_scope(&file, &cfg, &ctx, Element::MetaDescription, 0.5)
            .contains(&wrong_description)
    );
    assert!(
        !default_scope(&file, &cfg, &ctx, Element::MetaDescription, 0.05)
            .contains(&wrong_description),
        "mit true_at 0,05 nicht mehr im Geltungsbereich"
    );

    // Grenzwert (AI-037: `true` bei p ≥ true_at): p = true_at → nicht im Geltungsbereich, p = true_at − 0,0001 → im
    // Geltungsbereich. Bei 0,5 ist `/wrong-description` über keinen anderen Filter im Geltungsbereich.
    assert!(!ai_part(&ctx, Element::Title, p_title).contains(&wrong_title));
    assert!(ai_part(&ctx, Element::Title, p_title + STEP).contains(&wrong_title));
    assert!(
        !default_scope(&file, &cfg, &ctx, Element::MetaDescription, p_meta)
            .contains(&wrong_description)
    );
    assert!(
        default_scope(&file, &cfg, &ctx, Element::MetaDescription, p_meta + STEP)
            .contains(&wrong_description)
    );
}

// spec: AI-070 [M4]
// spec: AI-037 [M4]
// 08 AI-070, Nachtrag 29.11.2026 (K4-61): „Maßgeblich ist der Schwellwert der aktiven Frage, nicht die unveränderliche
// Kopie in `ai_questions`“; AI-037 Standard `true_at` 0,5; AI-030 Nachtrag K4-45 (fehlt `thresholds`, gelten die
// Standardwerte); AI-031 Nachtrag K4-63 (bei gleicher `id` gilt die Systemfrage, der Profileintrag wird nicht verwendet).
#[test]
fn mismatch_true_at_comes_from_the_active_definition() {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;

    // Nicht aktiv → Standard.
    assert_eq!(mismatch_true_at(&cfg, TITLE_Q), DEFAULT_TRUE_AT);

    // Aktive Systemfrage ohne `thresholds` → Standard; ein Profileintrag mit derselben `id` und eigenem `true_at` ist
    // nicht die aktive Definition.
    cfg.ai.active_questions = vec![TITLE_Q.to_string()];
    assert_eq!(mismatch_true_at(&cfg, TITLE_Q), DEFAULT_TRUE_AT);
    let mut shadowed = question(TITLE_Q, &["title"]);
    shadowed["thresholds"] = json!({ "true_at": 0.05 });
    cfg.ai.questions = vec![shadowed];
    assert_eq!(mismatch_true_at(&cfg, TITLE_Q), DEFAULT_TRUE_AT);

    // Aktive Profilfrage mit `thresholds.true_at` → dieser Wert; ohne `true_at` → Standard.
    let mut custom = question("v01b-custom", &["title"]);
    custom["thresholds"] = json!({ "true_at": 0.7 });
    let mut plain = question("v01b-plain", &["title"]);
    plain["thresholds"] = json!({});
    cfg.ai.questions = vec![custom, plain];
    cfg.ai.active_questions = vec!["v01b-custom".into(), "v01b-plain".into()];
    assert_eq!(mismatch_true_at(&cfg, "v01b-custom"), 0.7);
    assert_eq!(mismatch_true_at(&cfg, "v01b-plain"), DEFAULT_TRUE_AT);

    // KI aus → keine aktive Frage → Standard.
    cfg.ai.enabled = false;
    assert_eq!(mismatch_true_at(&cfg, "v01b-custom"), DEFAULT_TRUE_AT);
}

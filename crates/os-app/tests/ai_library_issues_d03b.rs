//! M4-D03, zweite Etappe, über die App gegen ai-mock und die KI-Fixture-Site (Schlüssel nur erfunden): die mitgelieferten
//! Fragen AI-052, AI-057 und AI-058 ergeben ihre Issues (AI-041); der Fragentester stellt die Sprachfrage auch dort, wo die
//! lokale Vorprüfung im Lauf antwortet.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::{Path, PathBuf};

use os_app::dto::OpState;
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::*;

async fn done(app: &os_app::App, name: &str, args: Value) -> Value {
    let op = call(app, name, args).await.unwrap();
    let status = wait_op(app, &op).await;
    assert_eq!(status.state, OpState::Done, "{status:?}");
    serde_json::to_value(status.result).unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// Crawl der Fixture-Site, deren hreflang-Angabe auf `/french` wirklich auf die Seite selbst zeigt. Die Fixture verweist auf
/// `http://ai.test:<Port>/french`; bei einem Crawl ab `http://ai.test/` ist das eine andere URL und damit nach AI-057 kein
/// Selbstverweis (`Skipped (no declared language)`). Die Kopie nennt die Adresse ohne Port.
async fn crawled_with_self_reference(dir: &Path, cfg: &CrawlConfig) -> PathBuf {
    let (from, to) = ("http://ai.test:{{PORT}}/french", "http://ai.test/french");
    crawled_with(dir, cfg, from, to).await
}

/// Crawl einer Kopie der Fixture-Site, in der `from` durch `to` ersetzt ist.
async fn crawled_with(dir: &Path, cfg: &CrawlConfig, from: &str, to: &str) -> PathBuf {
    let site = dir.join("site");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/ai/site"),
        &site,
    );
    let scenario = site.join("scenario.toml");
    let text = std::fs::read_to_string(&scenario).unwrap();
    let own = text.replace(from, to);
    assert_ne!(own, text);
    std::fs::write(&scenario, own).unwrap();
    let fx = os_engine::testing::crawl_dir_with(
        &site,
        "http://ai.test/",
        cfg.clone(),
        os_engine::testing::test_deps(),
    )
    .await;
    let target = dir.join("crawl.ospider");
    fx.file.checkpoint_and_truncate().unwrap();
    drop(fx.file);
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &target).unwrap();
    target
}

// spec: AI-041
// spec: AI-052
// spec: AI-057
// spec: AI-058
// Sprache: englischer Text mit `lang="de"` und deutscher Text mit hreflang `fr`; Qualität: Soft-404, Platzhalter, Kontakt,
// Impressum, Gesundheitsratgeber; kombiniert: Gesundheitsratgeber.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_bundled_questions_raise_their_issues_on_the_fixture_site() {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let questions = [
        "language-matches-html-lang",
        "language-matches-hreflang",
        "content-quality",
        "ymyl",
    ]
    .map(|id| {
        question(&format!(
            "resources/ai/questions/library/{id}.question.json"
        ))
    });
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    with_questions(&mut cfg, &questions);
    cfg.ai.questions = Vec::new();
    cfg.ai.auto_run.0 = false;
    let path = crawled_with_self_reference(dir.path(), &cfg).await;
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    open_in(&app, &path);
    // Wie der Dialog der App: eine Einwilligung je Aufgabe über alle Felder der aktiven Fragen. `/french` stellt beide
    // Sprachfragen in einem Request; einzelne Einwilligungen je Frage decken dessen Felder nicht.
    let gate = os_app::commands::ai_consent::consent_gate(&app).unwrap();
    for task in os_app::commands::ai_consent::profile_question_fields(&cfg) {
        let key = os_ai::policy::ConsentKey::new("openai", task.task.as_str(), task.fields);
        gate.grant(key, 1_764_000_000_000, None).unwrap();
    }
    done(
        &app,
        "ai.decisionsRun",
        json!({"tasks": [], "confirmed": true}),
    )
    .await;
    let rows = call(&app, "sidebar.issues", json!({})).await.unwrap();
    for (filter, n) in [
        ("Language Mismatch (AI)", 2),
        ("Low Content Quality (AI)", 5),
        ("YMYL With Low Content Quality (AI)", 1),
    ] {
        let row = rows
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["filter"] == filter)
            .unwrap_or_else(|| panic!("{filter} fehlt: {rows}"));
        assert_eq!(row["count"], n, "{filter}");
        assert_eq!(row["detection"], "AI", "{filter}");
    }

    let out = done(
        &app,
        "ai.testerRun",
        json!({"question": "language-matches-html-lang", "paths": ["decisions"],
               "urls": ["http://ai.test/guides/1"]}),
    )
    .await;
    assert_eq!(out["results"][0]["source"], "decisions-api", "{out}");
}

/// Text der drei Kategorieseiten der Fixture, zu kurz für die Vorprüfung (ab 200 Zeichen), und sein Ersatz.
const SHORT: &str = "Entdecke unsere Outdoor-Ausrüstung.</p>";
const GERMAN: &str = "Der Rundweg beginnt am Parkplatz hinter der alten Mühle und führt durch den Wald, bis man nach einer \
    Stunde die Hütte erreicht. Dort gibt es im Sommer frisches Brot und eine Aussicht über das ganze Tal, die sich auch \
    für eine längere Pause lohnt.";

// spec: AI-057
// „Lokale Vorprüfung“ aus dem Profil: an (Standard) antwortet der Detektor für eindeutige Seiten, aus geht jede Seite mit
// deklarierter Sprache an das Modell.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_profile_switches_the_local_language_check() {
    let q = question("resources/ai/questions/library/language-matches-html-lang.question.json");
    let mut sent = Vec::new();
    for enabled in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mock = Mock::start().await;
        let mut cfg = CrawlConfig::default();
        cfg.extraction.store_html = true;
        with_questions(&mut cfg, std::slice::from_ref(&q));
        cfg.ai.questions = Vec::new();
        cfg.ai.auto_run.0 = false;
        cfg.ai.language_check.enabled = enabled;
        let long = format!("{GERMAN}</p>");
        let path = crawled_with(dir.path(), &cfg, SHORT, &long).await;
        let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
        open_in(&app, &path);
        grant(&app, std::slice::from_ref(&q));
        done(
            &app,
            "ai.decisionsRun",
            json!({"tasks": [], "confirmed": true}),
        )
        .await;
        let local: i64 = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadOnly)
            .unwrap()
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM ai_answers WHERE source = 'local-detector'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(local, if enabled { 3 } else { 0 });
        sent.push((mock.decisions() as i64, local));
    }
    let [(on, local), (off, _)] = sent[..] else {
        unreachable!()
    };
    assert_eq!(off, on + local, "{sent:?}");
}

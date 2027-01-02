//! „Neu crawlen“ und KI-Läufe in der App (08 AI-032, „Neu crawlen“, 23.12.2026) gegen den ai-mock: Fragen und Vorschläge
//! senden den neuen Text, übersprungene Fragen laufen, ein laufender KI-Lauf und das Neu-Crawlen stören sich nicht.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_ai::tasks::suggest::Element;
use os_app::dto::OpState;
use os_app::App;
use os_engine::testing::{crawl_dir_with, test_deps, FixtureCrawl};
use os_model::{CrawlConfig, SystemClock};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

const OLD: &str = "Robuster Rucksack mit 30 Liter Volumen.";
const NEW: &str = "Sturdy backpack, now with 45 litres.";

/// Seite mit der Mock-Kennung im Text (der Mock ordnet seine Antwort danach zu).
fn page(dir: &Path, name: &str, mock_id: &str, lang: &str, text: &str) {
    std::fs::write(
        dir.join(name),
        format!(
            "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><title>{name}</title></head><body>\
             <nav><a href=\"/\">Start</a> <a href=\"/p1.html\">1</a> <a href=\"/p2.html\">2</a></nav>\
             <main><h1>{name}</h1><p>{text} MOCK-ID:{mock_id}</p></main></body></html>"
        ),
    )
    .unwrap();
}

struct World {
    dir: tempfile::TempDir,
    mock: Mock,
    app: App,
    _fx: FixtureCrawl,
    path: PathBuf,
}

/// Gecrawlte und in der App geöffnete Site aus drei Seiten, automatische Ausführung aus; `with_inputs = false`: Crawl mit
/// ausgeschaltetem Schalter, also ohne gespeicherte Eingaben (und ohne gespeichertes HTML).
async fn world(questions: &[Value], with_inputs: bool) -> World {
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let site = dir.path().join("site");
    std::fs::create_dir(&site).unwrap();
    page(
        &site,
        "index.html",
        "home",
        "de",
        "Willkommen im Wanderladen.",
    );
    page(&site, "p1.html", "product-1", "de", OLD);
    page(&site, "p2.html", "product-2", "de", "Leichter Rucksack.");
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    grant(&app, questions);
    let mut cfg = CrawlConfig::default();
    with_questions(&mut cfg, questions);
    cfg.ai.auto_run = os_model::config::DefaultOn(false);
    cfg.ai.suggestions.title = true;
    let mut deps = test_deps();
    deps.clock = Arc::new(SystemClock);
    if with_inputs {
        deps.ai_queue = os_app::commands::ai_run::app_queue(&app);
    }
    let fx = crawl_dir_with(&site, "http://ai.test/", cfg, deps).await;
    let path = fx.dir.path().join("crawl.ospider");
    open_in(&app, &path);
    assert_eq!(mock.log().len(), 0);
    World {
        dir,
        mock,
        app,
        _fx: fx,
        path,
    }
}

impl World {
    fn read<T>(&self, f: impl FnOnce(&CrawlFile) -> T) -> T {
        f(&CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap())
    }

    fn id(&self, name: &str) -> i64 {
        self.read(|f| {
            f.conn()
                .query_row(
                    "SELECT id FROM urls WHERE url = ?1",
                    [format!("http://ai.test/{name}")],
                    |r| r.get(0),
                )
                .unwrap()
        })
    }

    fn stored_text(&self, name: &str) -> Option<String> {
        let id = self.id(name);
        self.read(|f| os_store::ai::inputs::read(f.conn(), id).unwrap())
            .and_then(|s| s.page_text)
    }

    fn change_p1(&self) {
        page(
            &self.dir.path().join("site"),
            "p1.html",
            "product-1",
            "en",
            NEW,
        );
    }

    async fn recrawl(&self, names: &[&str]) {
        let ids: Vec<i64> = names.iter().map(|n| self.id(n)).collect();
        self.finish(
            "crawl.recrawl",
            json!({"selection": {"kind": "ids", "ids": ids}}),
        )
        .await;
    }

    async fn finish(&self, command: &str, args: Value) -> Value {
        let op = call(&self.app, command, args).await.unwrap();
        let status = wait_op(&self.app, &op).await;
        assert_eq!(status.state, OpState::Done, "{command}: {:?}", status.error);
        status.result.unwrap()
    }

    /// „KI-Analyse starten“ mit einer Frage; Rückgabe: gesendete Inhalte.
    async fn ask(&self, question: &str) -> Vec<String> {
        let before = self.mock.log().len();
        self.finish(
            "ai.decisionsRun",
            json!({"tasks": [question], "confirmed": true}),
        )
        .await;
        self.bodies(before)
    }

    fn bodies(&self, from: usize) -> Vec<String> {
        self.mock.log()[from..]
            .iter()
            .map(|r| r.body.clone())
            .collect()
    }

    fn statuses(&self, question: &str) -> Vec<(i64, String)> {
        self.read(|f| {
            let mut stmt = f
                .conn()
                .prepare(
                    "SELECT url_id, status FROM ai_answers WHERE question_id = ?1 ORDER BY url_id",
                )
                .unwrap();
            let rows = stmt
                .query_map([question], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap();
            rows.collect::<Result<_, _>>().unwrap()
        })
    }
}

fn all_fields() -> Value {
    question("tests/fixtures/ai/run/questions/all-fields.question.json")
}

fn of<'a>(bodies: &'a [String], mock_id: &str) -> &'a str {
    let found: Vec<&String> = bodies
        .iter()
        .filter(|b| b.contains(&format!("MOCK-ID:{mock_id}")))
        .collect();
    assert_eq!(found.len(), 1, "genau ein Request für {mock_id}");
    found[0]
}

// spec: AI-032 [M4]
// Seite mit geändertem Text und geändertem `<html lang>` neu gecrawlt (kein KI-Request dadurch) → die nächste Frage und der
// nächste Vorschlag senden den neuen Text, die übrigen Seiten sind unverändert.
#[tokio::test]
async fn the_next_question_and_suggestion_send_the_new_text() {
    let w = world(&[all_fields()], true).await;
    let p2 = w.stored_text("p2.html");
    assert!(w.stored_text("p1.html").unwrap().contains(OLD));
    w.change_p1();
    w.recrawl(&["p1.html"]).await;
    assert_eq!(w.mock.log().len(), 0, "Neu crawlen sendet nichts an die KI");
    assert_eq!(w.stored_text("p2.html"), p2);

    let bodies = w.ask("all-fields").await;
    let p1 = of(&bodies, "product-1");
    assert!(p1.contains(NEW) && !p1.contains(OLD), "{p1}");
    assert!(of(&bodies, "product-2").contains("Leichter Rucksack."));
    let lang = w.read(|f| os_store::ai::inputs::read(f.conn(), w.id("p1.html")).unwrap());
    assert_eq!(lang.unwrap().html_lang.as_deref(), Some("en"));

    os_app::commands::ai_consent::consent_gate(&w.app)
        .unwrap()
        .grant(
            os_ai::policy::ConsentKey::new(
                "openai",
                Element::Title.task().as_str(),
                Element::Title.fields(),
            ),
            1_764_000_000_000,
            None,
        )
        .unwrap();
    let before = w.mock.log().len();
    let op = call(
        &w.app,
        "ai.suggestRun",
        json!({
            "tasks": ["suggest-title"],
            "scope": {"kind": "selected", "urlIds": [w.id("p1.html")]},
            "confirmed": true,
        }),
    )
    .await
    .unwrap();
    wait_op(&w.app, &op).await;
    let bodies = w.bodies(before);
    assert!(!bodies.is_empty(), "Vorschlag gesendet");
    assert!(
        bodies[0].contains(NEW) && !bodies[0].contains(OLD),
        "{}",
        bodies[0]
    );
}

// spec: AI-032 [M4]
// Seite ohne gespeicherte Eingaben: Die Frage ist `Skipped (input unavailable)`. Nach dem Neu-Crawlen läuft sie für diese
// Seite; die nicht neu gecrawlten bleiben übersprungen. Voranschlag und Lauf zählen gleich.
#[tokio::test]
async fn a_question_skipped_for_missing_input_runs_after_the_recrawl() {
    let w = world(&[page_type()], false).await;
    assert_eq!(w.ask("t-page-type").await, Vec::<String>::new());
    let skipped = "Skipped (input unavailable)";
    assert!(w.statuses("t-page-type").iter().all(|(_, s)| s == skipped));

    w.recrawl(&["p1.html"]).await;
    let bodies = w.ask("t-page-type").await;
    assert_eq!(bodies.len(), 1);
    of(&bodies, "product-1");
    let p1 = w.id("p1.html");
    for (id, status) in w.statuses("t-page-type") {
        let expected = if id == p1 { "Success" } else { skipped };
        assert_eq!(status, expected, "URL {id}");
    }
    // Ein weiterer Lauf ändert nichts mehr.
    assert_eq!(w.ask("t-page-type").await, Vec::<String>::new());
}

// spec: AI-032 [M4]
// spec: AI-020 [M4]
// Neu crawlen, während ein KI-Lauf auf eine Antwort wartet: Der Lauf endet normal und behält seine Ergebnisse, die neuen
// Eingaben bleiben stehen, und die nächste Frage sendet den neuen Text.
#[tokio::test]
async fn a_running_ai_run_and_a_recrawl_do_not_overwrite_each_other() {
    let w = world(&[page_type(), all_fields()], true).await;
    w.mock.hold(1).await;
    let op = call(
        &w.app,
        "ai.decisionsRun",
        json!({"tasks": ["t-page-type"], "confirmed": true}),
    )
    .await
    .unwrap();
    w.mock.until("gehaltener Request", |m| m.held() >= 1).await;

    w.change_p1();
    w.recrawl(&["p1.html"]).await;
    assert!(w.stored_text("p1.html").unwrap().contains(NEW));

    w.mock.release(1).await;
    let status = wait_op(&w.app, &op).await;
    assert_eq!(status.result.unwrap()["end"], "Completed");
    assert!(
        w.stored_text("p1.html").unwrap().contains(NEW),
        "der Lauf schreibt die alten Eingaben nicht zurück"
    );
    assert!(w
        .statuses("t-page-type")
        .iter()
        .all(|(_, s)| s.starts_with("Success")));

    let bodies = w.ask("all-fields").await;
    let p1 = of(&bodies, "product-1");
    assert!(p1.contains(NEW) && !p1.contains(OLD), "{p1}");
}

// spec: AI-032 [M4]
// spec: INTEG-162
// Eigener Prompt über den Seitentext, gecrawlt ohne „HTML speichern“: `Skipped (input unavailable)`. Neu crawlen allein ändert
// daran nichts; mit gespeichertem HTML läuft er für die neu gecrawlte Seite, die übrigen bleiben übersprungen.
#[tokio::test]
async fn an_own_prompt_skipped_for_missing_input_runs_after_the_recrawl() {
    let w = world(&[page_type()], false).await;
    let configure = |store_html: bool| {
        let f = CrawlFile::open(&w.path, OpenMode::ReadWrite).unwrap();
        let mut cfg = f.config().unwrap();
        cfg.extraction.store_html = store_html;
        cfg.ai.prompts = vec![json!({
            "id": "pruefung", "provider": "openai", "category": "moderation",
            "model": "omni-moderation-latest", "input": {"type": "pageText"},
        })];
        f.set_config(&cfg).unwrap();
        drop(f);
        open_in(&w.app, &w.path);
    };
    configure(false);
    os_app::commands::ai_consent::consent_gate(&w.app)
        .unwrap()
        .grant(
            os_ai::policy::ConsentKey::new(
                "openai",
                "moderation",
                os_ai::policy::FieldSet::from_ids(["page_text"]).unwrap(),
            ),
            1_764_000_000_000,
            None,
        )
        .unwrap();
    let run = || {
        w.finish(
            "ai.promptsRun",
            json!({"tasks": ["prompt:pruefung"], "confirmed": true}),
        )
    };
    let skipped = json!({"Skipped (input unavailable)": 3});
    assert_eq!(run().await["statuses"]["pruefung"], skipped);
    w.recrawl(&["p1.html"]).await;
    assert_eq!(run().await["statuses"]["pruefung"], skipped, "ohne HTML");
    assert_eq!(w.mock.log().len(), 0);

    configure(true);
    w.recrawl(&["p1.html"]).await;
    let estimate = call(&w.app, "ai.costEstimate", json!({"tasks": ["prompt"]}))
        .await
        .unwrap();
    assert_eq!(estimate["sections"][0]["rows"][0]["requests"], 1);
    let result = run().await;
    assert_eq!(result["requests"], 1);
    assert_eq!(
        result["statuses"]["pruefung"],
        json!({"Success": 1, "Skipped (input unavailable)": 2})
    );
    of(&w.bodies(0), "product-1");
    assert_eq!(run().await["requests"], 0, "fertig");
}

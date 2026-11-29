//! M4-N01 (Auflage C14): Quelle von Seitensprache und Seitentext-Auszug der Vorschläge nach 08 AI-032 (Nachtrag „Quelle
//! der Eingabefelder“, berichtigt K4-26) – 08 AI-070, Nachtrag K4-53 „Seitensprache“ mit „Quelle“: (1) gespeicherte
//! KI-Eingaben (`page_ai_inputs`), (2) aus gespeichertem HTML abgeleitet (Text des Inhaltsbereichs, höchstens 2.000
//! Zeichen), sonst weder `html_lang` noch Auszug; die Erkennung (Konfidenz ≥ 0,95) bleibt der Rückfall für die Sprache.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "suggest_support.rs"]
mod support;

use os_ai::tasks::suggest::Element;
use os_app::commands::ai_suggest::{site_context, TEXT_EXCERPT_CHARS};
use os_store::{CrawlFile, OpenMode};
use serde_json::json;
use support::*;

/// Legt gespeichertes HTML (unkomprimiert) für die URL `path` ab.
fn store_html(file: &CrawlFile, path: &str, html: &str) {
    file.conn()
        .execute(
            "INSERT OR REPLACE INTO page_html (url_id, encoding, body, compression) VALUES (?1, 'utf-8', ?2, NULL)",
            rusqlite::params![id_of(path), html.as_bytes()],
        )
        .unwrap();
}

fn context(path: &std::path::Path) -> os_app::commands::ai_suggest::SiteContext {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    site_context(
        os_store::ai::suggestions::site_data(&f, false).unwrap(),
        &os_store::ai::inputs::read_all(f.conn()).unwrap(),
        &|id| os_store::queries::stored_html(&f, os_model::UrlId(id)),
        &os_model::CrawlConfig::default(),
    )
    .unwrap()
}

// spec: AI-070 [M4]
// Nachtrag K4-53, erstes Kriterium (Quelle gespeichertes HTML): Seite mit gespeichertem HTML und `<html lang="de">` →
// Seitensprache `de` ohne Erkennung (auch bei englischem Text); dieselbe Seite ohne `lang` mit deutschem Text → `de` aus der
// Erkennung; ohne `lang` und mit einem Text ohne sichere Erkennung (< 0,95) → keine Seitensprache und kein Verstoß
// `language:…`. Der Auszug ist der Text des Inhaltsbereichs (ohne `nav`/`footer`), nicht der sichtbare Text der ganzen Seite.
#[tokio::test]
async fn language_and_excerpt_from_stored_html() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("html.ospider");
    crawl(&path, Inputs::None);
    let english = "This page compares lightweight hiking boots for women and men, with test reports and care tips.";
    let german = "Diese Seite vergleicht leichte Wanderschuhe für Damen und Herren mit Testberichten, Größentabellen und Pflegetipps für lange Touren in den Bergen.";
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        store_html(
            &f,
            "/a/",
            &format!("<html lang=\"de\"><body><nav>NAVTEXT Menü</nav><main><p>{english}</p></main><footer>FOOTTEXT</footer></body></html>"),
        );
        store_html(
            &f,
            "/b/",
            &format!("<html><body><main><p>{german}</p></main></body></html>"),
        );
        f.checkpoint_and_truncate().unwrap();
    }
    let ctx = context(&path);
    let a = &ctx.inputs[&id_of("/a/")];
    assert_eq!(
        a.language.as_deref(),
        Some("de"),
        "html_lang ohne Erkennung"
    );
    let text = a.text.as_deref().unwrap();
    assert!(text.contains("lightweight hiking boots"), "{text}");
    assert!(
        !text.contains("NAVTEXT") && !text.contains("FOOTTEXT"),
        "Inhaltsbereich: {text}"
    );
    let b = &ctx.inputs[&id_of("/b/")];
    assert_eq!(b.language.as_deref(), Some("de"), "Erkennung ≥ 0,95");
    // Seite ohne `lang` mit einem Text, den die Erkennung nicht sicher zuordnet: keine Seitensprache.
    let dir2 = tempfile::tempdir().unwrap();
    let path2 = dir2.path().join("short.ospider");
    crawl(&path2, Inputs::None);
    {
        let f = CrawlFile::open(&path2, OpenMode::ReadWrite).unwrap();
        f.conn()
            .execute(
                "UPDATE urls SET title_1 = 'OK', h1_1 = NULL, meta_desc_1 = NULL WHERE id = ?1",
                [id_of("/d/")],
            )
            .unwrap();
        store_html(
            &f,
            "/d/",
            "<html><body><main><p>ok 1 2 3</p></main></body></html>",
        );
        f.checkpoint_and_truncate().unwrap();
    }
    let ctx = context(&path2);
    let d = &ctx.inputs[&id_of("/d/")];
    assert_eq!(d.language, None, "keine Seitensprache");
    let checked = os_ai::tasks::suggest::check_text(
        &os_app::commands::ai_suggest::checker(
            Element::Title,
            &os_model::CrawlConfig::default(),
            &ctx.index,
        ),
        id_of("/d/"),
        d.language.as_deref(),
        "Leichte Wanderschuhe für Damen und Herren",
    );
    assert!(
        checked
            .violations
            .iter()
            .all(|v| !v.starts_with("language:")),
        "{:?}",
        checked.violations
    );
}

// spec: AI-070 [M4]
// Nachtrag K4-53, zweites Kriterium: „KI-Eingaben speichern“ an und **ohne** gespeichertes HTML → der Request für `/a/`
// enthält die Seitensprache `de` aus `html_lang` und einen Seitentext-Auszug mit `MOCK-ID:v01-a` (Mock-Log); ohne
// gespeicherte KI-Eingaben und ohne gespeichertes HTML enthält er keinen Auszug, die Seitensprache stammt aus der Erkennung
// über Title, H1 und Meta Description. Der Auszug ist höchstens 2.000 Zeichen lang; gespeicherte Eingaben haben Vorrang vor
// gespeichertem HTML. Auslegung: „Crawl von `tests/fixtures/ai/suggest/`“ ist hier die Crawl-Datei mit den Seiten der
// Fixture und den Eingaben, die der Crawl mit der Option an speichert (`page_ai_inputs`).
#[tokio::test]
async fn stored_inputs_come_first_and_reach_the_request() {
    for inputs in [Inputs::Stored, Inputs::None] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("inputs.ospider");
        crawl(&path, inputs);
        let ctx = context(&path);
        let a = &ctx.inputs[&id_of("/a/")];
        let mock = Mock::start().await;
        let app = app(&dir.path().join("home"), &mock, NO_CONFIRMATION, 1);
        open_in(&app, &path);
        grant(&app, &[Element::Title]);
        let op = call(
            &app,
            "ai.suggestRun",
            json!({"tasks": ["suggest-title"], "scope": {"kind": "selected", "urlIds": [id_of("/a/")]}, "confirmed": true}),
        )
        .await
        .unwrap();
        result_of(&app, &op).await;
        let bodies: Vec<String> = mock.responses().iter().map(|r| r.body.clone()).collect();
        assert!(!bodies.is_empty());
        match inputs {
            Inputs::Stored => {
                assert_eq!(a.language.as_deref(), Some("de"));
                assert!(a.text.as_deref().unwrap().starts_with("MOCK-ID:v01-a"));
                assert!(bodies[0].contains("MOCK-ID:v01-a"), "Auszug im Request");
            }
            Inputs::None => {
                assert_eq!(a.text, None, "kein Auszug");
                let sample = [
                    a.title.as_deref(),
                    a.h1.as_deref(),
                    a.meta_description.as_deref(),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
                assert_eq!(
                    a.language,
                    os_ai::tasks::suggest::lang::detect(
                        &sample,
                        os_ai::tasks::suggest::lang::MIN_CONFIDENCE
                    ),
                    "Sprache aus der Erkennung"
                );
                assert!(
                    bodies.iter().all(|b| !b.contains("MOCK-ID:")),
                    "kein Auszug im Request"
                );
            }
        }
    }

    // Vorrang und Länge: gespeicherte Eingaben (3.000 Zeichen, `lang` = `fr`) vor gespeichertem HTML (`lang` = `de`).
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("both.ospider");
    crawl(&path, Inputs::None);
    {
        let f = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
        store_html(
            &f,
            "/a/",
            "<html lang=\"de\"><body><main><p>HTMLTEXT</p></main></body></html>",
        );
        os_store::ai::inputs::write(
            f.conn(),
            id_of("/a/"),
            &os_store::ai::inputs::StoredInputs {
                page_text: Some("ä".repeat(3_000)),
                html_lang: Some("fr".into()),
                ..Default::default()
            },
        )
        .unwrap();
        f.checkpoint_and_truncate().unwrap();
    }
    let ctx = context(&path);
    let a = &ctx.inputs[&id_of("/a/")];
    assert_eq!(a.language.as_deref(), Some("fr"));
    let text = a.text.as_deref().unwrap();
    assert_eq!(text.chars().count(), TEXT_EXCERPT_CHARS);
    assert!(!text.contains("HTMLTEXT"));
}

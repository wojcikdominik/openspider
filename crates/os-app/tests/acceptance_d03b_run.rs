//! Unabhängige Abnahme M4-D03b (os-app): die mitgelieferten Fragen AI-052, AI-057 und AI-058 vom Crawl bis zum Issue,
//! gegen den ai-mock, auf der Fixture-Site `tests/fixtures/ai/site/` und auf einer eigenen Site, deren deklarierte Sprache
//! sich zwischen zwei Abrufen ändert.
//!
//! Erwartungen nur aus `docs/spec/08-ai.md`. Die Fragen werden allein über ihre Kennung aktiviert (AI-031, K4-63); die
//! lokale Vorprüfung läuft in der Voreinstellung (an, 0,95).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use acceptance_d05_support::*;
use os_analyze::issues::Issues;
use os_analyze::views::filter_counts;
use os_model::{CrawlConfig, CrawlState};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const QUALITY: &str = "content-quality";
const YMYL: &str = "ymyl";
const HTML_LANG: &str = "language-matches-html-lang";
const HREFLANG: &str = "language-matches-hreflang";
const NO_LANGUAGE: &str = "Skipped (no declared language)";

const I_QUALITY: &str = "Low Content Quality (AI)";
const I_YMYL: &str = "YMYL With Low Content Quality (AI)";
const I_LANG: &str = "Language Mismatch (AI)";

const GERMAN: &str = "Unsere Werkstatt repariert seit vielen Jahren alte Möbel und fertigt neue Stücke nach \
    Maß. Wir beraten Sie gern vor Ort, nehmen die Maße auf und zeichnen einen Entwurf, den wir gemeinsam besprechen. \
    Danach wählen Sie das Holz aus, und wir beginnen mit der Arbeit.";

/// Eintrag einer Frage: Status, Quelle, Antwort.
struct Entry {
    status: String,
    source: Option<String>,
    answer: Option<Value>,
}

impl Entry {
    fn number(&self, key: &str) -> f64 {
        self.answer
            .as_ref()
            .and_then(|a| a[key].as_f64())
            .unwrap_or_else(|| panic!("{key} fehlt: {} {:?}", self.status, self.answer))
    }
}

/// Einträge einer Frage je Pfad der Seite.
fn entries(path: &Path, question: &str) -> BTreeMap<String, Entry> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT u.address, a.status, a.source, a.answer_json FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = ?1",
        )
        .unwrap();
    let rows = stmt
        .query_map([question], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Entry {
                    status: r.get(1)?,
                    source: r.get(2)?,
                    answer: r
                        .get::<_, Option<String>>(3)?
                        .map(|t| serde_json::from_str(&t).unwrap()),
                },
            ))
        })
        .unwrap()
        .map(|r| {
            let (address, entry) = r.unwrap();
            let rest = address.split_once("://").unwrap().1;
            let page = rest.find('/').map_or("/", |i| &rest[i..]);
            (page.to_string(), entry)
        })
        .collect();
    rows
}

/// Decisions-Requests mit der Frage `id`.
fn asked(mock: &Mock, id: &str) -> usize {
    let name = id.replace('-', "_");
    mock.decisions()
        .iter()
        .filter(|r| question_names(&body(r)).contains(&name))
        .count()
}

fn library_profile(site: &TestSite, ids: &[&str], auto: bool) -> CrawlConfig {
    let mut cfg = profile(site, &[]);
    cfg.ai.enabled = true;
    cfg.ai.active_questions = ids.iter().map(|s| s.to_string()).collect();
    cfg.ai.auto_run.0 = auto;
    cfg
}

/// Zähler des Issues `filter`; `None` = nicht im Issues-Tab.
fn issue(path: &Path, cfg: &CrawlConfig, filter: &str) -> Option<u64> {
    Issues::new(cfg)
        .from_counts(&filter_counts(&ro(path), cfg).unwrap())
        .into_iter()
        .find(|r| r.filter == filter)
        .map(|r| r.count)
}

// spec: AI-057 [M4]
// spec: AI-041 [M4]
// acceptance: independent
// Fixture-Site, während des Crawls und danach: Impressum ohne `lang` → `Skipped (no declared language)`; `lang="de"` mit
// englischem Text → `false`; hreflang `fr` mit deutschem Text → `false`; „Mock-Zähler = Anzahl der nicht eindeutig
// erkannten Seiten“; Seiten ohne Selbstverweis werden zu hreflang nicht gefragt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn language_questions_on_the_fixture_site() {
    let _s = serial().await;
    for auto in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let site = ai_site_with_port(dir.path()).await;
        let mock = Mock::start().await;
        let h = home(&mock, Opts::default());
        let cfg = library_profile(&site, &[HTML_LANG, HREFLANG], auto);
        h.profile(&cfg);
        crawl_to_end(&h.app, &format!("http://ai.test:{}/", site.port())).await;
        if !auto {
            run_ai(&h.app, true).await.expect("KI-Lauf");
        }
        let path = crawl_path(&h.app);

        let html = entries(&path, HTML_LANG);
        assert_eq!(html.len(), 25, "auto {auto}: ein Eintrag je URL aus G");
        for p in ["/noindex", "/error", "/redirect"] {
            assert_eq!(html[p].status, "Skipped (scope)", "auto {auto}: {p}");
        }
        assert_eq!(html["/legal"].status, NO_LANGUAGE, "auto {auto}");
        let answered: Vec<(&String, &Entry)> = html
            .iter()
            .filter(|(_, e)| e.status.starts_with("Success"))
            .collect();
        assert_eq!(answered.len(), 21, "auto {auto}");
        let local = answered
            .iter()
            .filter(|(_, e)| e.source.as_deref() == Some("local-detector"))
            .count();
        assert!(local > 0, "auto {auto}: keine Seite lokal erkannt");
        assert_eq!(asked(&mock, HTML_LANG), 21 - local, "auto {auto}");
        for (p, e) in &answered {
            if e.source.as_deref() == Some("local-detector") {
                assert!(e.number("probability") >= 0.5, "auto {auto}: {p}");
            }
        }
        assert_eq!(html["/english"].source.as_deref(), Some("decisions-api"));
        assert!(html["/english"].number("probability") < 0.5, "auto {auto}");

        let hreflang = entries(&path, HREFLANG);
        assert_eq!(hreflang.len(), 25, "auto {auto}");
        assert_eq!(asked(&mock, HREFLANG), 1, "auto {auto}: nur /french");
        assert!(hreflang["/french"].number("probability") < 0.5);
        let undeclared = hreflang.values().filter(|e| e.status == NO_LANGUAGE);
        assert_eq!(undeclared.count(), 21, "auto {auto}");

        assert_spec_statuses(&path);
        let mismatch: BTreeSet<&String> = html
            .iter()
            .chain(&hreflang)
            .filter(|(_, e)| e.answer.is_some() && e.number("probability") < 0.5)
            .map(|(p, _)| p)
            .collect();
        assert_eq!(
            issue(&path, &cfg, I_LANG),
            Some(mismatch.len() as u64),
            "auto {auto}: {mismatch:?}"
        );
    }
}

// spec: AI-052 [M4]
// spec: AI-058 [M4]
// spec: AI-041 [M4]
// acceptance: independent
// „Gesundheitsratgeber → `true`; Produktseiten → `false`“; Platzhalterseite unter 1,5; Gesundheitsratgeber mit Score 1,2 im
// kombinierten Issue; ohne AI-052 gibt es dieses Issue nicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quality_and_ymyl_on_the_fixture_site() {
    let _s = serial().await;
    let site = ai_site().await;
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    let cfg = library_profile(&site, &[QUALITY, YMYL], false);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    run_ai(&h.app, true).await.expect("KI-Lauf");
    let path = crawl_path(&h.app);

    let quality = entries(&path, QUALITY);
    let ymyl = entries(&path, YMYL);
    for (id, all) in [(QUALITY, &quality), (YMYL, &ymyl)] {
        assert_eq!(all.len(), 25, "{id}");
        let answered = all.values().filter(|e| e.status.starts_with("Success"));
        assert_eq!(answered.count(), 22, "{id}: {:?}", statuses(&path, id));
    }
    assert!(ymyl["/health"].number("probability") >= 0.5);
    for i in 1..=5 {
        let p = format!("/products/{i}");
        assert!(ymyl[&p].number("probability") < 0.5, "{p}");
    }
    assert!(quality["/placeholder"].number("score") < 1.5);
    assert!((quality["/health"].number("score") - 1.2).abs() < 1e-6);

    let low: BTreeSet<&String> = quality
        .iter()
        .filter(|(_, e)| e.answer.is_some() && e.number("score") < 1.5)
        .map(|(p, _)| p)
        .collect();
    let both = low
        .iter()
        .filter(|p| ymyl[**p].number("probability") >= 0.5)
        .count();
    assert_eq!(issue(&path, &cfg, I_QUALITY), Some(low.len() as u64));
    assert_eq!(issue(&path, &cfg, I_YMYL), Some(both as u64));
    let only_ymyl = library_profile(&site, &[YMYL], false);
    assert_eq!(issue(&path, &only_ymyl, I_YMYL), None);
    assert_eq!(issue(&path, &only_ymyl, I_QUALITY), None);
}

/// Seite der eigenen Site; `lang` leer = kein Attribut.
fn write_page(dir: &Path, name: &str, lang: &str, mock_id: &str) {
    let attr = if lang.is_empty() {
        String::new()
    } else {
        format!(" lang=\"{lang}\"")
    };
    std::fs::write(
        dir.join(name),
        format!(
            "<!doctype html><html{attr}><head><meta charset=\"utf-8\"><title>MOCK-ID:{mock_id}</title></head><body>\
             <nav><a href=\"/\">Start</a> <a href=\"/fixed.html\">1</a> <a href=\"/broken.html\">2</a> \
             <a href=\"/removed.html\">3</a></nav><main><h1>Werkstatt</h1><p>{GERMAN}</p></main></body></html>"
        ),
    )
    .unwrap();
}

// spec: AI-057 [M4]
// spec: AI-036 [M4]
// spec: AI-041 [M4]
// spec: AI-032 [M4]
// acceptance: independent
// Seite mit geändertem `<html lang>` neu gecrawlt und neu analysiert: Spalte und Issue zeigen die Antwort zur jetzt
// deklarierten Sprache, nicht die veraltete. Beide Richtungen, damit keine feste Reihenfolge der Codes genügt; ohne `lang`
// bleibt kein Mangel stehen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_changed_declared_language_replaces_the_old_answer() {
    let _s = serial().await;
    let site_dir = tempfile::tempdir().unwrap();
    let dir = site_dir.path();
    // Der Text ist deutsch: `en` ist falsch (Mock-Antwort `false`), `de` stimmt.
    write_page(dir, "index.html", "de", "d03bt-same");
    write_page(dir, "fixed.html", "en", "d03bt-other");
    write_page(dir, "broken.html", "de", "d03bt-same");
    write_page(dir, "removed.html", "en", "d03bt-other");
    let site = TestSite::start_dir_with(
        dir,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("eigene Site startet");
    let mut mock = Mock::start().await;
    mock.mock = AiMock::from_fragments(repo_file(
        "tests/fixtures/ai/d03b-acceptance/mock-answers.d",
    ))
    .expect("eigene Antworten lesbar");
    mock.server = MockServer::start(mock.mock.registrations())
        .await
        .expect("ai-mock startet");
    let h = home(&mock, Opts::default());
    let cfg = library_profile(&site, &[HTML_LANG], false);
    h.profile(&cfg);
    crawl_to_end(&h.app, START).await;
    run_ai(&h.app, true).await.expect("erster KI-Lauf");
    let path = crawl_path(&h.app);
    let mismatches = || -> BTreeSet<String> {
        let mut q = os_analyze::views::ViewQuery::new("AI Decisions", I_LANG);
        q.limit = 50;
        let page = os_analyze::views::query_view(&ro(&path), &cfg, &q).unwrap();
        let a = page.columns.iter().position(|c| c == "Address").unwrap();
        page.rows
            .iter()
            .map(|r| match &r[a] {
                os_model::Value::Text(s) => s.rsplit('/').next().unwrap().to_string(),
                other => panic!("Address: {other:?}"),
            })
            .collect()
    };
    let set =
        |names: &[&str]| -> BTreeSet<String> { names.iter().map(|s| s.to_string()).collect() };
    assert_eq!(mismatches(), set(&["fixed.html", "removed.html"]));

    write_page(dir, "fixed.html", "de", "d03bt-same");
    write_page(dir, "broken.html", "en", "d03bt-other");
    write_page(dir, "removed.html", "", "d03bt-same");
    let ids: Vec<i64> = ["fixed.html", "broken.html", "removed.html"]
        .iter()
        .map(|n| {
            ro(&path)
                .conn()
                .query_row(
                    "SELECT id FROM urls WHERE url = ?1",
                    [format!("{START}{n}")],
                    |r| r.get(0),
                )
                .unwrap()
        })
        .collect();
    outcome(
        &h.app,
        "crawl.recrawl",
        json!({"selection": {"kind": "ids", "ids": ids}}),
    )
    .await
    .expect("Neu crawlen");
    wait_state(&h.app, CrawlState::Completed, Duration::from_secs(90)).await;
    run_ai(&h.app, true).await.expect("zweiter KI-Lauf");

    assert_eq!(mismatches(), set(&["broken.html"]));
    assert_eq!(issue(&path, &cfg, I_LANG), Some(1));
}

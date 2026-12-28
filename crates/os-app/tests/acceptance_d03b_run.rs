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
        if auto {
            // Der Crawl-Zustand ist `Completed`, bevor die KI-Warteschlange leer ist (AI-020).
            wait_until("KI-Warteschlange leer", Duration::from_secs(90), || {
                [HTML_LANG, HREFLANG].iter().all(|q| {
                    let e = entries(&path, q);
                    e.len() == 25 && e.values().all(|e| e.status != "Pending")
                })
            })
            .await;
        }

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
        // Alle Seitentexte der Fixture sind kürzer als 200 Zeichen, also nicht „eindeutig“ (Nachtrag 27.12.2026). Den
        // lokalen Weg prüft die eigene Site unten.
        assert_eq!(local, 0, "auto {auto}");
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

/// Seite der eigenen Site: deklariert `lang` in `<html lang>` und in einem Selbstverweis (hreflang); leer = keine Angabe.
/// Der Text ist deutsch und lang genug für die lokale Vorprüfung.
fn write_page(dir: &Path, name: &str, lang: &str, mock_id: &str) {
    let (attr, link) = if lang.is_empty() {
        (String::new(), String::new())
    } else {
        let page = if name == "index.html" { "" } else { name };
        (
            format!(" lang=\"{lang}\""),
            format!("<link rel=\"alternate\" hreflang=\"{lang}\" href=\"{START}{page}\">"),
        )
    };
    std::fs::write(
        dir.join(name),
        format!(
            "<!doctype html><html{attr}><head><meta charset=\"utf-8\"><title>MOCK-ID:{mock_id}</title>{link}</head>\
             <body><nav><a href=\"/\">Start</a> <a href=\"/fixed.html\">1</a> <a href=\"/broken.html\">2</a> \
             <a href=\"/removed.html\">3</a> <a href=\"/same.html\">4</a></nav>\
             <main><h1>Werkstatt</h1><p>{GERMAN}</p></main></body></html>"
        ),
    )
    .unwrap();
}

/// Seiten (Dateiname) im Issue-Filter `Language Mismatch (AI)`.
fn mismatches(path: &Path, cfg: &CrawlConfig) -> BTreeSet<String> {
    let mut q = os_analyze::views::ViewQuery::new("AI Decisions", I_LANG);
    q.limit = 50;
    let page = os_analyze::views::query_view(&ro(path), cfg, &q).unwrap();
    let a = page.columns.iter().position(|c| c == "Address").unwrap();
    page.rows
        .iter()
        .map(|r| match &r[a] {
            os_model::Value::Text(s) => s.rsplit('/').next().unwrap().to_string(),
            other => panic!("Address: {other:?}"),
        })
        .collect()
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// `params_json` aller Einträge einer Frage für eine Seite.
fn params(path: &Path, question: &str, page: &str) -> Vec<String> {
    let f = ro(path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT a.params_json FROM ai_answers a JOIN urls u ON u.id = a.url_id \
             WHERE a.question_id = ?1 AND u.url = ?2",
        )
        .unwrap();
    let rows = stmt
        .query_map([question, &format!("{START}{page}")], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows
}

// spec: AI-057 [M4]
// spec: AI-041 [M4]
// spec: AI-032 [M4]
// spec: AI-015 [M4]
// acceptance: independent
// Nachtrag 27.12.2026, „Sprachwechsel“, für `<html lang>` und hreflang: Nach dem Neu-Crawlen ist die Seite offen, die alte
// Antwort zählt nicht mehr; der nächste Lauf fragt zur neuen Sprache und entfernt die alten Einträge, der Cache bleibt.
// Beide Richtungen und der Wegfall der Angabe; die unveränderte Seite behält ihre Antwort ohne neuen Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_changed_declared_language_replaces_the_old_answer() {
    let _s = serial().await;
    for question in [HTML_LANG, HREFLANG] {
        let site_dir = tempfile::tempdir().unwrap();
        let dir = site_dir.path();
        // Der Text ist deutsch: `en` ist falsch (Mock-Antwort `false`), `de` bestätigt die lokale Vorprüfung.
        write_page(dir, "index.html", "de", "d03bt-other");
        write_page(dir, "fixed.html", "en", "d03bt-other");
        write_page(dir, "broken.html", "de", "d03bt-other");
        write_page(dir, "removed.html", "en", "d03bt-other");
        write_page(dir, "same.html", "en", "d03bt-other");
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
        let cfg = library_profile(&site, &[question], false);
        h.profile(&cfg);
        crawl_to_end(&h.app, START).await;
        run_ai(&h.app, true).await.expect("erster KI-Lauf");
        let path = crawl_path(&h.app);
        let first = entries(&path, question);
        for p in ["/", "/broken.html"] {
            assert_eq!(
                first[p].source.as_deref(),
                Some("local-detector"),
                "{question} {p}"
            );
        }
        assert_eq!(
            mismatches(&path, &cfg),
            names(&["fixed.html", "removed.html", "same.html"]),
            "{question}"
        );
        let requests = asked(&mock, question);
        let cached = q_i64(&path, "SELECT COUNT(*) FROM ai_cache");

        write_page(dir, "fixed.html", "de-AT", "d03bt-other");
        write_page(dir, "broken.html", "fr", "d03bt-other");
        write_page(dir, "removed.html", "", "d03bt-other");
        let changed = ["fixed.html", "broken.html", "removed.html"];
        let ids: Vec<i64> = changed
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
        assert_eq!(
            mismatches(&path, &cfg),
            names(&["same.html"]),
            "{question}: vor dem Lauf sind die geänderten Seiten offen"
        );

        run_ai(&h.app, true).await.expect("zweiter KI-Lauf");
        assert_eq!(
            mismatches(&path, &cfg),
            names(&["broken.html", "same.html"]),
            "{question}"
        );
        assert_eq!(issue(&path, &cfg, I_LANG), Some(2), "{question}");
        assert_eq!(
            asked(&mock, question),
            requests + 1,
            "{question}: nur broken.html"
        );
        for (page, want) in [
            ("fixed.html", r#"{"code":"de"}"#),
            ("broken.html", r#"{"code":"fr"}"#),
            ("same.html", r#"{"code":"en"}"#),
        ] {
            assert_eq!(params(&path, question, page), [want], "{question} {page}");
        }
        assert!(q_i64(&path, "SELECT COUNT(*) FROM ai_cache") >= cached);
        // Wegfall der Angabe: Es bleibt nur der Eintrag ohne deklarierte Sprache.
        assert_eq!(
            params(&path, question, "removed.html"),
            ["{}"],
            "{question} removed.html"
        );
        assert_eq!(
            entries(&path, question)["/removed.html"].status,
            NO_LANGUAGE
        );
    }
}

// spec: AI-057 [M4]
// spec: AI-042 [M4]
// acceptance: independent
// „im Fragentester (AI-042) gibt es keine lokale Vorprüfung“: Die eindeutige Seite wird gefragt.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_question_tester_always_asks_the_model() {
    let _s = serial().await;
    let site_dir = tempfile::tempdir().unwrap();
    write_page(site_dir.path(), "index.html", "de", "d03bt-other");
    let site = TestSite::start_dir_with(
        site_dir.path(),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("eigene Site startet");
    let mock = Mock::start().await;
    let h = home(&mock, Opts::default());
    h.profile(&library_profile(&site, &[HTML_LANG], false));
    crawl_to_end(&h.app, START).await;
    let out = outcome(
        &h.app,
        "ai.testerRun",
        json!({ "question": HTML_LANG, "paths": ["decisions"], "urls": [START] }),
    )
    .await
    .expect("Test läuft");
    assert_eq!(asked(&mock, HTML_LANG), 1);
    assert_eq!(out["results"][0]["source"], json!("decisions-api"), "{out}");
}

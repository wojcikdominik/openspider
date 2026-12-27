//! Gemeinsame Fixture der unabhängigen Abnahmetests M4-D04: eine Crawl-Datei mit Antworten der Fragen, aus denen Issues
//! entstehen (08 AI-041), der Seitentyp-Frage (AI-040) und einer eigenen Frage mit Issue-Regel.
//!
//! Eingebunden per `#[path]` aus den Testzielen von os-analyze und os-export. Werte und Host (`d4a.test`) sind frei
//! erfunden; die erwarteten Mengen je Issue stehen in [`EXPECTED`] und folgen allein aus der Tabelle in AI-041 und den
//! Schwellwerten aus AI-037 (`true_at` 0,5 einschließlich, `below` 1,5 ausschließlich) bzw. AI-052.
//!
//! Die Fragen AI-052, AI-057 und AI-058 liefert die Bibliothek dieses Stands nicht mit; sie stehen hier mit der `id` und dem
//! `name` aus der Spec im Profil.
#![allow(dead_code)]

use std::path::Path;

use os_store::ai::suggestions::Connection;
use serde_json::{json, Value};

pub const HOST: &str = "http://d4a.test";

pub const SOFT404: &str = "soft-404";
pub const TITLE: &str = "title-matches-content";
pub const META: &str = "meta-description-matches-content";
pub const ALT: &str = "alt-text-describes-image";
pub const QUALITY: &str = "content-quality";
pub const YMYL: &str = "ymyl";
pub const LANG_HTML: &str = "language-matches-html-lang";
pub const LANG_HREFLANG: &str = "language-matches-hreflang";
pub const PAGE_TYPE: &str = "page-type";
pub const OWN: &str = "d4a-price";
pub const OWN_NAME: &str = "D4A Price Visible";

pub const I_SOFT404: &str = "Soft 404 / Placeholder (AI)";
pub const I_TITLE: &str = "Title Not Matching Content (AI)";
pub const I_META: &str = "Meta Description Not Matching Content (AI)";
pub const I_ALT: &str = "Alt Text Not Describing Image (AI)";
pub const I_LANG: &str = "Language Mismatch (AI)";
pub const I_QUALITY: &str = "Low Content Quality (AI)";
pub const I_YMYL: &str = "YMYL With Low Content Quality (AI)";

/// Seiten (ID = Position + 1). `/plain` hat keinen Title (Issue ohne KI); `/none` hat keine Antwort.
pub const PAGES: [&str; 12] = [
    "/shop/a", "/shop/b", "/c", "/d", "/e", "/refusal", "/error", "/pending", "/budget", "/quota",
    "/plain", "/none",
];

/// Seiten mit Eintrag, aber ohne Ergebnis (Status aus AI-020).
pub const NO_RESULT: [(&str, &str); 5] = [
    ("/refusal", "Refusal"),
    ("/error", "Error: Invalid output"),
    ("/pending", "Pending"),
    ("/budget", "Budget exceeded"),
    ("/quota", "Quota exceeded"),
];

/// Bilder (ID ab 101).
pub const IMAGES: [&str; 3] = ["/i/bad.png", "/i/good.png", "/i/refused.png"];

/// Beantwortete Seiten mit den Werten der Fragen.
pub struct Row {
    pub path: &'static str,
    /// `Success (cached)` statt `Success`: Beide sind Ergebnisse (AI-036).
    pub cached: bool,
    pub soft404: f64,
    pub title: f64,
    pub meta: f64,
    pub quality: f64,
    pub ymyl: f64,
    pub lang_html: f64,
    pub lang_hreflang: f64,
    pub page_type: &'static str,
    pub own: f64,
}

#[rustfmt::skip]
pub const ROWS: [Row; 6] = [
    Row { path: "/shop/a", cached: false, soft404: 0.5,    title: 0.4999, meta: 0.2, quality: 1.49, ymyl: 0.9, lang_html: 0.1, lang_hreflang: 0.1, page_type: "product",  own: 0.1 },
    Row { path: "/shop/b", cached: false, soft404: 0.4999, title: 0.5,    meta: 0.9, quality: 1.5,  ymyl: 0.9, lang_html: 0.9, lang_hreflang: 0.9, page_type: "product",  own: 0.9 },
    Row { path: "/c",      cached: true,  soft404: 0.9,    title: 0.1,    meta: 0.9, quality: 0.0,  ymyl: 0.1, lang_html: 0.1, lang_hreflang: 0.9, page_type: "category", own: 0.2 },
    Row { path: "/d",      cached: false, soft404: 0.04,   title: 0.9,    meta: 0.9, quality: 3.0,  ymyl: 0.1, lang_html: 0.9, lang_hreflang: 0.9, page_type: "article",  own: 0.9 },
    Row { path: "/e",      cached: true,  soft404: 0.04,   title: 0.2,    meta: 0.9, quality: 1.0,  ymyl: 0.5, lang_html: 0.9, lang_hreflang: 0.1, page_type: "product",  own: 0.9 },
    Row { path: "/plain",  cached: false, soft404: 0.04,   title: 0.9,    meta: 0.9, quality: 4.0,  ymyl: 0.1, lang_html: 0.9, lang_hreflang: 0.9, page_type: "other",    own: 0.9 },
];

/// Issues der Tabelle in AI-041: Filter, Typ, Priorität, Codes, Voraussetzungen (Frage-`id`s), betroffene Adressen.
pub struct Expected {
    pub filter: &'static str,
    pub issue_type: &'static str,
    pub priority: &'static str,
    pub codes: (&'static str, &'static str),
    pub questions: &'static [&'static str],
    pub paths: &'static [&'static str],
}

#[rustfmt::skip]
pub const EXPECTED: [Expected; 7] = [
    Expected { filter: I_SOFT404, issue_type: "Warning", priority: "High", codes: ("T-W2", "P-H1"), questions: &[SOFT404], paths: &["/c", "/shop/a"] },
    Expected { filter: I_TITLE, issue_type: "Warning", priority: "Medium", codes: ("T-W2", "P-M1"), questions: &[TITLE], paths: &["/c", "/e", "/shop/a"] },
    Expected { filter: I_META, issue_type: "Warning", priority: "Medium", codes: ("T-W2", "P-M1"), questions: &[META], paths: &["/shop/a"] },
    Expected { filter: I_ALT, issue_type: "Warning", priority: "Low", codes: ("T-W2", "P-L1"), questions: &[ALT], paths: &["/i/bad.png"] },
    Expected { filter: I_LANG, issue_type: "Issue", priority: "High", codes: ("T-I3", "P-H2"), questions: &[LANG_HTML, LANG_HREFLANG], paths: &["/c", "/e", "/shop/a"] },
    Expected { filter: I_QUALITY, issue_type: "Opportunity", priority: "Medium", codes: ("T-O2", "P-M1"), questions: &[QUALITY], paths: &["/c", "/e", "/shop/a"] },
    Expected { filter: I_YMYL, issue_type: "Opportunity", priority: "High", codes: ("T-O2", "P-M1"), questions: &[YMYL, QUALITY], paths: &["/e", "/shop/a"] },
];

pub fn expected(filter: &str) -> &'static Expected {
    EXPECTED
        .iter()
        .find(|e| e.filter == filter)
        .unwrap_or_else(|| panic!("Issue {filter}"))
}

pub fn address(path: &str) -> String {
    format!("{HOST}{path}")
}

pub fn addresses(paths: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = paths.iter().map(|p| address(p)).collect();
    v.sort();
    v
}

pub fn id(path: &str) -> i64 {
    if let Some(i) = IMAGES.iter().position(|p| *p == path) {
        return i as i64 + 101;
    }
    PAGES
        .iter()
        .position(|p| *p == path)
        .unwrap_or_else(|| panic!("Pfad der Fixture: {path}")) as i64
        + 1
}

fn predicate(id: &str, name: &str) -> Value {
    json!({
        "id": id, "version": "1.0.0", "name": name, "type": "predicate",
        "instructions": format!("Abnahmefrage D04: {name}?"),
        "subject": "page", "inputs": ["title", "page_text"]
    })
}

/// Eigene Frage mit Issue-Regel „`false` → Warning/Low“ (Kriterium AI-041).
pub fn own_def() -> Value {
    let mut q = predicate(OWN, OWN_NAME);
    q["issues"] = json!([{ "filter": "False", "type": "Warning", "priority": "Low" }]);
    q
}

pub fn quality_def() -> Value {
    json!({
        "id": QUALITY, "version": "1.0.0", "name": "AI Content Quality", "type": "score",
        "instructions": "Abnahmefrage D04: Wie hilfreich ist der Hauptinhalt?",
        "subject": "page", "inputs": ["title", "page_text"],
        "levels": [
            {"label": "unhelpful", "description": "kein eigener Inhalt"},
            {"label": "thin", "description": "kurz"},
            {"label": "adequate", "description": "Kernfrage beantwortet"},
            {"label": "good", "description": "vollständig"},
            {"label": "excellent", "description": "umfassend"}
        ],
        "thresholds": {"below": 1.5}
    })
}

fn library(id: &str) -> Value {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    for part in ["resources", "ai", "questions", "library"] {
        p.push(part);
    }
    p.push(format!("{id}.question.json"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

/// Fragen des Profils, die die Bibliothek nicht mitliefert.
pub fn profile_questions() -> Vec<Value> {
    vec![
        quality_def(),
        predicate(YMYL, "AI YMYL"),
        predicate(LANG_HTML, "AI Language Matches html lang"),
        predicate(LANG_HREFLANG, "AI Language Matches hreflang"),
        own_def(),
    ]
}

/// Profil mit eingeschalteter KI und den aktiven Fragen `active`.
pub fn config(active: &[&str]) -> os_model::CrawlConfig {
    let mut cfg = os_model::CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.questions = profile_questions();
    cfg.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    cfg.export.utf8_bom = false;
    cfg.export.line_ending = os_model::LineEnding::Lf;
    cfg
}

/// Alle Fragen der Fixture.
pub const ALL: [&str; 10] = [
    SOFT404,
    TITLE,
    META,
    ALT,
    QUALITY,
    YMYL,
    LANG_HTML,
    LANG_HREFLANG,
    PAGE_TYPE,
    OWN,
];

fn quote(v: Option<&str>) -> String {
    match v {
        Some(s) => format!("'{}'", s.replace('\'', "''")),
        None => "NULL".into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn answer(
    conn: &Connection,
    url: i64,
    question: &str,
    version: &str,
    params: (&str, &str),
    status: &str,
    json: Option<Value>,
) {
    let has = json.is_some();
    conn.execute_batch(&format!(
        "INSERT INTO ai_answers (url_id, question_id, question_version, params_hash, params_json, answer_json, source, \
         model, status) VALUES ({url}, {}, {}, {}, {}, {}, {}, {}, {});",
        quote(Some(question)),
        quote(Some(version)),
        quote(Some(params.0)),
        quote(Some(params.1)),
        quote(json.map(|j| j.to_string()).as_deref()),
        quote(has.then_some("decisions-api")),
        quote(has.then_some("mock-gpt")),
        quote(Some(status)),
    ))
    .unwrap();
}

fn p(v: f64) -> Value {
    json!({ "type": "predicate", "probability": v })
}

pub fn choice(value: &str) -> Value {
    json!({
        "type": "choice", "choice": value, "confidence": 0.9,
        "probabilities": [{"value": value, "probability": 0.9}]
    })
}

fn score(v: f64) -> Value {
    let labels = ["unhelpful", "thin", "adequate", "good", "excellent"];
    let level = v.round() as usize;
    json!({
        "type": "score", "score": v, "level": labels[level], "level_index": level, "confidence": 0.9,
        "probabilities": labels.iter().enumerate()
            .map(|(i, l)| json!({"label": l, "probability": if i == level { 1.0 } else { 0.0 }})).collect::<Vec<_>>()
    })
}

fn definition(question: &str) -> Value {
    profile_questions()
        .into_iter()
        .find(|q| q["id"] == question)
        .unwrap_or_else(|| library(question))
}

fn version(question: &str) -> String {
    definition(question)["version"].as_str().unwrap().into()
}

/// Seiten und Bilder ohne Antworten.
fn seed_urls(conn: &Connection) {
    let mut sql = String::new();
    let mut put = |id: i64, path: &str, ty: &str, class: &str, title: Option<&str>| {
        let a = address(path);
        sql.push_str(&format!(
            "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length, \
             status_code, content_type, content_class, in_tables, indexability, title_1, crawl_timestamp) \
             VALUES ({id}, {u}, {u}, '{HOST}', 1, 'done', 'link', 1, {}, 200, '{ty}', '{class}', 1, 'Indexable', {}, \
             '2026-12-27T03:00:00.000Z');\n",
            a.chars().count(),
            quote(title),
            u = quote(Some(&a)),
        ));
    };
    for path in PAGES {
        let title = format!("Seite {path} der Abnahme D04 mit eigenem Titel");
        let title = (path != "/plain").then_some(title.as_str());
        put(id(path), path, "text/html; charset=utf-8", "HTML", title);
    }
    for path in IMAGES {
        put(id(path), path, "image/png", "Image", None);
    }
    conn.execute_batch(&sql).unwrap();
}

fn seed_answers(conn: &Connection) {
    conn.execute_batch(
        "INSERT INTO ai_runs(id, started_at, config_json) VALUES (1, '2026-12-27T03:10:00Z', '{}');",
    )
    .unwrap();
    for q in ALL {
        conn.execute_batch(&format!(
            "INSERT INTO ai_questions (id, version, definition_json) VALUES ({}, {}, {});",
            quote(Some(q)),
            quote(Some(&version(q))),
            quote(Some(&definition(q).to_string())),
        ))
        .unwrap();
    }
    let none = ("", "{}");
    for q in ALL.into_iter().filter(|q| *q != ALT) {
        let v = version(q);
        for r in &ROWS {
            let value = match q {
                SOFT404 => p(r.soft404),
                TITLE => p(r.title),
                META => p(r.meta),
                QUALITY => score(r.quality),
                YMYL => p(r.ymyl),
                LANG_HTML => p(r.lang_html),
                LANG_HREFLANG => p(r.lang_hreflang),
                PAGE_TYPE => choice(r.page_type),
                _ => p(r.own),
            };
            let status = if r.cached {
                "Success (cached)"
            } else {
                "Success"
            };
            answer(conn, id(r.path), q, &v, none, status, Some(value));
        }
        for (path, status) in NO_RESULT {
            answer(conn, id(path), q, &v, none, status, None);
        }
    }
    // Bildfrage (AI-056): je Paar (Bild, Alt-Text) ein Eintrag. `bad.png` hat zwei unpassende und einen passenden Text.
    let v = version(ALT);
    for (path, alt, status, value) in [
        ("/i/bad.png", "eins", "Success", Some(p(0.1))),
        ("/i/bad.png", "zwei", "Success (cached)", Some(p(0.2))),
        ("/i/bad.png", "drei", "Success", Some(p(0.9))),
        ("/i/good.png", "gut", "Success", Some(p(0.5))),
        ("/i/refused.png", "nein", "Refusal", None),
    ] {
        let params = json!({ "alt": alt }).to_string();
        answer(conn, id(path), ALT, &v, (alt, &params), status, value);
    }
}

/// Neue Crawl-Datei `name` in `dir` (Zustand `Completed`); ohne `answers` fehlen nur die KI-Tabelleninhalte.
pub fn create(
    dir: &Path,
    name: &str,
    config: os_model::CrawlConfig,
    answers: bool,
) -> os_store::CrawlFile {
    let created = os_model::Timestamp::from_db("2026-12-27T03:00:00.000Z").unwrap();
    let init = os_store::CrawlInit {
        crawl_id: os_model::IdSource::new_crawl_id(&os_model::SeededIds::new(404), created),
        mode: os_model::CrawlMode::Spider,
        start_url: Some(format!("{HOST}/")),
        list_source: None,
        project: "Abnahme D04".into(),
        name: "D04 Antworten".into(),
        config,
        created_at: created,
    };
    let f = os_store::CrawlFile::create(&dir.join(name), &init, os_store::StorageProfile::Balanced)
        .unwrap();
    seed_urls(f.conn());
    if answers {
        seed_answers(f.conn());
    }
    f.set_meta("state", "Completed").unwrap();
    f
}

/// Ersetzt die Antwort einer Seite wie eine Neuanalyse (Änderungszähler der Datei steigt mit).
pub fn replace_answer(f: &os_store::CrawlFile, path: &str, question: &str, value: Value) {
    f.conn()
        .execute_batch(&format!(
            "DELETE FROM ai_answers WHERE url_id = {} AND question_id = {};",
            id(path),
            quote(Some(question))
        ))
        .unwrap();
    answer(
        f.conn(),
        id(path),
        question,
        &version(question),
        ("", "{}"),
        "Success",
        Some(value),
    );
    f.conn()
        .execute_batch(
            "UPDATE crawl_meta SET value = CAST(value AS INTEGER) + 1 WHERE key = 'change_seq';",
        )
        .unwrap();
}

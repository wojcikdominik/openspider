//! Gemeinsame Fixture der unabhängigen Abnahmetests M4-D02a: eine Crawl-Datei mit Antworten der Decision-Fragen in
//! allen Statuswerten (08 AI-020), Grenzwerten der Schwellwerte (AI-037), zwei Versionen einer Frage (AI-031) und den
//! Antworten einer nicht mehr aktiven Frage.
//!
//! Eingebunden per `#[path]` aus den Testzielen von os-analyze, os-export und os-app; nutzt nur `os_store`, `os_model`
//! und `serde_json`. Die Werte sind frei erfunden (Host `d2a.test`, 08 Konventionen „lokale Testhosts“).
//!
//! Fragen (Profilfragen, `subject = page`):
//! * `d2a-pred` „D2A Pred“ (`predicate`, 1.0.0) – Grenzwerte 0,35 / 0,4999 / 0,5 / 0,6499 / 0,65 / 0,08 und alle
//!   Statuswerte ohne Ergebnis.
//! * `d2a-choice` „D2A Choice“ (`choice`, Werte `alpha`, `beta`, `gamma` in dieser Reihenfolge) – Konfidenz 0,6 und
//!   0,5999; gespeicherte Wahrscheinlichkeiten in abweichender Reihenfolge.
//! * `d2a-score` „D2A Score“ (`score`, Levels `Poor`, `Fair`, `Good`, `Great`, `thresholds.below = 1.5`) – Score 1,49 und
//!   1,5.
//! * `d2a-ver` „D2A Ver“ (`predicate`, aktuelle Definition 2.0.0; gespeichert 1.0.0 und 2.0.0).
//! * `d2a-gone` „D2A Gone“ (`predicate`, 1.0.0) – Antworten gespeichert, Frage nicht aktiv.
//! * Systemfrage `soft-404` „AI Soft 404“ (1.0.0) – eine Antwort 0,08 an `/p0080`.
#![allow(dead_code)]

use std::path::Path;

use serde_json::{json, Value};

pub const HOST: &str = "http://d2a.test";
pub const MODEL: &str = "mock-gpt";

pub const PRED: &str = "d2a-pred";
pub const CHOICE: &str = "d2a-choice";
pub const SCORE: &str = "d2a-score";
pub const VER: &str = "d2a-ver";
pub const GONE: &str = "d2a-gone";
pub const SOFT404: &str = "soft-404";

pub const PRED_NAME: &str = "D2A Pred";
pub const CHOICE_NAME: &str = "D2A Choice";
pub const SCORE_NAME: &str = "D2A Score";
pub const VER_NAME: &str = "D2A Ver";
pub const GONE_NAME: &str = "D2A Gone";
pub const SOFT404_NAME: &str = "AI Soft 404";

/// Seiten in ID-Reihenfolge (ID = Position + 1): Pfad, Statuscode, Indexierbarkeit.
pub const PAGES: [(&str, i64, &str); 17] = [
    ("/", 200, "Indexable"),
    ("/p0350", 200, "Indexable"),
    ("/p04999", 200, "Indexable"),
    ("/p0500", 200, "Indexable"),
    ("/p06499", 200, "Indexable"),
    ("/p0650", 200, "Indexable"),
    ("/p0080", 200, "Indexable"),
    ("/refusal", 200, "Indexable"),
    ("/error", 200, "Indexable"),
    ("/budget", 200, "Indexable"),
    ("/quota", 200, "Indexable"),
    ("/pending", 200, "Indexable"),
    ("/input", 200, "Indexable"),
    ("/noindex", 200, "Non-Indexable"),
    ("/missing", 404, "Non-Indexable"),
    ("/cached", 200, "Indexable"),
    ("/limit", 200, "Indexable"),
];

/// Seiten außerhalb des Standard-Geltungsbereichs (noindex, 404).
pub const OUT_OF_SCOPE: [&str; 2] = ["/noindex", "/missing"];

/// Status bzw. Wahrscheinlichkeit der Frage `d2a-pred` je Pfad.
pub enum Pred {
    P(f64),
    Cached(f64),
    Status(&'static str),
}

pub fn pred_entry(path: &str) -> Pred {
    match path {
        "/" => Pred::P(0.9),
        "/p0350" => Pred::P(0.35),
        "/p04999" => Pred::P(0.4999),
        "/p0500" => Pred::P(0.5),
        "/p06499" => Pred::P(0.6499),
        "/p0650" => Pred::P(0.65),
        "/p0080" => Pred::P(0.08),
        "/refusal" => Pred::Status("Refusal"),
        "/error" => Pred::Status("Error: 500 Internal Server Error"),
        "/budget" => Pred::Status("Budget exceeded"),
        "/quota" => Pred::Status("Quota exceeded"),
        "/pending" => Pred::Status("Pending"),
        "/input" => Pred::Status("Skipped (input unavailable)"),
        "/noindex" | "/missing" => Pred::Status("Skipped (scope)"),
        "/cached" => Pred::Cached(0.7),
        "/limit" => Pred::Status("Error: Output limit reached"),
        other => panic!("unbekannter Pfad {other}"),
    }
}

/// Erwarteter Status der Frage `d2a-pred` je Pfad.
pub fn pred_status(path: &str) -> &'static str {
    match pred_entry(path) {
        Pred::P(_) => "Success",
        Pred::Cached(_) => "Success (cached)",
        Pred::Status(s) => s,
    }
}

/// Wahrscheinlichkeit der Frage `d2a-pred` (nur mit Ergebnis).
pub fn pred_probability(path: &str) -> Option<f64> {
    match pred_entry(path) {
        Pred::P(p) | Pred::Cached(p) => Some(p),
        Pred::Status(_) => None,
    }
}

pub fn address(path: &str) -> String {
    format!("{HOST}{path}")
}

pub fn id(path: &str) -> i64 {
    PAGES
        .iter()
        .position(|p| p.0 == path)
        .unwrap_or_else(|| panic!("Pfad der Fixture: {path}")) as i64
        + 1
}

/// Adressen zu Pfaden (sortiert).
pub fn addresses(paths: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = paths.iter().map(|p| address(p)).collect();
    v.sort();
    v
}

/// Alle Pfade der Fixture.
pub fn all_paths() -> Vec<&'static str> {
    PAGES.iter().map(|p| p.0).collect()
}

pub fn pred_def(version: &str, thresholds: Option<Value>) -> Value {
    let mut v = json!({
        "id": PRED, "version": version, "name": PRED_NAME, "type": "predicate",
        "instructions": "Abnahmefrage D02a: trifft die Aussage auf die Seite zu?",
        "subject": "page", "inputs": ["url", "title"]
    });
    if let Some(t) = thresholds {
        v["thresholds"] = t;
    }
    v
}

pub fn choice_def() -> Value {
    json!({
        "id": CHOICE, "version": "1.0.0", "name": CHOICE_NAME, "type": "choice",
        "instructions": "Abnahmefrage D02a: welcher Wert passt?",
        "subject": "page", "inputs": ["url", "title"],
        "choices": [
            {"value": "alpha", "description": "erster Wert"},
            {"value": "beta", "description": "zweiter Wert"},
            {"value": "gamma", "description": "dritter Wert"}
        ]
    })
}

pub fn score_def() -> Value {
    json!({
        "id": SCORE, "version": "1.0.0", "name": SCORE_NAME, "type": "score",
        "instructions": "Abnahmefrage D02a: wie gut ist die Seite?",
        "subject": "page", "inputs": ["url", "title"],
        "levels": [
            {"label": "Poor", "description": "schlecht"},
            {"label": "Fair", "description": "mittel"},
            {"label": "Good", "description": "gut"},
            {"label": "Great", "description": "sehr gut"}
        ],
        "thresholds": {"below": 1.5}
    })
}

pub fn ver_def(version: &str) -> Value {
    json!({
        "id": VER, "version": version, "name": VER_NAME, "type": "predicate",
        "instructions": format!("Abnahmefrage D02a in Version {version}: ist die Seite aktuell?"),
        "subject": "page", "inputs": ["url", "title"]
    })
}

pub fn gone_def() -> Value {
    json!({
        "id": GONE, "version": "1.0.0", "name": GONE_NAME, "type": "predicate",
        "instructions": "Abnahmefrage D02a: nicht mehr aktive Frage.",
        "subject": "page", "inputs": ["url"]
    })
}

/// Mitgelieferte Definition einer Systemfrage (`resources/ai/questions/library/<id>.question.json`).
pub fn library_def(id: &str) -> Value {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    p.push(format!("resources/ai/questions/library/{id}.question.json"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

/// Profil mit den Fragen der Fixture; aktiv `active` (in dieser Reihenfolge), KI im Profil eingeschaltet.
pub fn config_with(active: &[&str]) -> os_model::CrawlConfig {
    let mut cfg = os_model::CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.questions = vec![
        pred_def("1.0.0", None),
        choice_def(),
        score_def(),
        ver_def("2.0.0"),
        gone_def(),
    ];
    cfg.ai.active_questions = active.iter().map(|s| s.to_string()).collect();
    cfg.export.utf8_bom = false;
    cfg.export.line_ending = os_model::LineEnding::Lf;
    cfg
}

/// Standardprofil der Fixture: die vier aktiven Profilfragen (ohne `d2a-gone`).
pub fn config() -> os_model::CrawlConfig {
    config_with(&[PRED, CHOICE, SCORE, VER])
}

fn q(v: Option<&str>) -> String {
    match v {
        Some(s) => format!("'{}'", s.replace('\'', "''")),
        None => "NULL".into(),
    }
}

fn answer(
    conn: &os_store::ai::suggestions::Connection,
    path: &str,
    question: &str,
    version: &str,
    status: &str,
    json: Option<Value>,
    source: Option<&str>,
) {
    conn.execute_batch(&format!(
        "INSERT INTO ai_answers (url_id, question_id, question_version, params_hash, params_json, answer_json, \
         raw_confidence, source, model, status, request_id) VALUES ({}, {}, {}, '', '{{}}', {}, NULL, {}, {}, {}, NULL);",
        id(path),
        q(Some(question)),
        q(Some(version)),
        q(json.map(|j| j.to_string()).as_deref()),
        q(source),
        q(source.map(|_| MODEL)),
        q(Some(status)),
    ))
    .unwrap();
}

fn choice_answer(choice: &str, confidence: f64, probs: &[(&str, f64)]) -> Value {
    json!({
        "type": "choice", "choice": choice, "confidence": confidence,
        "probabilities": probs.iter().map(|(v, p)| json!({"value": v, "probability": p})).collect::<Vec<_>>()
    })
}

fn score_answer(score: f64, level: &str, confidence: f64, probs: &[(&str, f64)]) -> Value {
    json!({
        "type": "score", "score": score, "level": level, "level_index": 0, "confidence": confidence,
        "probabilities": probs.iter().map(|(l, p)| json!({"label": l, "probability": p})).collect::<Vec<_>>()
    })
}

/// Füllt eine leere Crawl-Datei mit der Fixture.
pub fn seed(conn: &os_store::ai::suggestions::Connection) {
    let mut sql = String::new();
    for (i, (path, code, indexability)) in PAGES.iter().enumerate() {
        let a = address(path);
        sql.push_str(&format!(
            "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length, \
             status_code, content_type, content_class, in_tables, indexability, title_1, crawl_timestamp) \
             VALUES ({id}, {a}, {a}, '{HOST}', 1, 'done', 'link', 1, {len}, {code}, 'text/html; charset=utf-8', \
             'HTML', 1, '{indexability}', {t}, '2026-12-01T03:00:00.000Z');\n",
            id = i + 1,
            a = q(Some(&a)),
            len = a.chars().count(),
            t = q(Some(&format!("Seite {path}"))),
        ));
    }
    sql.push_str(
        "INSERT INTO ai_runs(id, started_at, config_json) VALUES (1, '2026-12-01T03:10:00Z', '{}');\n",
    );
    conn.execute_batch(&sql).unwrap();

    for (qid, version, def) in [
        (PRED, "1.0.0", pred_def("1.0.0", None)),
        (CHOICE, "1.0.0", choice_def()),
        (SCORE, "1.0.0", score_def()),
        (VER, "1.0.0", ver_def("1.0.0")),
        (VER, "2.0.0", ver_def("2.0.0")),
        (GONE, "1.0.0", gone_def()),
        (SOFT404, "1.0.0", library_def(SOFT404)),
    ] {
        conn.execute_batch(&format!(
            "INSERT INTO ai_questions (id, version, definition_json) VALUES ({}, {}, {});",
            q(Some(qid)),
            q(Some(version)),
            q(Some(&def.to_string())),
        ))
        .unwrap();
    }

    for (path, _, _) in PAGES {
        let out = OUT_OF_SCOPE.contains(&path);
        // d2a-pred
        match pred_entry(path) {
            Pred::P(p) => answer(
                conn,
                path,
                PRED,
                "1.0.0",
                "Success",
                Some(json!({"type": "predicate", "probability": p})),
                Some("decisions-api"),
            ),
            Pred::Cached(p) => answer(
                conn,
                path,
                PRED,
                "1.0.0",
                "Success (cached)",
                Some(json!({"type": "predicate", "probability": p})),
                Some("self-reported"),
            ),
            Pred::Status("Refusal") => answer(
                conn,
                path,
                PRED,
                "1.0.0",
                "Refusal",
                Some(json!({"refusal_reason": "Policy"})),
                Some("decisions-api"),
            ),
            Pred::Status(s) => answer(conn, path, PRED, "1.0.0", s, None, None),
        }
        // d2a-choice, d2a-score
        if out {
            answer(conn, path, CHOICE, "1.0.0", "Skipped (scope)", None, None);
            answer(conn, path, SCORE, "1.0.0", "Skipped (scope)", None, None);
        } else {
            let (c, s) = match path {
                "/" => (
                    choice_answer(
                        "gamma",
                        0.6,
                        &[("gamma", 0.6), ("alpha", 0.25), ("beta", 0.15)],
                    ),
                    score_answer(
                        1.49,
                        "Fair",
                        0.5,
                        &[("Great", 0.1), ("Good", 0.3), ("Fair", 0.5), ("Poor", 0.1)],
                    ),
                ),
                "/p0350" => (
                    choice_answer(
                        "beta",
                        0.5999,
                        &[("beta", 0.5999), ("gamma", 0.3001), ("alpha", 0.1)],
                    ),
                    score_answer(
                        1.5,
                        "Good",
                        0.5,
                        &[("Poor", 0.1), ("Fair", 0.3), ("Good", 0.5), ("Great", 0.1)],
                    ),
                ),
                _ => (
                    choice_answer(
                        "alpha",
                        0.9,
                        &[("alpha", 0.9), ("beta", 0.05), ("gamma", 0.05)],
                    ),
                    score_answer(
                        3.0,
                        "Great",
                        0.9,
                        &[
                            ("Poor", 0.0),
                            ("Fair", 0.05),
                            ("Good", 0.05),
                            ("Great", 0.9),
                        ],
                    ),
                ),
            };
            answer(
                conn,
                path,
                CHOICE,
                "1.0.0",
                "Success",
                Some(c),
                Some("decisions-api"),
            );
            answer(
                conn,
                path,
                SCORE,
                "1.0.0",
                "Success",
                Some(s),
                Some("decisions-api"),
            );
        }
        // d2a-ver: `/` in beiden Versionen, `/p0350` nur in 1.0.0, sonst 2.0.0.
        let p = |v: f64| Some(json!({"type": "predicate", "probability": v}));
        match path {
            "/" => {
                answer(
                    conn,
                    path,
                    VER,
                    "1.0.0",
                    "Success",
                    p(0.9),
                    Some("decisions-api"),
                );
                answer(
                    conn,
                    path,
                    VER,
                    "2.0.0",
                    "Success",
                    p(0.1),
                    Some("decisions-api"),
                );
            }
            "/p0350" => answer(
                conn,
                path,
                VER,
                "1.0.0",
                "Success",
                p(0.9),
                Some("decisions-api"),
            ),
            _ if out => answer(conn, path, VER, "2.0.0", "Skipped (scope)", None, None),
            _ => answer(
                conn,
                path,
                VER,
                "2.0.0",
                "Success",
                p(0.2),
                Some("decisions-api"),
            ),
        }
        // d2a-gone: Antworten einer nicht mehr aktiven Frage.
        answer(
            conn,
            path,
            GONE,
            "1.0.0",
            "Success",
            p(0.9),
            Some("decisions-api"),
        );
    }
    // Systemfrage soft-404: nur `/p0080` mit 0,08.
    answer(
        conn,
        "/p0080",
        SOFT404,
        "1.0.0",
        "Success",
        Some(json!({"type": "predicate", "probability": 0.08})),
        Some("decisions-api"),
    );
}

/// Neue Crawl-Datei `name` in `dir` (Zustand `Completed`) mit der Fixture und dem Profil `config`.
pub fn create(dir: &Path, name: &str, config: os_model::CrawlConfig) -> os_store::CrawlFile {
    let created = os_model::Timestamp::from_db("2026-12-01T03:00:00.000Z").unwrap();
    let init = os_store::CrawlInit {
        crawl_id: os_model::IdSource::new_crawl_id(&os_model::SeededIds::new(2402), created),
        mode: os_model::CrawlMode::Spider,
        start_url: Some(format!("{HOST}/")),
        list_source: None,
        project: "Abnahme D02a".into(),
        name: "D02a Ergebnisse".into(),
        config,
        created_at: created,
    };
    let f = os_store::CrawlFile::create(&dir.join(name), &init, os_store::StorageProfile::Balanced)
        .unwrap();
    seed(f.conn());
    f.set_meta("state", "Completed").unwrap();
    f
}

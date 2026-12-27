//! Unabhängige Abnahme M4-D03b (os-export): Der Export „AI Decisions:All Answers“ nennt für die Sprachfragen nur die
//! Antwort zur aktuell deklarierten Sprache (08 AI-057, Nachtrag 27.12.2026), wie die Spalten.
// acceptance: independent

#[path = "../../../tests/fixtures/ai/d04-acceptance/answers.rs"]
mod answers;

use answers::{address, create, id, LANG_HREFLANG, LANG_HTML};
use os_export::{export_bulk, Format};
use os_model::CrawlConfig;
use os_store::ai::inputs::{self, StoredInputs};

/// Wahrscheinlichkeiten der Zeilen einer Seite im Export (leere Zellen eingeschlossen).
fn exported(f: &os_store::CrawlFile, cfg: &CrawlConfig, question: &str, page: &str) -> Vec<f64> {
    let dir = tempfile::tempdir().unwrap();
    let items = export_bulk(f, cfg, "AI Decisions:All Answers", dir.path(), Format::Csv).unwrap();
    let text = std::fs::read_to_string(&items[0].path).unwrap();
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let mut records = reader.records().map(Result::unwrap);
    let header = records.next().expect("Kopfzeile");
    let column = header
        .iter()
        .position(|h| h == "Probability")
        .expect("Spalte Probability");
    let page = address(page);
    records
        .filter(|r| r.iter().any(|c| c == page) && r.iter().any(|c| c == question))
        .filter_map(|r| r[column].parse().ok())
        .collect()
}

// spec: AI-057 [M4]
// spec: AI-039 [M4]
// acceptance: independent
#[test]
fn the_export_names_only_the_answer_to_the_current_language() {
    for question in [LANG_HTML, LANG_HREFLANG] {
        let mut cfg = CrawlConfig::default();
        cfg.ai.enabled = true;
        cfg.ai.active_questions = vec![question.to_string()];
        let dir = tempfile::tempdir().unwrap();
        let f = create(dir.path(), "d03b.ospider", cfg.clone(), false);
        let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        p.pop();
        p.pop();
        for part in ["resources", "ai", "questions", "library"] {
            p.push(part);
        }
        let text = std::fs::read_to_string(p.join(format!("{question}.question.json"))).unwrap();
        let def: serde_json::Value = serde_json::from_str(&text).unwrap();
        let version = def["version"].as_str().unwrap();
        let mut sql = format!(
            "INSERT INTO ai_questions (id, version, definition_json) VALUES ('{question}', '{version}', '{}');\n",
            def.to_string().replace('\'', "''")
        );
        for (code, probability) in [("de", 0.125), ("fr", 0.875)] {
            sql.push_str(&format!(
                "INSERT INTO ai_answers (url_id, question_id, question_version, params_hash, params_json, answer_json, \
                 source, model, status) VALUES ({}, '{question}', '{version}', 'd03b-{code}', '{{\"code\":\"{code}\"}}', \
                 '{{\"type\":\"predicate\",\"probability\":{probability}}}', 'decisions-api', 'mock-gpt', 'Success');\n",
                id("/c")
            ));
        }
        f.conn().execute_batch(&sql).unwrap();
        for (code, want) in [
            ("de-AT", vec![0.125]),
            ("FR", vec![0.875]),
            ("es", vec![]),
            ("de_DE", vec![]),
        ] {
            let stored = StoredInputs {
                html_lang: Some(code.into()),
                ..StoredInputs::default()
            };
            inputs::write(f.conn(), id("/c"), &stored).unwrap();
            f.conn()
                .execute_batch(&format!(
                    "DELETE FROM hreflang; INSERT INTO hreflang (url_id, source, position, code_raw, code_norm, \
                     code_valid, href_raw, url, target_id, in_head) VALUES ({i}, 'html', 0, '{code}', '{}', 1, '{a}', \
                     '{a}', {i}, 1);",
                    code.to_lowercase(),
                    i = id("/c"),
                    a = address("/c"),
                ))
                .unwrap();
            assert_eq!(
                exported(&f, &cfg, question, "/c"),
                want,
                "{question} {code}"
            );
        }
    }
}

//! Testläufe des Fragentesters (08 AI-042) in `ai_runs`: Sie schreiben ins Kostenprotokoll und in den Cache, aber nicht in
//! `ai_answers`, und zählen nicht in das Crawl-Budget. Die übrigen Laufangaben stehen in [`super::answers`].
use rusqlite::{params, Connection, OptionalExtension};

use super::requests::{LoggedRequest, RequestFilter};
use crate::StoreError;

pub const TABLE: &str = "ai_runs";

/// Bezeichnung eines Testlaufs in der Spalte `Run` des Kostenprotokolls.
pub const TEST_RUN: &str = "Test";

/// Bedingung über `ai_requests`: Zeile gehört nicht zu einem Testlauf.
pub(crate) const NOT_A_TEST: &str =
    "NOT EXISTS (SELECT 1 FROM ai_runs t WHERE t.id = ai_requests.run_id \
     AND json_extract(t.config_json, '$.test') = 1)";

/// Legt die Laufzeile eines Tests an. Sie gilt sofort als beendet: „Fortsetzen“ übernimmt nie einen Testlauf.
pub fn begin_test_run(
    conn: &Connection,
    started_at: &str,
    question: &str,
    budget_microusd: u64,
) -> Result<i64, StoreError> {
    let snapshot = serde_json::json!({"test": true, "question": question});
    let id = super::answers::begin_run(
        conn,
        started_at,
        Some(budget_microusd),
        &snapshot.to_string(),
    )?;
    super::answers::finish_run(conn, id, started_at)?;
    Ok(id)
}

/// Verdeckt `ai_answers` und `ai_questions` für diese Verbindung mit leeren temporären Tabellen: Ein Test liest und schreibt
/// Antworten nur dort, die Ergebnisspalten des Crawls bleiben unberührt. Antworten der Frage `keep` (Seitentyp als Eingabe
/// anderer Fragen, AI-032) werden übernommen. `ai_requests` und `ai_cache` bleiben die Tabellen der Crawl-Datei.
pub fn shadow_answers(conn: &Connection, keep: Option<&str>) -> Result<(), StoreError> {
    conn.execute_batch(
        "DROP TABLE IF EXISTS temp.ai_answers;
         DROP TABLE IF EXISTS temp.ai_questions;
         CREATE TEMP TABLE ai_answers AS SELECT * FROM main.ai_answers WHERE 0;
         CREATE UNIQUE INDEX temp.ai_answers_test ON ai_answers(url_id, question_id, question_version, params_hash);
         CREATE TEMP TABLE ai_questions AS SELECT * FROM main.ai_questions WHERE 0;
         CREATE UNIQUE INDEX temp.ai_questions_test ON ai_questions(id, version);",
    )?;
    if let Some(id) = keep {
        conn.execute(
            "INSERT INTO temp.ai_answers SELECT * FROM main.ai_answers WHERE question_id = ?1",
            params![id],
        )?;
    }
    Ok(())
}

/// Wie [`shadow_answers`] für eigene Prompts (04 INTEG-170): Ergebnisse, Vektoren und Text-Hashes des Tests stehen nur in leeren
/// temporären Tabellen dieser Verbindung.
pub fn shadow_prompt_results(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(
        "DROP TABLE IF EXISTS temp.ai_prompt_results;
         DROP TABLE IF EXISTS temp.ai_embeddings;
         DROP TABLE IF EXISTS temp.url_ext;
         CREATE TEMP TABLE ai_prompt_results AS SELECT * FROM main.ai_prompt_results WHERE 0;
         CREATE UNIQUE INDEX temp.ai_prompt_results_test ON ai_prompt_results(url_id, prompt_id, prompt_version);
         CREATE TEMP TABLE ai_embeddings AS SELECT * FROM main.ai_embeddings WHERE 0;
         CREATE UNIQUE INDEX temp.ai_embeddings_test
           ON ai_embeddings(url_id, prompt_id, prompt_version, provider, model, dimensions);
         CREATE TEMP TABLE url_ext AS SELECT * FROM main.url_ext WHERE 0;",
    )?;
    Ok(())
}

/// Protokollzeilen eines Laufs in Schreibreihenfolge.
pub fn requests_of(conn: &Connection, run_id: i64) -> Result<Vec<LoggedRequest>, StoreError> {
    let mut rows = super::requests::list(conn, &RequestFilter::default())?;
    rows.retain(|r| r.record.run_id == run_id);
    Ok(rows)
}

/// Leert die Antworten einer Frage in den verdeckenden Tabellen ([`shadow_answers`]).
pub fn forget_answers(conn: &Connection, question_id: &str) -> Result<(), StoreError> {
    conn.execute(
        "DELETE FROM temp.ai_answers WHERE question_id = ?1",
        params![question_id],
    )?;
    Ok(())
}

/// Antwort des Tests zu einer URL (höchstens eine nach [`forget_answers`]).
pub fn answer_of(
    conn: &Connection,
    url_id: i64,
    question_id: &str,
) -> Result<Option<super::answers::AnswerRow>, StoreError> {
    let key: Option<(String, String)> = conn
        .query_row(
            "SELECT question_version, params_hash FROM temp.ai_answers
             WHERE url_id = ?1 AND question_id = ?2 LIMIT 1",
            params![url_id, question_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match key {
        Some((version, hash)) => super::answers::get(conn, url_id, question_id, &version, &hash),
        None => Ok(None),
    }
}

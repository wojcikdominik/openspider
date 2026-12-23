//! Ergebnisse der eigenen KI-Prompts, Tabelle `ai_prompt_results` (04 INTEG-162, -166, -174; 08 AI-020): je (URL, Prompt, Stand)
//! eine Zeile.
//!
//! `result_json` je Kategorie: Chat = JSON-Text; Moderation = `{"flagged": bool, "categories": [..]}`; Embeddings =
//! `{"dimensions": n}` (der Vektor steht in `ai_embeddings`). Ohne Ergebnis ist die Spalte leer, der Grund steht in `status`.
use std::collections::BTreeMap;

use os_model::ai::prompts::{PromptCategory, PromptDef};
use rusqlite::params;
use serde_json::{json, Value};

use super::cache::{self, CacheRow};
use super::embeddings::{self, EmbeddingSource, NewEmbedding};
use super::requests::{insert_with_details, RequestDetails, RequestRecord};
use super::suggestions::mark_changed;
use crate::StoreError;

/// Verbindungstyp, damit Aufrufer ohne eigene `rusqlite`-Abhängigkeit ihn benennen können.
pub type Connection = rusqlite::Connection;

pub const TABLE: &str = "ai_prompt_results";

const PENDING: &str = "Pending";

/// Stand eines Prompts (`prompt_version`): Kurz-Hash über alles, was das Ergebnis bestimmt. Eine Änderung an Text, Eingabe, Modell,
/// Parametern oder Begrenzung ergibt einen neuen Stand und damit neue Ergebnisse; Name und Ein/Aus ändern ihn nicht.
pub fn version_of(def: &PromptDef) -> String {
    use sha2::{Digest, Sha256};
    let parameters: BTreeMap<&str, &Value> = def
        .parameters
        .iter()
        .map(|p| (p.name.as_str(), &p.value))
        .collect();
    let chat = def.category() == Some(PromptCategory::Chat);
    let content = json!([
        def.provider,
        def.category,
        def.model,
        def.input,
        def.prompt,
        chat.then_some(&def.system_prompt),
        parameters,
        def.content_limit(),
    ]);
    let mut hash = hex::encode(Sha256::digest(content.to_string().as_bytes()));
    hash.truncate(12);
    hash
}

/// Eine Ergebniszeile.
#[derive(Debug, Clone, PartialEq)]
pub struct PromptResult {
    pub url_id: i64,
    pub prompt_id: String,
    pub prompt_version: String,
    pub result: Option<Value>,
    pub status: String,
    pub model: Option<String>,
    /// Letzte Protokollzeile des Eintrags.
    pub request_id: Option<i64>,
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PromptResult> {
    Ok(PromptResult {
        url_id: r.get(0)?,
        prompt_id: r.get(1)?,
        prompt_version: r.get(2)?,
        result: r
            .get::<_, Option<String>>(3)?
            .and_then(|t| serde_json::from_str(&t).ok()),
        status: r.get(4)?,
        model: r.get(5)?,
        request_id: r.get(6)?,
    })
}

const COLUMNS: &str = "url_id, prompt_id, prompt_version, result_json, status, model, request_id";

fn write(conn: &Connection, r: &PromptResult) -> Result<(), StoreError> {
    conn.prepare_cached(&format!(
        "INSERT OR REPLACE INTO ai_prompt_results ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
    ))?
    .execute(params![
        r.url_id,
        r.prompt_id,
        r.prompt_version,
        r.result.as_ref().map(Value::to_string),
        r.status,
        r.model,
        r.request_id
    ])?;
    Ok(())
}

fn savepoint<T>(
    conn: &Connection,
    work: impl FnOnce() -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    conn.execute_batch("SAVEPOINT ai_prompt_results")?;
    let result = work();
    conn.execute_batch(if result.is_ok() {
        "RELEASE ai_prompt_results"
    } else {
        "ROLLBACK TO ai_prompt_results; RELEASE ai_prompt_results"
    })?;
    result
}

/// Vektor einer Seite: Kennung, Hash des gesendeten Texts, Werte.
pub type PageVector = (i64, String, Vec<f32>);

/// Was eine verarbeitete Antwort schreibt.
#[derive(Debug, Clone, Default)]
pub struct PromptCommit {
    pub requests: Vec<(RequestRecord, RequestDetails)>,
    pub cache: Vec<CacheRow>,
    pub vectors: Option<(EmbeddingSource, Vec<PageVector>)>,
    /// Embedding-Prompt und Hash des heutigen Texts je Seite; macht die Vektoren für die semantische Analyse aktuell (INTEG-188).
    pub inputs: Option<(String, Vec<(i64, String)>)>,
    /// Zeilen ohne `request_id` erhalten die letzte neue Protokollzeile, wenn es eine gibt.
    pub results: Vec<PromptResult>,
}

/// Schreibt Protokoll, Cache, Vektoren und Ergebnisse in einem Zug (08 AI-020: ganz oder gar nicht) und meldet die URLs an den
/// Änderungsfeed.
pub fn commit(conn: &Connection, c: &PromptCommit) -> Result<(), StoreError> {
    savepoint(conn, || {
        let mut last = None;
        for (record, details) in &c.requests {
            last = Some(insert_with_details(conn, record, details)?);
        }
        for r in &c.cache {
            cache::put(conn, r)?;
        }
        if let Some((source, rows)) = &c.vectors {
            let rows: Vec<NewEmbedding<'_>> = rows
                .iter()
                .map(|(url_id, input_hash, vector)| NewEmbedding {
                    url_id: *url_id,
                    input_hash,
                    vector,
                })
                .collect();
            embeddings::put(conn, source, &rows)?;
        }
        if let Some((prompt, rows)) = &c.inputs {
            embeddings::set_inputs_of(conn, prompt, rows)?;
        }
        for r in &c.results {
            write(
                conn,
                &PromptResult {
                    request_id: r.request_id.or(last),
                    ..r.clone()
                },
            )?;
        }
        mark_changed(
            conn,
            &c.results.iter().map(|r| r.url_id).collect::<Vec<_>>(),
        )
    })
}

/// Setzt den Status von Einträgen ohne Ergebnis (offen, übersprungen, gesperrt).
pub fn set_status(
    conn: &Connection,
    prompt_id: &str,
    prompt_version: &str,
    url_ids: &[i64],
    status: &str,
) -> Result<(), StoreError> {
    if url_ids.is_empty() {
        return Ok(());
    }
    savepoint(conn, || {
        for url_id in url_ids {
            write(
                conn,
                &PromptResult {
                    url_id: *url_id,
                    prompt_id: prompt_id.into(),
                    prompt_version: prompt_version.into(),
                    result: None,
                    status: status.into(),
                    model: None,
                    request_id: None,
                },
            )?;
        }
        mark_changed(conn, url_ids)
    })
}

/// Legt für Seiten ohne Zeile einen offenen Eintrag an; Kennungen, die keine Seiten im Geltungsbereich sind, bleiben ohne.
pub fn mark_open(
    conn: &Connection,
    prompt_id: &str,
    prompt_version: &str,
    url_ids: &[i64],
) -> Result<(), StoreError> {
    let mut missing = Vec::new();
    for id in url_ids {
        if in_scope(conn, *id)? == Some(true)
            && get(conn, *id, prompt_id, prompt_version)?.is_none()
        {
            missing.push(*id);
        }
    }
    set_status(conn, prompt_id, prompt_version, &missing, PENDING)
}

pub fn get(
    conn: &Connection,
    url_id: i64,
    prompt_id: &str,
    prompt_version: &str,
) -> Result<Option<PromptResult>, StoreError> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM ai_prompt_results WHERE url_id = ?1 AND prompt_id = ?2 AND prompt_version = ?3"
    ))?;
    let mut rows = stmt.query_map(params![url_id, prompt_id, prompt_version], row)?;
    Ok(rows.next().transpose()?)
}

/// Alle Ergebnisse eines Prompts, nach URL.
pub fn list(
    conn: &Connection,
    prompt_id: &str,
    prompt_version: &str,
) -> Result<Vec<PromptResult>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM ai_prompt_results WHERE prompt_id = ?1 AND prompt_version = ?2 ORDER BY url_id"
    ))?;
    let rows = stmt.query_map(params![prompt_id, prompt_version], row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Zahl der Einträge je Status.
pub fn status_counts(
    conn: &Connection,
    prompt_id: &str,
    prompt_version: &str,
) -> Result<BTreeMap<String, u64>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT status, COUNT(*) FROM ai_prompt_results WHERE prompt_id = ?1 AND prompt_version = ?2 GROUP BY status",
    )?;
    let rows = stmt.query_map(params![prompt_id, prompt_version], |r| {
        Ok((r.get(0)?, u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

const SCOPE: &str = "is_internal = 1 AND content_class = 'HTML' AND status_code = 200";

/// Seiten, für die Prompts laufen (INTEG-162): interne HTML-URLs mit Status 200, unabhängig von der Indexierbarkeit.
pub fn page_ids(conn: &Connection) -> Result<Vec<i64>, StoreError> {
    let mut stmt = conn.prepare(&format!("SELECT id FROM urls WHERE {SCOPE} ORDER BY id"))?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Gehört die URL zu [`page_ids`]? `None`, solange der Crawl ihre Antwort noch nicht geschrieben hat.
pub fn in_scope(conn: &Connection, url_id: i64) -> Result<Option<bool>, StoreError> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {SCOPE} FROM urls WHERE id = ?1 AND status_code IS NOT NULL"
    ))?;
    let mut rows = stmt.query_map([url_id], |r| r.get(0))?;
    Ok(rows.next().transpose()?)
}

/// Text-Hash → (URL, Dimension).
pub type TextIndex = BTreeMap<String, (i64, u32)>;

/// Vorhandene Vektoren eines Prompt-Stands auf einem Modell. Gleicher Text braucht keine neue
/// Anfrage (08 AI-008).
pub fn vectors_by_text(
    conn: &Connection,
    prompt_id: &str,
    prompt_version: &str,
    provider: &str,
    model: &str,
) -> Result<TextIndex, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT input_hash, url_id, dimensions FROM ai_embeddings \
         WHERE prompt_id = ?1 AND prompt_version = ?2 AND provider = ?3 AND model = ?4",
    )?;
    let rows = stmt.query_map(params![prompt_id, prompt_version, provider, model], |r| {
        Ok((r.get(0)?, (r.get(1)?, r.get(2)?)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Gespeicherter Vektor genau dieser Herkunft.
pub fn vector(
    conn: &Connection,
    source: &EmbeddingSource,
    url_id: i64,
) -> Result<Option<Vec<f32>>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT vector FROM ai_embeddings WHERE url_id = ?1 AND prompt_id = ?2 AND prompt_version = ?3 \
         AND provider = ?4 AND model = ?5 AND dimensions = ?6",
    )?;
    let mut rows = stmt.query(params![
        url_id,
        source.prompt_id,
        source.prompt_version,
        source.provider,
        source.model,
        source.dimensions
    ])?;
    let Some(r) = rows.next()? else {
        return Ok(None);
    };
    let bytes: Vec<u8> = r.get(0)?;
    let mut out = Vec::new();
    Ok(embeddings::decode_into(&bytes, source.dimensions, &mut out).then_some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{migrate, MIGRATIONS};

    fn db() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        db.pragma_update(None, "foreign_keys", true).unwrap();
        migrate(&mut db, 0, MIGRATIONS).unwrap();
        for (id, internal, class, status) in [
            (1, 1, "HTML", Some(200)),
            (2, 1, "HTML", Some(404)),
            (3, 0, "HTML", Some(200)),
            (4, 1, "Image", Some(200)),
            (5, 1, "Unknown", None),
        ] {
            db.execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,content_class,status_code) \
                 VALUES(?1,'https://a.test/' || ?1,'https://a.test/' || ?1,'https://a.test',?2,'Done','Seed',0,16,?3,?4)",
                params![id, internal, class, status],
            )
            .unwrap();
        }
        db
    }

    fn result(url_id: i64, status: &str) -> PromptResult {
        PromptResult {
            url_id,
            prompt_id: "p".into(),
            prompt_version: "v".into(),
            result: Some(json!("Zeile 1\nZeile 2")),
            status: status.into(),
            model: Some("m".into()),
            request_id: None,
        }
    }

    // spec: INTEG-162
    #[test]
    fn only_internal_html_pages_with_status_200_are_in_scope() {
        let db = db();
        assert_eq!(page_ids(&db).unwrap(), [1]);
        assert_eq!(in_scope(&db, 1).unwrap(), Some(true));
        assert_eq!(in_scope(&db, 2).unwrap(), Some(false));
        assert_eq!(in_scope(&db, 5).unwrap(), None);
        mark_open(&db, "p", "v", &[1, 2, 5]).unwrap();
        assert_eq!(
            status_counts(&db, "p", "v").unwrap(),
            [("Pending".to_string(), 1)].into()
        );
    }

    // spec: AI-020
    #[test]
    fn a_commit_writes_everything_or_nothing() {
        let db = db();
        let source = EmbeddingSource {
            prompt_id: "p".into(),
            prompt_version: "v".into(),
            provider: "openai".into(),
            model: "m".into(),
            dimensions: 2,
        };
        let commit_with = |vector: Vec<f32>| {
            commit(
                &db,
                &PromptCommit {
                    vectors: Some((source.clone(), vec![(1, "h".into(), vector)])),
                    results: vec![result(1, "Success")],
                    ..Default::default()
                },
            )
        };
        assert!(commit_with(vec![1.0]).is_err());
        assert!(list(&db, "p", "v").unwrap().is_empty());
        commit_with(vec![1.0, 0.0]).unwrap();
        assert_eq!(list(&db, "p", "v").unwrap(), [result(1, "Success")]);
        assert_eq!(vector(&db, &source, 1).unwrap(), Some(vec![1.0, 0.0]));
        assert_eq!(
            vectors_by_text(&db, "p", "v", "openai", "m").unwrap()["h"],
            (1, 2)
        );
        // Ein offener Eintrag überschreibt ein vorhandenes Ergebnis nicht.
        mark_open(&db, "p", "v", &[1]).unwrap();
        assert_eq!(get(&db, 1, "p", "v").unwrap().unwrap().status, "Success");
    }

    // spec: INTEG-162
    #[test]
    fn the_version_follows_what_determines_the_result() {
        let def = |patch: Value| {
            let mut p = json!({"id": "p", "provider": "openai", "category": "chat", "model": "m", "prompt": "Text"});
            for (k, v) in patch.as_object().unwrap() {
                p[k] = v.clone();
            }
            version_of(&serde_json::from_value(p).unwrap())
        };
        let base = def(json!({}));
        assert_eq!(base.len(), 12);
        for same in [
            json!({"name": "N"}),
            json!({"enabled": false}),
            json!({"maxContentChars": 5000}),
        ] {
            assert_eq!(def(same), base);
        }
        for other in [
            json!({"prompt": "Text 2"}),
            json!({"model": "m2"}),
            json!({"systemPrompt": "S"}),
            json!({"input": {"type": "pageText"}}),
            json!({"limitContent": false}),
            json!({"parameters": [{"name": "temperature", "value": 0.2}]}),
        ] {
            assert_ne!(def(other.clone()), base, "{other}");
        }
    }
}

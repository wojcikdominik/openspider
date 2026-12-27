//! Linkvorschläge gegen lokale Anbieter (08 AI-091): Reparaturrunde, Cache und Bestätigung. Den ganzen Weg vom Crawl bis zum
//! Export prüft `crates/os-app/tests/ai_link_suggestions.rs`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "run_support.rs"]
mod rs;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use os_ai::decisions::exec::RunEnd;
use os_ai::run::RunEnv;
use os_ai::tasks::links::run::{run, LinksError, LinksJob, LinksOutcome, SearchHooks};
use os_ai::tasks::links::LinkSettings;
use os_model::budget::MicroUsd;
use os_store::ai::embeddings::{put, EmbeddingSource, NewEmbedding};
use os_store::ai::link_suggestions::{all, Suggestion, STATUS_NO_VALID, STATUS_VALID};
use os_store::ai::questions;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SENTENCE: &str = "Wer im Frühling zeltet, braucht ein dichtes Zelt.";

/// Beantwortet Anfragen der Reihe nach mit `answers` und merkt sich ihre Inhalte.
struct Scripted {
    url: String,
    seen: Arc<Mutex<Vec<Value>>>,
}

impl Scripted {
    async fn start(answers: Vec<Value>) -> Self {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let url = format!("http://{}/openai/v1", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            for answer in answers {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut raw = Vec::new();
                let body = loop {
                    let mut part = [0; 4096];
                    let n = socket.read(&mut part).await.unwrap();
                    assert!(n > 0, "Anfrage unvollständig");
                    raw.extend_from_slice(&part[..n]);
                    let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&raw[..end]).to_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .unwrap()
                        .trim()
                        .parse()
                        .unwrap();
                    if raw.len() >= end + 4 + length {
                        break serde_json::from_slice(&raw[end + 4..]).unwrap();
                    }
                };
                log.lock().unwrap().push(body);
                let reply = json!({
                    "id": "resp_1", "object": "response", "status": "completed", "model": "gpt-6-luna",
                    "output": [{"type": "message", "role": "assistant", "status": "completed",
                        "content": [{"type": "output_text", "text": answer.to_string(), "annotations": []}]}],
                    "usage": {"input_tokens": 100, "output_tokens": 20, "total_tokens": 120},
                })
                .to_string();
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    reply.len()
                );
                socket.write_all(head.as_bytes()).await.unwrap();
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        Self { url, seen }
    }

    fn seen(&self) -> Vec<Value> {
        self.seen.lock().unwrap().clone()
    }
}

fn answer(sentence: &str, anchor: &str) -> Value {
    json!({"sentence": sentence, "anchor": anchor, "fit": 0.8, "abstain": false})
}

/// Zwei Seiten mit gleichen Vektoren; nur Seite 2 ist als Ziel schwach genug.
struct Bench {
    _dir: rs::TempDir,
    path: PathBuf,
    _mock: rs::Mock,
    env: RunEnv,
}

async fn bench(url: &str, threshold: MicroUsd) -> Bench {
    let dir = rs::tmp("links");
    let mut pages = rs::site_pages("site");
    pages.truncate(2);
    let path = rs::crawl_file(&dir.0, &pages);
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    file.conn()
        .execute_batch(
            "UPDATE urls SET in_tables = 1, content_class = 'HTML', status_code = 200, indexability = 'Indexable', \
               state = 'done', title_1 = 'Zelte ' || id;
             INSERT INTO url_counters(url_id, unique_inlinks) VALUES (1, 9), (2, 1) \
               ON CONFLICT(url_id) DO UPDATE SET unique_inlinks = excluded.unique_inlinks;",
        )
        .unwrap();
    let rows = [1, 2].map(|url_id| NewEmbedding {
        url_id,
        input_hash: "h",
        vector: &[1.0, 0.0],
    });
    put(file.conn(), &source(), &rows).unwrap();
    drop(file);
    let mock = rs::Mock::start().await;
    let mut env = rs::env(&mock, &["openai"], threshold);
    env.providers.base_urls.insert("openai".into(), url.into());
    for m in &mut env.provider_states.get_mut("openai").unwrap().models {
        m.model.endpoint = "responses".into();
        m.model.capabilities.text = true;
        m.model.capabilities.structured_output = true;
    }
    Bench {
        _dir: dir,
        path,
        _mock: mock,
        env,
    }
}

fn source() -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: "page".into(),
        prompt_version: "1".into(),
        provider: "openai".into(),
        model: "text-embedding-3-small".into(),
        dimensions: 2,
    }
}

impl Bench {
    fn job(&self) -> LinksJob {
        let mut pages = rs::site_pages("site");
        for p in &mut pages {
            p.page_text = Some(format!("Zelten\n{SENTENCE} Mehr dazu hier klicken."));
        }
        LinksJob {
            crawl_path: self.path.clone(),
            config: rs::config(&[], 1_000_000),
            settings: LinkSettings::default(),
            loader: Arc::new(move |_: &Path| Ok(pages.clone())),
            linked_text: Arc::new(|_: &Path, _| Ok(None)),
            search: SearchHooks::default(),
            vectors: Some(Arc::new(|_: &_, _: &_| Ok(Some(source())))),
            confirmed: false,
            retry_refusals: false,
        }
    }
    async fn run(&self) -> LinksOutcome {
        run(&self.env, &self.job()).await.unwrap()
    }
    fn file(&self) -> CrawlFile {
        CrawlFile::open(&self.path, OpenMode::ReadOnly).unwrap()
    }
    fn row(&self) -> Suggestion {
        let rows = all(self.file().conn()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].source, rows[0].target), (1, 2));
        rows[0].clone()
    }
}

// spec: AI-091, AI-015, AI-031
// Unzulässiger Satz → Reparaturrunde mit dem Verstoß → gültiger Vorschlag; erneuter Lauf ohne Anfrage; die Vorlage liegt
// genau einmal und ohne eingesetzte Werte in der Datei.
#[tokio::test]
async fn an_invalid_sentence_is_repaired_once_and_the_second_run_sends_nothing() {
    let server = Scripted::start(vec![
        answer("Diesen Satz gibt es nicht.", "Satz"),
        answer(SENTENCE, "dichtes Zelt"),
    ])
    .await;
    let b = bench(&server.url, rs::NO_CONFIRMATION).await;
    let first = b.run().await;
    assert_eq!(
        (&first.end, first.requests, first.pairs),
        (&RunEnd::Completed, 2, 1),
        "{first:?} {:?}",
        b.row()
    );
    let row = b.row();
    assert_eq!(row.status, STATUS_VALID);
    assert_eq!(row.anchor.as_deref(), Some("dichtes Zelt"));
    assert_eq!(row.details.sentence.as_deref(), Some(SENTENCE));
    let seen = server.seen();
    let text = |i: usize, key: &str| seen[i][key].to_string();
    assert!(!text(0, "instructions").contains("rejected"));
    assert!(text(1, "instructions").contains("the sentence does not appear in the source text"));
    // Texte der Website stehen in der Eingabe, nie in der Anweisung (AI-070).
    assert!(text(0, "input").contains("Title: Zelte 2") && text(0, "input").contains(SENTENCE));
    assert!(!text(0, "instructions").contains("Zelte 2"));

    let again = b.run().await;
    assert_eq!((again.end, again.requests), (RunEnd::Completed, 0));
    assert_eq!(b.row().anchor.as_deref(), Some("dichtes Zelt"));
    let file = b.file();
    assert_eq!(
        questions::count_versions(file.conn(), "link-anchor").unwrap(),
        1
    );
    let stored = questions::list(file.conn()).unwrap();
    let stored = stored.iter().find(|q| q.id == "link-anchor").unwrap();
    assert!(stored.definition_json.contains("{target_title}"));
    assert!(!stored.definition_json.contains("Zelte 2"));
}

// spec: AI-091, TECH-136
#[tokio::test]
async fn a_generic_anchor_is_rejected_and_two_failures_leave_no_suggestion() {
    let generic = answer("Mehr dazu hier klicken.", "hier klicken");
    let server = Scripted::start(vec![generic.clone(), generic]).await;
    let b = bench(&server.url, rs::NO_CONFIRMATION).await;
    assert_eq!(b.run().await.requests, 2);
    let row = b.row();
    assert_eq!(row.status, STATUS_NO_VALID);
    assert_eq!(row.anchor, None);
    assert_eq!(row.details.violations, ["anchor_not_descriptive"]);
}

// spec: AI-091
// Nur der Link im gewählten Satz sperrt den Anker: Die erste Antwort nimmt den verlinkten, die zweite den freien Satz.
#[tokio::test]
async fn the_same_words_linked_in_another_sentence_stay_usable() {
    let (first, second) = ("Ein dichtes Zelt schützt.", "Kauf ein dichtes Zelt.");
    let text = format!("{first} {second}");
    let server = Scripted::start(vec![
        answer(first, "dichtes Zelt"),
        answer(second, "dichtes Zelt"),
    ])
    .await;
    let b = bench(&server.url, rs::NO_CONFIRMATION).await;
    let mut job = b.job();
    let mut pages = rs::site_pages("site");
    for p in &mut pages {
        p.page_text = Some(text.clone());
    }
    job.loader = Arc::new(move |_: &Path| Ok(pages.clone()));
    let at = text.find("dichtes Zelt").unwrap();
    job.linked_text = Arc::new(move |_: &Path, _| {
        Ok(Some((
            text.clone(),
            std::iter::once(at..at + "dichtes Zelt".len()).collect(),
        )))
    });
    assert_eq!(run(&b.env, &job).await.unwrap().requests, 2);
    let row = b.row();
    assert_eq!(row.status, STATUS_VALID);
    assert_eq!(row.details.sentence.as_deref(), Some(second));
}

// spec: AI-091
#[tokio::test]
async fn a_fit_outside_zero_to_one_ends_as_invalid_output() {
    let mut wrong = answer(SENTENCE, "dichtes Zelt");
    wrong["fit"] = json!(80);
    let server = Scripted::start(vec![wrong.clone(), wrong]).await;
    let b = bench(&server.url, rs::NO_CONFIRMATION).await;
    assert_eq!(b.run().await.requests, 2);
    let row = b.row();
    assert_eq!(
        row.status,
        os_model::ai::AiStatus::InvalidOutput.to_string()
    );
    assert_eq!((row.anchor, row.details.fit), (None, None));
}

// spec: AI-091, AI-015, AI-018
// Nach dem Widerruf der Einwilligung geht nichts hinaus. Der fertige Vorschlag bleibt, ob seine Antwort im Cache steht oder nicht;
// passt er nicht mehr zum Text der Quelle, gilt der Status des Laufs.
#[tokio::test]
async fn a_finished_suggestion_survives_a_run_without_consent() {
    let server = Scripted::start(vec![answer(SENTENCE, "dichtes Zelt")]).await;
    let mut b = bench(&server.url, rs::NO_CONFIRMATION).await;
    b.run().await;
    let finished = b.row();
    assert_eq!(finished.status, STATUS_VALID);

    b.env.consent = os_ai::policy::ConsentGate::dialog(Default::default());
    let same = |row: Suggestion| {
        assert_eq!(row.status, STATUS_VALID);
        assert_eq!(
            (row.anchor, row.details),
            (finished.anchor.clone(), finished.details.clone())
        );
    };
    b.run().await;
    same(b.row());

    let with_text = |text: &str| {
        let mut job = b.job();
        let mut pages = rs::site_pages("site");
        for p in &mut pages {
            p.page_text = Some(text.to_string());
        }
        job.loader = Arc::new(move |_: &Path| Ok(pages.clone()));
        job
    };
    // Anderer Text, also kein Treffer im Cache; der Satz steht noch darin.
    let job = with_text(&format!("Neu. {SENTENCE}"));
    run(&b.env, &job).await.unwrap();
    same(b.row());

    let job = with_text("Der Satz ist weg.");
    run(&b.env, &job).await.unwrap();
    assert_eq!(b.row().status, "Pending (consent)");
    assert_eq!(server.seen().len(), 1);
}

// spec: AI-090, AI-012
#[tokio::test]
async fn nothing_is_sent_without_embeddings_or_before_the_confirmation() {
    let server = Scripted::start(Vec::new()).await;
    let b = bench(&server.url, MicroUsd(0)).await;
    let mut job = b.job();
    job.vectors = None;
    assert_eq!(run(&b.env, &job).await, Err(LinksError::NoEmbeddings));
    let outcome = b.run().await;
    assert_eq!(
        (outcome.end, outcome.requests),
        (RunEnd::NeedsConfirmation, 0)
    );
    assert_eq!(b.row().status, "Pending (confirmation)");
    let mut job = b.job();
    job.settings.segment = Some("Shop".into());
    assert!(matches!(
        run(&b.env, &job).await,
        Err(LinksError::Settings(_))
    ));
    assert_eq!(server.seen().len(), 0);
}

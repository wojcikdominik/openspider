//! M4-N01 Teil 3, Auflage F3 (E26; OUT-229): Aufbewahrung direkt nach dem Ende einer Sitzung der KI-Warteschlange. Ist
//! die Zukunft von `AiQueueSession::end` fertig, hält die Sitzung die Crawl-Datei nicht mehr offen: Sie lässt sich
//! unmittelbar danach umbenennen und löschen (unter Windows schlägt beides fehl, solange ein Handle offen ist). Geprüft
//! für jedes Ende (ohne Stoppen, Pause, Stopp, Abbruch), mit automatischer Ausführung und mit reiner Speicherung der
//! KI-Eingaben.
#[path = "run_support.rs"]
mod rs;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use os_ai::run::{DecisionQueue, EnvFactory, RunEnv};
use os_model::ai::hook::{AiQueue, AiQueueEnd, AiQueueStart, InputSource, PageAiFields};
use os_model::CrawlConfig;
use rs::*;

fn queue(env: RunEnv) -> DecisionQueue {
    let factory: EnvFactory = Arc::new(move |_, _| Ok(env.clone()));
    DecisionQueue::new(factory)
}

fn parsed(mut pages: Vec<PageAiFields>) -> Vec<PageAiFields> {
    for p in &mut pages {
        p.source = InputSource::Parsed;
    }
    pages
}

/// Die Datei und ihre SQLite-Begleiter (`-wal`, `-shm`).
fn family(path: &Path) -> Vec<PathBuf> {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    ["", "-wal", "-shm"]
        .iter()
        .map(|suffix| path.with_file_name(format!("{name}{suffix}")))
        .collect()
}

/// Umbenennen (Datei samt Begleitern), danach Löschen des umbenannten Stands; jeder Schritt muss gelingen.
fn rename_then_delete(path: &Path) {
    let target = path.with_file_name("umbenannt.ospider");
    for (from, to) in family(path).into_iter().zip(family(&target)) {
        if from.exists() {
            std::fs::rename(&from, &to).unwrap_or_else(|e| {
                panic!("Umbenennen von {} fehlgeschlagen: {e}", from.display())
            });
        }
    }
    assert!(!path.exists());
    for f in family(&target) {
        if f.exists() {
            std::fs::remove_file(&f)
                .unwrap_or_else(|e| panic!("Löschen von {} fehlgeschlagen: {e}", f.display()));
        }
    }
    assert!(!target.exists());
}

/// Direktes Löschen der Datei samt Begleitern.
fn delete(path: &Path) {
    for f in family(path) {
        if f.exists() {
            std::fs::remove_file(&f)
                .unwrap_or_else(|e| panic!("Löschen von {} fehlgeschlagen: {e}", f.display()));
        }
    }
    assert!(!path.exists());
}

async fn session_then(end: AiQueueEnd, questions: bool, after: fn(&Path)) {
    let mock = Mock::start().await;
    let dir = tmp(&format!("n01c-retention-{end:?}-{questions}"));
    let pages = parsed(site_pages("site"));
    let path = crawl_file(&dir.0, &pages);
    let cfg = if questions {
        config(&[question_json("page-type")], 5_000_000)
    } else {
        CrawlConfig::default()
    };
    let session = queue(env(&mock, &["openai"], NO_CONFIRMATION))
        .begin(AiQueueStart {
            crawl_file: path.clone(),
            config: cfg,
            resumed: false,
            owner_kind: "app",
            existing: None,
        })
        .expect("Sitzung");
    for p in &pages {
        session.page(p.clone());
    }
    session.end(end).await;
    after(&path);
}

// spec: OUT-229
// spec: AI-020 [M4]
// Ende ohne Stoppen (Warteschlange leer gelaufen, 22 Requests) → Umbenennen und Löschen gelingen sofort.
#[tokio::test]
async fn crawl_file_can_be_renamed_and_deleted_right_after_drain() {
    session_then(AiQueueEnd::Drain, true, rename_then_delete).await;
    session_then(AiQueueEnd::Drain, true, delete).await;
}

// spec: OUT-229
// spec: AI-020 [M4]
// Pause, Stopp und Abbruch → Umbenennen und Löschen gelingen sofort nach dem Ende.
#[tokio::test]
async fn crawl_file_can_be_renamed_and_deleted_right_after_pause_stop_and_abort() {
    for end in [AiQueueEnd::Paused, AiQueueEnd::Stopped, AiQueueEnd::Abort] {
        session_then(end, true, rename_then_delete).await;
        session_then(end, true, delete).await;
    }
}

// spec: OUT-229
// spec: AI-032 [M4]
// Nur Speicherung der KI-Eingaben (keine aktiven Fragen) → ebenso.
#[tokio::test]
async fn crawl_file_can_be_renamed_and_deleted_after_storing_inputs_only() {
    session_then(AiQueueEnd::Drain, false, rename_then_delete).await;
    session_then(AiQueueEnd::Drain, false, delete).await;
}

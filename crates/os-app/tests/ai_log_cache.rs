//! M4-U02: Cache-Oberfläche nach 08 AI-015 (Nachtrag 28.11.2026) in der Service-Schicht: Cache-Statistik im KI-Protokoll
//! (Treffer, Einträge, Größe), „KI-Cache aus anderer Crawl-Datei übernehmen…“ (`ai.cacheImport`) und „Cache für
//! Aufgabe/Frage leeren“ (`ai.cacheClear`), gesperrt bei fremdem Writer und unterbrochenem Crawl (08 AI-020).
//! Die Option „Cache verwenden“ ist nicht Teil dieses Pakets (Nachzügler, Entscheidung des Orchestrators 01.12.2026).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_log_support.rs"]
mod support;

use os_app::{App, ErrorCode};
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

async fn stats(app: &App) -> Value {
    call(app, "ai.costLog", Value::Null)
        .await
        .expect("ai.costLog")["cache"]
        .clone()
}

fn entries(path: &std::path::Path) -> u64 {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    os_store::ai::cache::stats(f.conn()).unwrap().entries
}

// spec: AI-015 [M4]
// Cache-Statistik im KI-Protokoll: Treffer (Protokollzeilen mit `Cache Hit`), Einträge, davon Refusals, Größe > 0 und die
// IDs für „Cache für Aufgabe/Frage leeren“ mit ihrer Zahl an Einträgen.
#[tokio::test]
async fn cache_statistics_are_part_of_the_log_view() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "log.ospider", "mixed", true);
    let app = app(&dir.path().join("home"), true);
    open_in(&app, &path);
    let s = stats(&app).await;
    assert_eq!(s["hits"], json!(1));
    assert_eq!(s["entries"], json!(5));
    assert_eq!(s["refusals"], json!(1));
    assert!(s["sizeBytes"].as_u64().unwrap() > 0);
    assert_eq!(
        s["definitions"],
        json!([{"id": "t-page-type", "entries": 3}, {"id": "title", "entries": 2}])
    );
    // Ohne Cache: alles 0.
    let empty = crawl(dir.path(), "empty.ospider", "three", false);
    open_in(&app, &empty);
    let s = stats(&app).await;
    assert_eq!(
        (
            s["hits"].clone(),
            s["entries"].clone(),
            s["sizeBytes"].clone()
        ),
        (json!(0), json!(0), json!(0))
    );
}

// spec: AI-015 [M4]
// „Cache für Aufgabe/Frage leeren“: entfernt alle Einträge der ID (alle Versionen), die übrigen bleiben; die Statistik
// folgt sofort. Ohne ID → Eingabefehler.
#[tokio::test]
async fn clearing_removes_only_the_entries_of_one_question() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "log.ospider", "mixed", true);
    let app = app(&dir.path().join("home"), true);
    open_in(&app, &path);
    let r = call(
        &app,
        "ai.cacheClear",
        json!({"definitionId": "t-page-type"}),
    )
    .await
    .unwrap();
    assert_eq!(r, json!({"removed": 3}));
    let s = stats(&app).await;
    assert_eq!(s["entries"], json!(2));
    assert_eq!(s["definitions"], json!([{"id": "title", "entries": 2}]));
    // Das Protokoll bleibt unverändert (Leeren betrifft nur den Cache).
    let v = call(&app, "ai.costLog", Value::Null).await.unwrap();
    assert_eq!(v["rows"].as_array().unwrap().len(), 6);
    let again = call(
        &app,
        "ai.cacheClear",
        json!({"definitionId": "t-page-type"}),
    )
    .await
    .unwrap();
    assert_eq!(again, json!({"removed": 0}));
    let err = call(&app, "ai.cacheClear", json!({"definitionId": ""}))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}

// spec: AI-015 [M4]
// „KI-Cache aus anderer Crawl-Datei übernehmen…“: übernimmt fehlende Schlüssel, vorhandene bleiben; die übernommene Datei
// wird nur gelesen und bleibt byte-identisch.
#[tokio::test]
async fn importing_reads_the_other_file_only_and_adds_missing_keys() {
    let dir = tempfile::tempdir().unwrap();
    let source = crawl(dir.path(), "previous.ospider", "three", true);
    let target = crawl(dir.path(), "log.ospider", "mixed", false);
    let app = app(&dir.path().join("home"), true);
    open_in(&app, &target);
    let before = std::fs::read(&source).unwrap();
    let r = call(&app, "ai.cacheImport", json!({"path": source}))
        .await
        .unwrap();
    assert_eq!(r, json!({"read": 5, "imported": 5, "keptExisting": 0}));
    assert_eq!(
        std::fs::read(&source).unwrap(),
        before,
        "Quelle byte-identisch"
    );
    for ext in ["-wal", "-shm", "-journal"] {
        assert!(
            !std::path::Path::new(&format!("{}{ext}", source.display())).exists(),
            "keine Begleitdatei {ext} an der Quelle"
        );
    }
    assert_eq!(stats(&app).await["entries"], json!(5));
    let again = call(&app, "ai.cacheImport", json!({"path": source}))
        .await
        .unwrap();
    assert_eq!(again, json!({"read": 5, "imported": 0, "keptExisting": 5}));
    assert_eq!(std::fs::read(&source).unwrap(), before);
}

// spec: AI-015 [M4]
// Übernehmen weist sauber ab: keine Crawl-Datei (`err-not-a-crawl-file`), neuere Schemaversion (`err-crawl-newer-version`),
// fehlende Datei, leerer Pfad und die geöffnete Datei selbst; die Zieldatei bleibt dabei unverändert.
#[tokio::test]
async fn importing_rejects_foreign_newer_missing_and_own_files() {
    let dir = tempfile::tempdir().unwrap();
    let target = crawl(dir.path(), "log.ospider", "mixed", true);
    let app = app(&dir.path().join("home"), true);
    open_in(&app, &target);

    let text = dir.path().join("notes.ospider");
    std::fs::write(&text, "keine Crawl-Datei\n".repeat(20)).unwrap();
    let err = call(&app, "ai.cacheImport", json!({"path": text}))
        .await
        .unwrap_err();
    assert_eq!(err.message_key, "err-not-a-crawl-file", "{err:?}");

    let newer = crawl(dir.path(), "newer.ospider", "three", true);
    {
        let conn = rusqlite::Connection::open(&newer).unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
    }
    let newer_bytes = std::fs::read(&newer).unwrap();
    let err = call(&app, "ai.cacheImport", json!({"path": newer}))
        .await
        .unwrap_err();
    assert_eq!(err.message_key, "err-crawl-newer-version", "{err:?}");
    assert_eq!(std::fs::read(&newer).unwrap(), newer_bytes);

    let missing = dir.path().join("missing.ospider");
    let err = call(&app, "ai.cacheImport", json!({"path": missing}))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound, "{err:?}");

    let err = call(&app, "ai.cacheImport", json!({"path": ""}))
        .await
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);

    let err = call(&app, "ai.cacheImport", json!({"path": target}))
        .await
        .unwrap_err();
    assert_eq!(err.message_key, "err-ai-cache-same-file");

    assert_eq!(entries(&target), 5, "Ziel unverändert");
}

// spec: AI-015 [M4]
// spec: AI-020 [M4]
// Fremder Writer (`cli` bzw. `mcp-stdio` mit aktuellem Heartbeat): Leeren und Übernehmen sind gesperrt (`busy`,
// „gestartet von … (PID …)“), die Datei bleibt byte-gleich; die Ansicht selbst bleibt lesbar.
#[tokio::test]
async fn foreign_writer_locks_clear_and_import() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "log.ospider", "mixed", true);
    let source = crawl(dir.path(), "previous.ospider", "three", true);
    let app = app(&dir.path().join("home"), true);
    for kind in ["cli", "mcp-stdio"] {
        set_meta(
            &path,
            &[
                ("owner_kind", kind.into()),
                ("owner_pid", "424242".into()),
                ("heartbeat_at", iso(0)),
            ],
        );
        open_in(&app, &path);
        let before = std::fs::read(&path).unwrap();
        for (name, args) in [
            ("ai.cacheClear", json!({"definitionId": "t-page-type"})),
            ("ai.cacheImport", json!({"path": source})),
        ] {
            let err = call(&app, name, args).await.unwrap_err();
            assert_eq!(err.code, ErrorCode::Busy, "{name}");
            assert_eq!(err.message_key, "err-ai-run-foreign", "{name}");
            assert_eq!(err.args.get("kind"), Some(&json!(kind)));
            assert_eq!(err.args.get("pid"), Some(&json!("424242")));
        }
        assert_eq!(std::fs::read(&path).unwrap(), before, "byte-gleich");
        assert_eq!(stats(&app).await["entries"], json!(5));
    }
}

// spec: AI-015 [M4]
// spec: AI-020 [M4]
// Unterbrochener Crawl (gespeichert `Running`, Heartbeat 11 s alt): Leeren und Übernehmen mit „Crawl ist unterbrochen –
// zuerst fortsetzen oder stoppen“ abgewiesen (kein `busy`), Datei byte-gleich.
#[tokio::test]
async fn interrupted_crawl_locks_clear_and_import() {
    let dir = tempfile::tempdir().unwrap();
    let path = crawl(dir.path(), "log.ospider", "mixed", true);
    let source = crawl(dir.path(), "previous.ospider", "three", true);
    set_meta(
        &path,
        &[
            ("state", "Running".into()),
            ("owner_kind", "app".into()),
            ("owner_pid", "424242".into()),
            ("heartbeat_at", iso(-11_000)),
        ],
    );
    let app = app(&dir.path().join("home"), true);
    open_in(&app, &path);
    let before = std::fs::read(&path).unwrap();
    for (name, args) in [
        ("ai.cacheClear", json!({"definitionId": "t-page-type"})),
        ("ai.cacheImport", json!({"path": source})),
    ] {
        let err = call(&app, name, args).await.unwrap_err();
        assert_eq!(err.message_key, "err-ai-run-interrupted", "{name}");
        assert_ne!(err.code, ErrorCode::Busy);
        assert_eq!(
            err.args.get("en"),
            Some(&json!("Crawl was interrupted – resume or stop it first"))
        );
    }
    assert_eq!(std::fs::read(&path).unwrap(), before, "byte-gleich");
}

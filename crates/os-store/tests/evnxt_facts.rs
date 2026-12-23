//! Angaben für den Versand an evnxt aus Crawl-Dateien jeder Schemaversion (CLOUD-010).
mod store_common;

use std::path::{Path, PathBuf};

use os_store::registry::evnxt::{crawl_config, upload_facts};
use os_store::{CrawlFile, StorageProfile, StoreError};
use store_common::*;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/crawl-files")
        .join(name)
}

fn never(_: &str) -> bool {
    false
}

// spec: CLOUD-010
// spec: CLOUD-018
#[test]
fn older_files_are_read_without_migration_or_change() {
    let dir = tempfile::tempdir().unwrap();
    for (name, start, urls, links, source, incomplete) in [
        ("schema-v1.ospider", "https://site.test/", 42, 80, 0, true),
        (
            "schema-v6-html.ospider",
            "http://html.test/",
            3,
            4,
            591,
            false,
        ),
    ] {
        let path = dir.path().join(name);
        std::fs::copy(fixture(name), &path).unwrap();
        let before = std::fs::read(&path).unwrap();
        let facts = upload_facts(&path, &never).unwrap();
        assert_eq!(facts.start_url.as_deref(), Some(start));
        assert_eq!(
            (facts.urls_total, facts.links, facts.source_bytes),
            (urls, links, source),
            "{name}"
        );
        assert_eq!(facts.incomplete, incomplete, "{name}");
        assert_eq!((facts.final_url, facts.sensitive_urls), (None, 0));
        assert_eq!(facts.file_bytes, before.len() as u64);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        2,
        "keine Begleitdateien"
    );
}

// spec: CLOUD-010
#[test]
fn redirects_limits_and_sensitive_addresses_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ospider");
    let insert = |id: i64, url: &str, to: &str| {
        format!(
            "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length, redirect_url)
             VALUES ({id}, '{url}', '{url}', 'https://site.test', 1, 'done', 'link', 0, 9, '{to}');"
        )
    };
    let edit = |sql: &str| {
        let file = CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
        file.conn().execute_batch(sql).unwrap();
    };
    CrawlFile::create(&path, &init(1), StorageProfile::Balanced).unwrap();
    edit(
        &[
            insert(1, "https://site.test/", "https://site.test/b"),
            insert(2, "https://site.test/b", "https://ziel.example/"),
            insert(3, "https://site.test/c?token=x", ""),
            insert(4, "https://site.test/d?a=1", ""),
        ]
        .concat(),
    );
    edit("INSERT OR REPLACE INTO crawl_meta VALUES ('end_reason', 'queue_empty')");
    let facts = upload_facts(&path, &|url| url.contains("token=")).unwrap();
    assert_eq!(facts.final_url.as_deref(), Some("https://ziel.example/"));
    assert_eq!((facts.sensitive_urls, facts.urls_total), (1, 4));
    assert!(!facts.incomplete);

    edit("INSERT OR REPLACE INTO crawl_meta VALUES ('restricted', '1')");
    assert!(upload_facts(&path, &never).unwrap().incomplete);
    edit(
        "DELETE FROM crawl_meta WHERE key = 'restricted';
         INSERT OR REPLACE INTO crawl_meta VALUES ('end_reason', 'limit_reached');
         UPDATE urls SET redirect_url = 'https://site.test/' WHERE id = 2",
    );
    let facts = upload_facts(&path, &never).unwrap();
    assert!(facts.incomplete);
    assert_eq!(facts.final_url, None, "Schleife");
}

// spec: CLOUD-010
#[test]
fn an_unreadable_configuration_is_reported_without_its_text() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ospider");
    let file = CrawlFile::create(&path, &init(1), StorageProfile::Balanced).unwrap();
    file.conn()
        .execute_batch("UPDATE crawl_config SET osconfig = 'kennwort = geheim-4711'")
        .unwrap();
    drop(file);
    let e = upload_facts(&path, &never).unwrap_err();
    assert!(matches!(e, StoreError::MissingConfig));
    assert!(!format!("{e} {e:?}").contains("geheim"));
}

// spec: CLOUD-011
#[test]
fn the_embedded_configuration_is_read_from_every_schema_without_change() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["schema-v1.ospider", "schema-v6-html.ospider"] {
        let path = dir.path().join(name);
        std::fs::copy(fixture(name), &path).unwrap();
        let before = std::fs::read(&path).unwrap();
        crawl_config(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before, "{name}");
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);

    let path = dir.path().join("neu.ospider");
    let mut init = init(1);
    init.config.auth.profile_refs = vec!["kunde".into()];
    let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    assert_eq!(
        crawl_config(&path).unwrap().auth.profile_refs,
        ["kunde".to_string()]
    );
    file.conn()
        .execute_batch("UPDATE crawl_config SET osconfig = 'kennwort = geheim-4711'")
        .unwrap();
    drop(file);
    let e = crawl_config(&path).unwrap_err();
    assert!(matches!(e, StoreError::MissingConfig));
    assert!(!format!("{e} {e:?}").contains("geheim"));
}

// spec: CLOUD-010
#[test]
fn found_and_crawled_addresses_are_counted_like_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ospider");
    CrawlFile::create(&path, &init(1), StorageProfile::Balanced).unwrap();
    let file = CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
    // Zwei abgerufene, drei nur gefundene; eine abgerufene Hilfsdatei steht nicht in den Tabellen.
    for (id, state, in_tables) in [
        (1, "done", 1),
        (2, "done", 1),
        (3, "discovered", 1),
        (4, "discovered", 1),
        (5, "discovered", 1),
        (6, "done", 0),
    ] {
        file.conn()
            .execute_batch(&format!(
                "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length, in_tables)
                 VALUES ({id}, 'https://site.test/{id}', 'https://site.test/{id}', 'https://site.test', 1, '{state}', 'link', 0, 19, {in_tables});"
            ))
            .unwrap();
    }
    let manifest = |key: &str| -> u64 {
        file.conn()
            .query_row("SELECT value FROM q_manifest WHERE key = ?1", [key], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()
            .parse()
            .unwrap()
    };
    let shown = (manifest("urls_total"), manifest("urls_crawled"));
    drop(file);
    let facts = upload_facts(&path, &never).unwrap();
    assert_eq!((facts.urls_total, facts.urls_crawled), (5, 2));
    assert_eq!((facts.urls_total, facts.urls_crawled), shown);
}

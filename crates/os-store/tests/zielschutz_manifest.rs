//! Zielschutz im Manifest der Crawl-Datei (06 OUT-275, Klärung 8, Schema v8): `private_targets` und
//! `private_targets_exceptions` beim Anlegen, nach weiteren Läufen und in migrierten Dateien.

mod store_common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use os_store::meta::{RunProtection, PRIVATE_TARGETS_EXCEPTIONS_KEY, PRIVATE_TARGETS_KEY};
use os_store::{CrawlFile, OpenMode, StorageProfile};
use store_common::*;

fn manifest(path: &Path) -> BTreeMap<String, Option<String>> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    file.manifest().unwrap().into_iter().collect()
}

/// (`private_targets`, `private_targets_exceptions`) aus dem Manifest.
fn protection(path: &Path) -> (Option<String>, Option<String>) {
    let m = manifest(path);
    (
        m[PRIVATE_TARGETS_KEY].clone(),
        m[PRIVATE_TARGETS_EXCEPTIONS_KEY].clone(),
    )
}

fn pair(a: &str, b: &str) -> (Option<String>, Option<String>) {
    (Some(a.to_string()), Some(b.to_string()))
}

fn create(dir: &Path, name: &str, run: RunProtection) -> PathBuf {
    let path = dir.join(name);
    drop(
        CrawlFile::create_with_protection(&path, &init(3), StorageProfile::Balanced, run).unwrap(),
    );
    path
}

/// Wie die Engine zu Beginn eines weiteren Laufs: Werte zusammenführen und schreiben.
fn run(path: &Path, run: RunProtection) {
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    for (key, value) in file.protection_after_run(run).unwrap() {
        file.set_meta(&key, &value).unwrap();
    }
}

const ALLOW: RunProtection = RunProtection {
    block: false,
    exceptions: false,
};

// spec: OUT-275
#[test]
fn a_new_file_without_protection_says_allow_and_no_exceptions() {
    let dir = tempfile::tempdir().unwrap();
    let path = new_crawl(dir.path(), "plain.ospider", StorageProfile::Balanced);
    assert_eq!(protection(&path), pair("allow", "0"));
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert!(!file.started_protected().unwrap());
}

// spec: OUT-275
#[test]
fn the_first_run_is_stored_when_the_file_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let block = create(dir.path(), "b.ospider", RunProtection::block(false));
    assert_eq!(protection(&block), pair("block", "0"));
    assert!(CrawlFile::open(&block, OpenMode::ReadOnly)
        .unwrap()
        .started_protected()
        .unwrap());

    let listed = create(dir.path(), "l.ospider", RunProtection::block(true));
    assert_eq!(protection(&listed), pair("block", "1"));

    // Eine Positivliste ohne `block` bleibt ohne Wirkung (Klärung 14) und zählt nicht als Ausnahme.
    let allow_listed = create(
        dir.path(),
        "a.ospider",
        RunProtection {
            block: false,
            exceptions: true,
        },
    );
    assert_eq!(protection(&allow_listed), pair("allow", "0"));
}

// spec: OUT-275
#[test]
fn every_combination_of_two_runs_follows_the_rule_all_block_and_any_exceptions() {
    let runs = [
        ("allow", ALLOW),
        ("block", RunProtection::block(false)),
        ("block+liste", RunProtection::block(true)),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (i, (first_name, first)) in runs.iter().enumerate() {
        for (j, (second_name, second)) in runs.iter().enumerate() {
            let path = create(dir.path(), &format!("c{i}{j}.ospider"), *first);
            run(&path, *second);
            let block = first.block && second.block;
            let exceptions =
                (first.block && first.exceptions) || (second.block && second.exceptions);
            assert_eq!(
                protection(&path),
                pair(
                    if block { "block" } else { "allow" },
                    if exceptions { "1" } else { "0" }
                ),
                "{first_name} → {second_name}"
            );
        }
    }
}

// spec: OUT-275
#[test]
fn once_a_run_was_allow_the_crawl_stays_allow_and_exceptions_stay_set() {
    let dir = tempfile::tempdir().unwrap();
    let path = create(dir.path(), "seq.ospider", RunProtection::block(true));
    run(&path, ALLOW);
    assert_eq!(protection(&path), pair("allow", "1"));
    run(&path, RunProtection::block(false));
    assert_eq!(
        protection(&path),
        pair("allow", "1"),
        "allow bleibt, die Ausnahme auch"
    );
    let file = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    assert!(!file.started_protected().unwrap());
}

// spec: OUT-275
#[test]
fn the_merge_treats_missing_or_unknown_values_as_allow() {
    let block = RunProtection::block(false);
    let as_map = |pairs: [(String, String); 2]| pairs.into_iter().collect::<BTreeMap<_, _>>();
    let expect = |a: &str, b: &str| {
        BTreeMap::from([
            (PRIVATE_TARGETS_KEY.to_string(), a.to_string()),
            (PRIVATE_TARGETS_EXCEPTIONS_KEY.to_string(), b.to_string()),
        ])
    };
    assert_eq!(as_map(block.merged(None, None)), expect("allow", "0"));
    assert_eq!(
        as_map(block.merged(Some(""), Some(""))),
        expect("allow", "0")
    );
    assert_eq!(
        as_map(block.merged(Some("BLOCK"), None)),
        expect("allow", "0")
    );
    assert_eq!(
        as_map(block.merged(Some("block"), Some("0"))),
        expect("block", "0")
    );
    assert_eq!(
        as_map(block.merged(Some("block"), Some("1"))),
        expect("block", "1")
    );
    assert_eq!(
        as_map(RunProtection::block(true).merged(None, None)),
        expect("allow", "1")
    );
}

// spec: OUT-275
// spec: OUT-233
#[test]
fn a_file_migrated_from_schema_v7_has_unknown_protection_and_counts_as_allow() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v7.ospider");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/migrations/schema-v7/crawl.ospider"),
        &path,
    )
    .unwrap();
    drop(CrawlFile::open(&path, OpenMode::ReadWrite).unwrap());
    let m = manifest(&path);
    assert_eq!(
        m["schema_version"].as_deref(),
        Some(os_store::SCHEMA_VERSION.to_string().as_str())
    );
    assert_eq!(protection(&path), (None, None), "Migration setzt nichts");
    assert!(!CrawlFile::open(&path, OpenMode::ReadOnly)
        .unwrap()
        .started_protected()
        .unwrap());

    // Klärung 8: Der frühere Lauf gilt als `allow`; nach einem Lauf mit `block` steht `allow`.
    run(&path, RunProtection::block(true));
    assert_eq!(protection(&path), pair("allow", "1"));
}

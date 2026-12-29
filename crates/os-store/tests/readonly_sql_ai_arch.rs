//! Der SQL-Sandkasten ist einmal umgesetzt (08 AI-102, 10 AGENT-014): Autorisierer, Fortschritts-Handler und Heap-Limit
//! setzt nur `os-store`.
use std::path::Path;

fn scan(dir: &Path, hits: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            scan(&path, hits);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            for name in [
                "sqlite3_set_authorizer",
                "sqlite3_progress_handler",
                "sqlite3_hard_heap_limit64",
                "sqlite3_soft_heap_limit64",
                ".authorizer(",
                ".progress_handler(",
            ] {
                if text.contains(name) {
                    hits.push(format!("{}: {name}", path.display()));
                }
            }
        }
    }
}

// spec: AI-102 [M4]
// spec: AGENT-014 [M4]
#[test]
fn only_os_store_installs_the_sandbox() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut own = Vec::new();
    for entry in std::fs::read_dir(crates).unwrap() {
        let dir = entry.unwrap().path();
        let src = dir.join("src");
        if !src.is_dir() {
            continue;
        }
        let mut hits = Vec::new();
        scan(&src, &mut hits);
        if dir.ends_with("os-store") {
            // Ausnahme (Ja des Nutzers vom 28.12.2026): Das Vorauslesen für `links_target` liest über den
            // Fortschritts-Aufruf nur den Stand des eigenen Aufbaus ab; es führt kein fremdes SQL aus (PERF-003).
            hits.retain(|h| {
                !(h.contains("link_readahead.rs") && h.ends_with(": sqlite3_progress_handler"))
            });
            own = hits;
        } else {
            assert!(hits.is_empty(), "{hits:?}");
        }
    }
    assert_eq!(own.len(), 3, "{own:?}");
    assert!(own.iter().all(|h| h.contains("readonly_sql.rs")), "{own:?}");
}

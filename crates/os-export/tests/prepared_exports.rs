//! Vorbereitete Exporte und Reports (M4-R0a, docs/plan/M4.md 4.7.1): registriert mit Besitzer und Kopfzeile, auf keinem Weg
//! angeboten (05 UI-004, K4-106).

use std::collections::BTreeSet;
use std::path::Path;

use os_export::catalog::prepared::{built, BULK, REPORTS};
use os_export::catalog::{self, ExportKind, TableEntry, TableJob};
use os_export::reports::report_tables;
use os_export::types::TableWriter;
use os_export::{naming, ExportError};

// spec: TECH-320, ONPAGE-182, D4S-072
#[test]
fn every_prepared_entry_has_an_owner_a_header_and_a_unique_file_name() {
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for file in ["M4-packages.json", "M5-packages.json"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/plan")
            .join(file);
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        ids.extend(
            json.as_array()
                .unwrap()
                .iter()
                .map(|p| p["id"].as_str().unwrap().to_string()),
        );
    }
    assert_eq!((BULK.len(), REPORTS.len()), (2 + 4, 8));
    for e in BULK.iter().chain(REPORTS) {
        assert!(ids.contains(e.owner), "{}: Paket {}", e.name, e.owner);
        assert!(!e.header.is_empty(), "{}", e.name);
    }
    let offered: Vec<&str> = catalog::bulk_tables()
        .into_iter()
        .chain(report_tables())
        .map(|e| e.file_stem)
        .collect();
    let stems = offered
        .into_iter()
        .chain(BULK.iter().chain(REPORTS).map(|e| e.file_stem));
    assert!(naming::collisions(stems).is_empty());
    let keywords = BULK
        .iter()
        .find(|e| e.name == "DataForSEO:All Ranked Keywords")
        .unwrap();
    assert_eq!(
        keywords.file_name("csv"),
        "dataforseo_all_ranked_keywords.csv"
    );
}

// spec: UI-004 [M4], OUT-203
#[test]
fn no_catalog_lists_or_resolves_a_prepared_entry() {
    for (kind, entries) in [(ExportKind::Bulk, BULK), (ExportKind::Report, REPORTS)] {
        let listed = catalog::list(kind);
        for e in entries {
            assert!(!listed.iter().any(|n| n == e.name), "{}", e.name);
            for name in std::iter::once(&e.name).chain(e.aliases) {
                assert!(catalog::resolve(kind, name).is_err(), "{name}");
            }
        }
    }
    let listed = catalog::list(ExportKind::Tab);
    for (tab, filter, ..) in os_analyze::tabs::prepared::FILTERS {
        let name = format!("{tab}:{filter}");
        assert!(!listed.contains(&name), "{name}");
        assert!(catalog::resolve(ExportKind::Tab, &name).is_err(), "{name}");
    }
}

fn one_row(_: &TableJob<'_>, _: &mut dyn TableWriter) -> Result<u64, ExportError> {
    Ok(1)
}

static WITH_CONTENT: [TableEntry; 2] = [
    TableEntry {
        run: one_row,
        ..BULK_HEAD
    },
    BULK_HEAD,
];

const BULK_HEAD: TableEntry = TableEntry {
    name: "Social:All Social Images",
    aliases: &[],
    file_stem: "Social:All Social Images",
    header: &["Address"],
    header_fn: None,
    requires: &[],
    owner: "M4-R0a",
    run: catalog::stub_run,
};

// spec: UI-004 [M4]
#[test]
fn an_entry_that_writes_rows_is_offered() {
    let names: Vec<&str> = built(&WITH_CONTENT).map(|e| e.name).collect();
    assert_eq!(names, ["Social:All Social Images"]);
    assert_eq!(built(BULK).count() + built(REPORTS).count(), 0);
}

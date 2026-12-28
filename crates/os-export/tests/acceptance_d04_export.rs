//! Unabhängige Abnahme M4-D04 (os-export): Issues aus Antworten in den Issue-Exporten – 08 AI-041 („Einträge im Issues-Tab
//! und in Issue-Exporten; Spalte `Detection` = `AI` für diese Issues“), 06 OUT-025 (Spalten, „genau die Zeilen, die im
//! Issues-Panel angezeigt werden“) und OUT-063 (Ordner `issues/`).
//!
//! Erwartungen ausschließlich aus der Spec; Fixture: `tests/fixtures/ai/d04-acceptance/`.
// acceptance: independent

#[path = "../../../tests/fixtures/ai/d04-acceptance/answers.rs"]
mod answers;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use answers::*;
use os_analyze::issues::Issues;
use os_analyze::views::filter_counts;
use os_export::{export_bulk, save_report, Format};
use os_model::CrawlConfig;

const BULK: &str = "Issues:All Issues";
const PANEL: &str = "Sidebar:Issues";
const COLUMNS: [&str; 8] = [
    "Issue Name",
    "Issue Type",
    "Issue Priority",
    "URLs",
    "% of Total",
    "Description",
    "How To Fix",
    "Why It Matters",
];

struct Table {
    header: Vec<String>,
    rows: Vec<BTreeMap<String, String>>,
}

fn read(path: &Path) -> Table {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let mut records = reader.records().map(|r| {
        r.unwrap()
            .iter()
            .map(str::to_owned)
            .collect::<Vec<String>>()
    });
    let header = records.next().expect("Kopfzeile");
    let rows = records
        .map(|r| header.iter().cloned().zip(r).collect())
        .collect();
    Table { header, rows }
}

struct Out {
    _dir: tempfile::TempDir,
    files: Vec<PathBuf>,
    overview: Table,
    panel: Table,
    /// Issue-Liste derselben Datei: Name → (Anzahl, Kennzeichen).
    list: BTreeMap<String, (u64, bool)>,
}

fn export(cfg: &CrawlConfig, with_answers: bool) -> Out {
    let dir = tempfile::tempdir().unwrap();
    let f = create(dir.path(), "export.ospider", cfg.clone(), with_answers);
    let files: Vec<PathBuf> = export_bulk(&f, cfg, BULK, &dir.path().join("bulk"), Format::Csv)
        .unwrap()
        .into_iter()
        .map(|i| i.path)
        .collect();
    let overview = files
        .iter()
        .find(|p| p.file_name().unwrap() == "issues_overview.csv")
        .expect("issues_overview.csv");
    let report = save_report(&f, cfg, PANEL, &dir.path().join("panel"), Format::Csv).unwrap();
    let catalog = Issues::new(cfg);
    let list = catalog
        .from_counts(&filter_counts(&f, cfg).unwrap())
        .into_iter()
        .map(|r| {
            let ai = catalog.detection(&r.id).is_some();
            (format!("{}: {}", r.tab, r.filter), (r.count, ai))
        })
        .collect();
    Out {
        overview: read(overview),
        panel: read(&report.files[0].path),
        files,
        list,
        _dir: dir,
    }
}

// spec: AI-041 [M4]
// spec: OUT-025
// spec: OUT-063
// acceptance: independent
// Übersicht und Panel-Export enthalten jedes KI-Issue mit richtiger Anzahl, Typ, Priorität, Texten und `Detection = AI`; bei
// den übrigen Issues ist `Detection` leer. Die Spalten aus OUT-025 stehen unverändert vorn.
#[test]
fn exports_name_count_and_mark_ai_issues() {
    let out = export(&config(&ALL), true);
    for (what, table) in [("Übersicht", &out.overview), ("Panel", &out.panel)] {
        assert_eq!(
            table.header[..COLUMNS.len()],
            COLUMNS.map(String::from),
            "{what}"
        );
        assert!(
            table.header.iter().any(|h| h == "Detection"),
            "{what}: {:?}",
            table.header
        );
        for want in &EXPECTED {
            let rows: Vec<_> = table
                .rows
                .iter()
                .filter(|r| r["Issue Name"].ends_with(&format!(": {}", want.filter)))
                .collect();
            assert_eq!(rows.len(), 1, "{what}: {}", want.filter);
            let r = rows[0];
            assert_eq!(r["Issue Type"], want.issue_type, "{what}: {}", want.filter);
            assert_eq!(
                r["Issue Priority"], want.priority,
                "{what}: {}",
                want.filter
            );
            assert_eq!(
                r["URLs"],
                want.paths.len().to_string(),
                "{what}: {}",
                want.filter
            );
            assert_eq!(r["Detection"], "AI", "{what}: {}", want.filter);
            for c in ["Description", "How To Fix", "Why It Matters"] {
                assert!(!r[c].trim().is_empty(), "{what}: {} {c}", want.filter);
            }
        }
        // Genau die Zeilen der Issue-Liste, mit denselben Zählern und Kennzeichen.
        assert_eq!(table.rows.len(), out.list.len(), "{what}");
        let marked = table.rows.iter().filter(|r| r["Detection"] == "AI").count();
        let ai = out.list.values().filter(|v| v.1).count();
        assert_eq!(marked, ai, "{what}");
        assert_eq!(ai, EXPECTED.len() + 1, "sieben Issues und die eigene Frage");
        assert!(
            table
                .rows
                .iter()
                .all(|r| r["Detection"] == "AI" || r["Detection"].is_empty()),
            "{what}"
        );
        let title = table
            .rows
            .iter()
            .find(|r| r["Issue Name"] == "Page Titles: Missing")
            .expect("Issue ohne KI");
        assert_eq!(title["Detection"], "", "{what}");
    }
}

// spec: AI-041 [M4]
// spec: OUT-063
// acceptance: independent
// Die Datei je Issue enthält genau die Adressen des Zählers.
#[test]
fn the_file_of_an_ai_issue_lists_its_urls() {
    let out = export(&config(&ALL), true);
    for want in &EXPECTED {
        let mut hits = 0;
        for path in out
            .files
            .iter()
            .filter(|p| p.file_name().unwrap() != "issues_overview.csv")
        {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let slug: String = want
                .filter
                .to_lowercase()
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .collect();
            let plain: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
            // Endung statt `contains`: „low content quality“ steckt auch in „ymyl with low content quality“.
            let prefix = if want.filter == I_ALT {
                "warningimages".to_string()
            } else {
                format!("{}aidecisions", want.issue_type.to_lowercase())
            };
            if plain != format!("{prefix}{slug}csv") {
                continue;
            }
            hits += 1;
            let mut have: Vec<String> = read(path)
                .rows
                .iter()
                .map(|r| r["Address"].clone())
                .collect();
            have.sort();
            assert_eq!(have, addresses(want.paths), "{name}");
        }
        assert_eq!(hits, 1, "{}: {:?}", want.filter, out.files);
    }
}

// spec: AI-041 [M4]
// spec: UI-064 [M4]
// spec: OUT-025
// acceptance: independent
// Ohne KI-Antworten bleiben die bisherigen Exporte: gleiche Dateien, gleiche Zeilen und Werte der Spalten aus OUT-025, keine
// Zeile mit `Detection = AI` – ob Fragen aktiv sind oder nicht.
#[test]
fn without_answers_the_exports_stay_as_they_were() {
    let mut off = config(&[]);
    off.ai = CrawlConfig::default().ai;
    let base = export(&off, false);
    assert!(!base.overview.rows.is_empty());
    assert_eq!(base.overview.header, COLUMNS.map(String::from));
    assert_eq!(base.panel.header, COLUMNS.map(String::from));
    let names = |o: &Out| -> Vec<String> {
        o.files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    };
    let values = |t: &Table| -> Vec<Vec<String>> {
        t.rows
            .iter()
            .map(|r| COLUMNS.iter().map(|c| r[*c].clone()).collect())
            .collect()
    };
    let ai = export(&config(&ALL), false);
    assert_eq!(names(&ai), names(&base));
    for (have, want) in [(&ai.overview, &base.overview), (&ai.panel, &base.panel)] {
        assert_eq!(values(have), values(want));
        assert!(have
            .rows
            .iter()
            .all(|r| r.get("Detection").is_none_or(String::is_empty)));
    }
}

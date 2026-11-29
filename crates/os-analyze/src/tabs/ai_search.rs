//! Tab „AI Search“ (08 AI-121 … AI-126; 1.1-Etappe M4-S02b nach Klärung K4-77).
//!
//! * Grundmenge: die gecrawlten internen HTML-URLs ([`POPULATION`], wie AI-121, Nachtrag 25.11.2026).
//! * Spalten `Address`, `Status Code`, `Indexability` (08 AI-123, Nachtrag 29.11.2026; die Spalten aus AI-126 folgen
//!   mit Release 1.2).
//! * Umgesetzt sind die vier llms.txt-Filter aus AI-123 ([`LLMS_FILTERS`]): Befunde je Host an der Host-Zeile
//!   (`llms_txt::host_row`), gesetzt von der Prüfung „llms.txt prüfen“. Ohne Prüfung sind sie leer.
//! * STUB(M4-S01, M4-S02 1.2): die Filter aus AI-122, AI-125 und AI-126 bleiben Platzhalter.
use crate::ai_search::llms_txt::LLMS_FILTERS;
use crate::defs::{ColumnDef, ColumnKind, FilterDef, FilterKind, SortKey, TabDef};

/// Grundmenge des Tabs: gecrawlte interne HTML-URLs (Tabellenzeilen).
pub const POPULATION: &str = "u.is_internal = 1 AND u.in_tables = 1 AND u.content_class = 'HTML'";

/// Filter des Tabs in der Reihenfolge von `docs/plan/M4-filters.toml`.
const FILTERS: [&str; 14] = [
    "All",
    "Blocked For AI Search Bots",
    "Blocked For AI User Fetchers",
    "Blocked For AI Training Only",
    "AI Search Blocked But Training Allowed",
    "Missing llms.txt",
    "Invalid llms.txt",
    "llms.txt With Broken Links",
    "llms.txt Links To Non-Indexable",
    "Blocked For AI Crawlers By Server",
    "Low Content Without JavaScript",
    "Links Only Via JavaScript",
    "Headings Only Via JavaScript",
    "Structured Data Only Via JavaScript",
];

fn column(key: &'static str, sql: &'static str, kind: ColumnKind) -> ColumnDef {
    ColumnDef::new(key, sql, kind, true)
}

fn filter(id: &'static str) -> FilterDef {
    match LLMS_FILTERS.iter().find(|(f, ..)| *f == id).map(|f| f.2) {
        Some(predicate) => FilterDef {
            predicate,
            ..FilterDef::placeholder(id, FilterKind::Live, &[])
        },
        None => FilterDef::placeholder(id, FilterKind::Live, &[]),
    }
}

/// Definition des Tabs „AI Search“.
pub fn tab() -> TabDef {
    TabDef {
        id: "AI Search",
        population: POPULATION,
        columns: vec![
            column("Address", "u.address", ColumnKind::Url),
            column("Status Code", "u.status_code", ColumnKind::Int),
            column("Indexability", "u.indexability", ColumnKind::Text),
        ],
        filters: FILTERS.into_iter().map(filter).collect(),
        default_sort: vec![SortKey {
            column: "Address".to_string(),
            descending: false,
        }],
        params: |_| Vec::new(),
        hidden_population: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-123
    // Nachtrag 29.11.2026 (K4-77): Grundmenge, drei Spalten, die vier llms.txt-Filter mit ihrem Prädikat, die übrigen
    // Filter bleiben Platzhalter.
    #[test]
    fn llms_filters_are_real_and_the_rest_stay_placeholders() {
        let tab = tab();
        assert!(!tab.is_stub());
        assert_eq!(tab.population, POPULATION);
        let cols: Vec<&str> = tab.columns.iter().map(|c| c.key).collect();
        assert_eq!(cols, ["Address", "Status Code", "Indexability"]);
        for f in &tab.filters {
            match LLMS_FILTERS.iter().find(|(id, ..)| *id == f.id) {
                Some((_, flag, predicate)) => {
                    assert_eq!(f.predicate, *predicate);
                    assert!(f.predicate.contains(flag));
                    assert!(!f.is_stub());
                }
                None if f.id == "All" => assert_eq!(f.predicate, "1"),
                None => assert!(f.is_stub(), "{}", f.id),
            }
        }
        assert_eq!(tab.filters.iter().filter(|f| f.is_stub()).count(), 9);
    }
}

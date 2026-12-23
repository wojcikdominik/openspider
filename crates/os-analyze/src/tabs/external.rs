//! Tab „External“ (ONPAGE-025, ONPAGE-026).
//!
//! Grundmenge: alle externen URLs, die in den Tabellen erscheinen (`in_tables = 1`, K-40): über Hyperlinks
//! oder Ressourcen-Referenzen interner Seiten gefunden, nur geprüft (Statuscode), nie weiter gecrawlt. Ist
//! „Externe Links crawlen“ aus, aber „Speichern“ an, stehen die URLs ohne Statuscode in der Liste; die robots.txt
//! externer Hosts hat `in_tables = 0` und fehlt.
//!
//! Paritätsspalten in der Reihenfolge der Spec; `Response Time`, `Redirect URL` und `Redirect Type` sind
//! `[OS-Erweiterung]` (ausgeblendet, im Export „alle Spalten“ hinter den Referenzspalten).
//!
//! Klassenfilter nach ONPAGE-023/026: Plugins, Media, Fonts und XML sind eigene Klassen;
//! Other enthält ausschließlich die Klasse Other (SQ-07).

use crate::defs::{ColumnKind, FilterDef, FilterKind, TabDef};
use crate::tabs::internal::{class_filters, col, ext_col, unknown_filter, REDIRECT_TYPE, STATUS};

/// Grundmenge der externen URLs.
const POPULATION: &str = "u.is_internal = 0 AND u.in_tables = 1";

fn filter(id: &'static str, predicate: &'static str) -> FilterDef {
    FilterDef {
        id,
        predicate,
        kind: FilterKind::Live,
        requires: Vec::new(),
        ignore_non_indexable: false,
        default_columns: &[],
    }
}

/// Definition des Tabs „External“.
pub fn tab() -> TabDef {
    let columns = vec![
        col("Address", "u.address", ColumnKind::Url, true),
        col("Content", "u.content_type", ColumnKind::Text, true),
        col("Status Code", "u.status_code", ColumnKind::Int, true),
        col("Status", STATUS, ColumnKind::Text, true),
        col("Crawl Depth", "u.crawl_depth", ColumnKind::Int, true),
        // Hyperlink-Instanzen (`<a href>`, `<area href>`) interner Seiten wie ONPAGE-015; Weiterleitungen und
        // Ressourcen-Referenzen zählen nicht (ONPAGE-025, K-61).
        col("Inlinks", "c.inlinks", ColumnKind::Int, true),
        ext_col("Response Time", "u.response_time_ms", ColumnKind::Seconds3),
        ext_col("Redirect URL", "u.redirect_url", ColumnKind::Url),
        ext_col("Redirect Type", REDIRECT_TYPE, ColumnKind::Text),
    ];

    let mut filters = vec![filter("All", "1")];
    filters.extend(class_filters());
    filters.push(filter("Plugins", "u.content_class = 'Plugins'"));
    filters.push(filter("Media", "u.content_class = 'Media'"));
    filters.push(filter("Fonts", "u.content_class = 'Fonts'"));
    filters.push(filter("XML", "u.content_class = 'XML'"));
    filters.push(filter("Other", "u.content_class = 'Other'"));
    filters.push(unknown_filter());

    TabDef {
        id: "External",
        population: POPULATION,
        columns,
        filters,
        default_sort: Vec::new(),
        params: |_| Vec::new(),
        hidden_population: None,
    }
}

//! Tab „Sitemaps“ (TECH-211 bis TECH-218).
//!
//! Die Filter „URLs In Sitemap“, „URLs Not In Sitemap“, „Orphan URLs“ und „Non-Indexable URLs In Sitemap“
//! sind Nachlauf-Filter des Teilschritts „Sitemaps“ (TECH-005): Sie lesen die Marken `in_sitemap` und
//! `orphan` aus `url_flags`, die `analysis::steps::sitemaps` schreibt. Bis zum Lauf des Teilschritts (und
//! bei abgewähltem Teilschritt) zeigen sie ihren Zustand statt Zahlen. „All“ ist live.
//!
//! # Grundmenge (TECH-211)
//!
//! Interne URLs der Tabellen. Ohne verarbeitete Sitemap (keine Datei der Art `urlset` in `sitemaps`) ist der
//! Tab leer – damit meldet „URLs Not In Sitemap“ dann nichts. Sitemap-Dateien selbst stehen mit
//! `in_tables = 0` in `urls`; nur die beiden Live-Grenzfilter nehmen sie auf.

use crate::defs::{ColumnDef, ColumnKind, ColumnSql, FilterDef, FilterKind, SortKey, TabDef};
use os_model::{AnalysisStep, CrawlConfig, Value};

/// Grundmenge: interne URLs, sofern mindestens eine Sitemap verarbeitet wurde.
const POPULATION: &str = "u.is_internal = 1 AND u.in_tables = 1 \
    AND EXISTS (SELECT 1 FROM sitemaps s WHERE s.kind = 'urlset')";

// hidden_population nimmt Sitemap-Dateien trotz in_tables = 0 auf. Alle Seitenfilter schließen
// dieselben Dateien aus, auch wenn sie zuvor als Seite entdeckt wurden: Nur die beiden
// Grenzfilter dürfen Sitemap-Dateien zeigen (TECH-217/218).
// UI-145 (Nachtrag 11.12.2026): unkorrelierte Menge statt korreliertem `EXISTS` (ohne Index ein Lauf je Zeile).
macro_rules! page {
    () => {
        "u.in_tables = 1 AND u.is_internal = 1 AND u.id NOT IN (SELECT sm.url_id FROM sitemaps sm WHERE sm.url_id IS NOT NULL AND sm.kind IN ('urlset', 'index'))"
    };
}
const PAGE: &str = page!();

/// Die URL steht in mindestens einer verarbeiteten Sitemap (Marke des Teilschritts).
const IN_SITEMAP: &str = concat!(
    page!(),
    " AND EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'in_sitemap')"
);

/// Indexierbare, gecrawlte HTML-Seite, die in keiner Sitemap steht (TECH-213).
const NOT_IN_SITEMAP: &str = concat!(
    page!(),
    " AND u.state = 'done' AND u.content_class = 'HTML' \
    AND u.indexability = 'Indexable' \
    AND NOT EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'in_sitemap')"
);

/// Orphan-Marke des Teilschritts (TECH-214).
const ORPHAN: &str = concat!(
    page!(),
    " AND EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'orphan')"
);

/// Abgerufene, nicht indexierbare URL in einer Sitemap (TECH-215); nicht abgerufene URLs zählen nicht.
const NON_INDEXABLE_IN_SITEMAP: &str = concat!(
    page!(),
    " AND u.state = 'done' AND u.indexability = 'Non-Indexable' \
    AND EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'in_sitemap')"
);

fn column(key: &'static str, sql: &'static str, kind: ColumnKind) -> ColumnDef {
    ColumnDef {
        key,
        sql: ColumnSql::Expr(sql),
        kind,
        default_visible: true,
        extension: false,
        ..ColumnDef::META
    }
}

fn extension(key: &'static str, sql: &'static str, kind: ColumnKind) -> ColumnDef {
    ColumnDef {
        key,
        sql: ColumnSql::Expr(sql),
        kind,
        default_visible: false,
        extension: true,
        ..ColumnDef::META
    }
}

fn post_crawl(id: &'static str, predicate: &'static str, ignore_non_indexable: bool) -> FilterDef {
    FilterDef {
        id,
        predicate,
        kind: FilterKind::PostCrawl(AnalysisStep::Sitemaps),
        requires: Vec::new(),
        ignore_non_indexable,
        default_columns: &[],
    }
}

fn live(id: &'static str, predicate: &'static str) -> FilterDef {
    FilterDef {
        id,
        predicate,
        kind: FilterKind::Live,
        requires: Vec::new(),
        ignore_non_indexable: false,
        default_columns: &[],
    }
}

fn no_params(_: &CrawlConfig) -> Vec<(&'static str, Value)> {
    Vec::new()
}

/// Definition des Tabs „Sitemaps“.
pub fn tab() -> TabDef {
    TabDef {
        hidden_population: Some(
            "u.id IN (SELECT s.url_id FROM sitemaps s WHERE s.url_id IS NOT NULL AND s.kind IN ('urlset', 'index'))",
        ),
        id: "Sitemaps",
        population: POPULATION,
        columns: vec![
            column("Address", "u.address", ColumnKind::Url),
            column("Content Type", "u.content_type", ColumnKind::Text),
            column("Status Code", "u.status_code", ColumnKind::Int),
            column("Status", "u.status", ColumnKind::Text),
            column("Indexability", "u.indexability", ColumnKind::Text),
            column(
                "Indexability Status",
                "u.indexability_status",
                ColumnKind::Text,
            ),
            // [OS-Erweiterung] (TECH-211): Anzahl verschiedener urlset-Dateien, in denen die URL steht (TECH-216).
            extension(
                "Sitemaps",
                "(SELECT COUNT(DISTINCT e.sitemap_id) FROM sitemap_entries e JOIN sitemaps s ON s.id = e.sitemap_id WHERE e.url_id = u.id AND s.kind = 'urlset')",
                ColumnKind::Int,
            ),
            // [OS-Erweiterung] (TECH-214): bei Folge-Orphans die Adresse der Wurzel-Orphan-URL.
            extension(
                "Found Via",
                "(SELECT t.address FROM url_flags f JOIN urls t ON t.id = CAST(f.value AS INTEGER) \
                  WHERE f.url_id = u.id AND f.flag = 'orphan')",
                ColumnKind::Url,
            ),
        ],
        filters: vec![
            FilterDef {
                id: "All",
                predicate: PAGE,
                kind: FilterKind::Live,
                requires: Vec::new(),
                ignore_non_indexable: false,
                default_columns: &[],
            },
            post_crawl("URLs In Sitemap", IN_SITEMAP, false),
            post_crawl("URLs Not In Sitemap", NOT_IN_SITEMAP, false),
            post_crawl("Orphan URLs", ORPHAN, true),
            post_crawl(
                "Non-Indexable URLs In Sitemap",
                NON_INDEXABLE_IN_SITEMAP,
                false,
            ),
            post_crawl(
                "URLs In Multiple Sitemaps",
                concat!(page!(), " AND (SELECT COUNT(DISTINCT e.sitemap_id) FROM sitemap_entries e JOIN sitemaps s ON s.id = e.sitemap_id WHERE e.url_id = u.id AND s.kind = 'urlset') >= 2"),
                false,
            ),
            live(
                "XML Sitemap With Over 50k URLs",
                "u.id IN (SELECT s.url_id FROM sitemaps s WHERE s.url_id IS NOT NULL AND s.kind IN ('urlset', 'index') AND s.entries > 50000)",
            ),
            live(
                "XML Sitemap With Over 50MB",
                "u.id IN (SELECT s.url_id FROM sitemaps s WHERE s.url_id IS NOT NULL AND s.kind IN ('urlset', 'index') AND s.size_bytes > 52428800)",
            ),
        ],
        default_sort: vec![SortKey {
            column: "Address".to_string(),
            descending: false,
        }],
        params: no_params,
    }
}

//! Schema-Beschreibung für „Frag den Crawl“ (08 AI-100): Vorlage `resources/ai/query-schema.md`, gefüllt mit Sicht, Spalte, Typ,
//! Bedeutung und erlaubten Werten aus `q_columns`. Nur Sichten der Positivliste (`ai_query_views`) kommen vor.
use std::fmt::Write as _;

use os_model::{LinkPosition, LinkType, PathType};
use os_store::ai::queries::Samples;
use os_store::read_api::{ai_query_views, ColumnDoc, LIVE_VIEWS};

use crate::policy::{FieldSet, InputField, Redactor};
use crate::prompt_text::single_line;

/// Vorlage der Beschreibung.
pub const TEMPLATE: &str = include_str!("../../../../../resources/ai/query-schema.md");

/// Höchstlänge eines Beispielwerts in Zeichen.
const SAMPLE_CHARS: usize = 120;

/// Was eine Zeile der Sicht ist.
fn view_meaning(view: &str) -> &'static str {
    match view {
        "q_manifest" => "facts about the crawl file as key and value",
        "q_config" => "the configuration of the crawl, one row",
        "q_urls" => "one row per URL",
        "q_links" => "one row per link found on a page",
        "q_sitemap_urls" => "one row per entry of an XML sitemap",
        "q_sitemaps" => "one row per sitemap file",
        "q_columns" => "description of all views and columns",
        _ => LIVE_VIEWS
            .iter()
            .find(|v| v.name == view)
            .map_or("", |v| v.meaning),
    }
}

/// Erlaubte Werte einer Aufzählungsspalte.
fn allowed_values(view: &str, column: &str) -> Vec<String> {
    let owned = |values: &[&str]| values.iter().map(|v| (*v).to_string()).collect();
    match (view, column) {
        ("q_urls" | "q_hreflang", "indexability") | ("q_redirects", "target_indexability") => {
            owned(&["Indexable", "Non-Indexable"])
        }
        ("q_urls" | "q_redirects", "redirect_type") => owned(&[
            "HTTP Redirect",
            "HSTS Policy",
            "JavaScript Redirect",
            "Meta Refresh Redirect",
            "HTTP Refresh Redirect",
        ]),
        ("q_links", "type") => LinkType::ALL.iter().map(|v| v.as_str().into()).collect(),
        ("q_links", "path_type") => PathType::ALL.iter().map(|v| v.as_str().into()).collect(),
        // Eigene Positionen des Nutzers (INTEG-082) stehen nur in der Datei.
        ("q_links" | "q_images", "link_position") => {
            let known = LinkPosition::ALL.iter().map(|v| v.as_str().to_string());
            known.chain(["or a custom name".to_string()]).collect()
        }
        ("q_issues", "issue_type") => owned(&["Issue", "Warning", "Opportunity"]),
        ("q_issues", "issue_priority") => owned(&["High", "Medium", "Low"]),
        ("q_hreflang", "annotation_source") => owned(&["HTML", "HTTP Header", "XML Sitemap"]),
        ("q_sitemaps", "kind") => owned(&["urlset", "index", "invalid"]),
        _ => Vec::new(),
    }
}

/// Beschreibung für das Modell und für „Schema“ im Dialog. Enthält keinen Inhalt des Crawls.
pub fn describe(columns: &[ColumnDoc]) -> String {
    let mut views = String::new();
    for view in ai_query_views() {
        let _ = writeln!(views, "## {view}: {}\n", view_meaning(view));
        for c in columns.iter().filter(|c| c.view == view) {
            let _ = write!(views, "- `{}` {}: {}", c.column, c.sql_type, c.description);
            let values = allowed_values(view, &c.column);
            if !values.is_empty() {
                let _ = write!(views, " Values: {}.", values.join(", "));
            }
            views.push('\n');
        }
        views.push('\n');
    }
    TEMPLATE.replace("{{views}}", views.trim_end())
}

/// Textspalten mit Beispielwerten („Beispielwerte mitsenden“). Spalten mit Inhalt der Website tragen das Feld, das die
/// Einwilligung nennt (AI-018); für Ankertext und Alt-Text von Links gibt es keins, sie bleiben deshalb weg.
pub const SAMPLE_COLUMNS: &[(&str, &str, Option<InputField>)] = &[
    ("q_urls", "address", Some(InputField::Url)),
    ("q_urls", "title_1", Some(InputField::Title)),
    (
        "q_urls",
        "meta_description_1",
        Some(InputField::MetaDescription),
    ),
    ("q_urls", "h1_1", Some(InputField::H1)),
    ("q_urls", "h2_1", Some(InputField::H2)),
    ("q_urls", "canonical_link_element_1", Some(InputField::Url)),
    ("q_urls", "redirect_url", Some(InputField::Url)),
    ("q_urls", "content_type", None),
    ("q_urls", "status", None),
    ("q_urls", "indexability_status", None),
    ("q_urls", "http_version", None),
    ("q_urls", "last_modified", None),
    ("q_urls", "crawl_timestamp", None),
    ("q_sitemap_urls", "sitemap_url", Some(InputField::Url)),
    ("q_sitemap_urls", "lastmod", None),
];

/// Feldmenge der Einwilligung: ohne Beispielwerte geht kein Inhalt des Crawls hinaus.
pub fn sent_fields(samples: bool) -> FieldSet {
    FieldSet::new(
        SAMPLE_COLUMNS
            .iter()
            .filter(|_| samples)
            .filter_map(|(_, _, field)| *field),
    )
}

/// Block mit Beispielwerten, geschwärzt (AI-024) und als Daten gekennzeichnet; dazu die Zahl der Ersetzungen.
pub fn samples_block(samples: &Samples, redactor: &Redactor) -> (String, u32) {
    let (mut out, mut redactions) = (String::new(), 0);
    for ((view, column), values) in samples {
        let field = SAMPLE_COLUMNS
            .iter()
            .find(|(v, c, _)| v == view && c == column)
            .and_then(|(_, _, field)| *field);
        let values: Vec<String> = values
            .iter()
            .map(|value| {
                let value = if field.is_some_and(InputField::is_redacted) {
                    let (text, counts) = redactor.redact_text(value);
                    redactions += counts.total();
                    text
                } else {
                    value.clone()
                };
                single_line(&value, SAMPLE_CHARS)
            })
            .collect();
        if !values.is_empty() {
            // `<` maskiert: Ein Wert kann den Block nicht vorzeitig schließen.
            let values = serde_json::json!(values).to_string();
            let _ = writeln!(out, "{view}.{column}: {}", values.replace('<', "\\u003c"));
        }
    }
    (out, redactions)
}

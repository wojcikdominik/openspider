//! Social-Metadaten: Open Graph und Cards aus dem `<head>` (TECH-320).
//!
//! Erfasst werden `<meta>`-Elemente, deren `property` oder `name` mit `og:` bzw. `twitter:` beginnt (ohne Beachtung der
//! Schreibweise), in Dokumentreihenfolge. Angaben außerhalb des `<head>`, in `<template>` und mit leerem `content` zählen
//! nicht. Strukturangaben (`og:image:width` …) gehören zum unmittelbar davor stehenden `og:image`; folgen sie auf ein
//! leeres `og:image`, entfallen sie mit ihm.

use os_model::SocialTag;
use scraper::ElementRef;

use crate::base::{clean_url_text, resolve_string};
use crate::dom::{self, Document};

/// Höchstzahl der erfassten Angaben je Seite (docs/plan/M4.md 4.7.1).
pub const MAX_TAGS: usize = 200;

/// Angaben, deren Wert eine Adresse ist, die Spalten und Bildabruf aufgelöst brauchen.
const URL_PROPERTIES: [&str; 3] = ["og:url", "og:image", "twitter:image"];

/// Alle Social-Angaben des `<head>`, höchstens [`MAX_TAGS`].
pub fn extract(doc: &Document, base: &url::Url) -> Vec<SocialTag> {
    let mut out = Vec::new();
    let mut image_empty = false;
    for node in doc.html().tree.root().descendants() {
        let Some(el) = ElementRef::wrap(node) else {
            continue;
        };
        let value = el.value();
        if value.name() != "meta" || !crate::links::is_html(el) {
            continue;
        }
        let property = value.attr("property").and_then(social_name);
        let name = value
            .attr("name")
            .and_then(social_name)
            .filter(|n| Some(n) != property.as_ref());
        if (property.is_none() && name.is_none()) || !dom::in_head(el) || dom::in_template(el) {
            continue;
        }
        let content = value.attr("content").unwrap_or_default().trim();
        for property in [property, name].into_iter().flatten() {
            if property == "og:image" {
                image_empty = content.is_empty();
            } else if image_empty && property.starts_with("og:image:") {
                continue;
            }
            if content.is_empty() {
                continue;
            }
            if out.len() == MAX_TAGS {
                return out;
            }
            out.push(SocialTag {
                url: URL_PROPERTIES
                    .contains(&property.as_str())
                    .then(|| resolve(base, content))
                    .flatten(),
                property,
                content: content.to_string(),
            });
        }
    }
    out
}

/// `og:…` bzw. `twitter:…` in Kleinschreibung, sonst `None`.
fn social_name(raw: &str) -> Option<String> {
    let name = raw.trim().to_ascii_lowercase();
    ["og:", "twitter:"]
        .iter()
        .any(|p| name.len() > p.len() && name.starts_with(p))
        .then_some(name)
}

/// Aufgelöste Adresse (TECH-002) in der Schreibweise, unter der auch der Crawl eine URL führt.
fn resolve(base: &url::Url, content: &str) -> Option<String> {
    let resolved = resolve_string(base, &clean_url_text(content))?;
    let url = url::Url::parse(&resolved).ok()?;
    Some(os_url::normalize(&url).encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(head: &str) -> Vec<(String, String, Option<String>)> {
        let html = format!("<html><head>{head}</head><body></body></html>");
        let base = url::Url::parse("https://site.test/a/").unwrap();
        extract(&Document::parse(&html), &base)
            .into_iter()
            .map(|t| (t.property, t.content, t.url))
            .collect()
    }

    // spec: TECH-320
    #[test]
    fn both_attributes_of_one_element_count_and_names_are_lowercased() {
        assert_eq!(
            tags("<meta property='OG:Title' name='twitter:title' content=' A &amp; B '>"),
            [
                ("og:title".into(), "A & B".into(), None),
                ("twitter:title".into(), "A & B".into(), None)
            ]
        );
        assert_eq!(
            tags("<meta property='og:title' name='og:title' content='A'>").len(),
            1
        );
        assert!(tags("<meta name='og:' content='A'><meta name='ogtitle' content='A'>").is_empty());
    }

    // spec: TECH-320
    #[test]
    fn an_empty_image_takes_its_structure_with_it() {
        let found = tags(
            "<meta property='og:image' content='x.png'><meta property='og:image:width' content='800'>\
             <meta property='og:image' content=' '><meta property='og:image:width' content='20'>",
        );
        assert_eq!(
            found,
            [
                (
                    "og:image".into(),
                    "x.png".into(),
                    Some("https://site.test/a/x.png".into())
                ),
                ("og:image:width".into(), "800".into(), None)
            ]
        );
    }

    // spec: TECH-320
    #[test]
    fn at_most_two_hundred_entries_are_kept() {
        let many = "<meta property='og:locale:alternate' content='de_DE'>".repeat(MAX_TAGS + 5);
        assert_eq!(tags(&many).len(), MAX_TAGS);
    }
}

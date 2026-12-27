//! Vorbereitete Tabs und Filter (docs/plan/M4.md 4.7.1): registriert, aber auf keinem Ausgabeweg angeboten und beim
//! direkten Aufruf unbekannt (05 UI-004, K4-106). Ein Paket schaltet einen Eintrag frei, indem es ihm im Tab-Modul eine
//! Grundmenge bzw. ein Prädikat gibt; danach gehört er zu [`super::all_registered`] und [`super::all`].

use crate::defs::{FilterDef, FilterKind, TabDef};

/// Vorbereitete Tabs.
pub const TABS: [&str; 4] = ["Social", "Organic Keywords", "Rankings", "LLM Mentions"];

/// `(Tab, Filter, Konfigurationsschlüssel, Paket)`, gleich dem Abschnitt `prepared` in `M4-filters.toml` und
/// `M5-filters.toml`.
#[rustfmt::skip]
pub const FILTERS: &[(&str, &str, &[&str], &str)] = &[
    ("Social", "All", &["extraction.social"], "M4-R0a"),
    ("Social", "Open Graph Missing", &["extraction.social"], "M4-R0a"),
    ("Social", "Open Graph Incomplete", &["extraction.social"], "M4-R0a"),
    ("Social", "Open Graph Relative URL", &["extraction.social"], "M4-R0a"),
    ("Social", "Twitter Card Missing", &["extraction.social"], "M4-R0a"),
    ("Social", "Twitter Card Invalid Type", &["extraction.social"], "M4-R0a"),
    ("Social", "Twitter Card Incomplete", &["extraction.social"], "M4-R0a"),
    ("Social", "Social Image Not 200", &["extraction.social_images"], "M4-R0a"),
    ("Social", "Social Image Unsupported Format", &["extraction.social_images"], "M4-R0a"),
    ("Social", "Social Image Below Minimum Size", &["extraction.social_images"], "M4-R0a"),
    ("Social", "Social Image Below Recommended Size", &["extraction.social_images"], "M4-R0a"),
    ("Social", "Social Image Over {social.image_max_bytes} MB", &["extraction.social_images"], "M4-R0a"),
    ("Images", "Missing Title Attribute", &[], "M4-R0a"),
    ("Images", "Alt Text Not Describing Image (AI)", &[], "M4-BILD"),
    ("Images", "AI Alt Text Suggestions", &[], "M4-V02"),
    ("AI Decisions", "Soft 404 / Placeholder (AI)", &[], "M4-D04"),
    ("AI Decisions", "Title Not Matching Content (AI)", &[], "M4-D04"),
    ("AI Decisions", "Meta Description Not Matching Content (AI)", &[], "M4-D04"),
    ("AI Decisions", "Language Mismatch (AI)", &[], "M4-D04"),
    ("AI Decisions", "Low Content Quality (AI)", &[], "M4-D04"),
    ("AI Decisions", "YMYL With Low Content Quality (AI)", &[], "M4-D04"),
    ("Organic Keywords", "All", &["dataforseo.labs.enabled"], "M5-L01"),
    ("Organic Keywords", "With Rankings", &["dataforseo.labs.enabled"], "M5-L01"),
    ("Organic Keywords", "No Rankings", &["dataforseo.labs.enabled"], "M5-L01"),
    ("Organic Keywords", "No Data", &["dataforseo.labs.enabled"], "M5-L01"),
    ("Organic Keywords", "Top 3 Rankings", &["dataforseo.labs.enabled"], "M5-L01"),
    ("Organic Keywords", "Non-Indexable With Rankings", &["dataforseo.labs.enabled"], "M5-C01"),
    ("Organic Keywords", "Cannibalization", &["dataforseo.labs.enabled"], "M5-C01"),
    ("Organic Keywords", "High Traffic Low Inlinks", &["dataforseo.labs.enabled"], "M5-C01"),
    ("Organic Keywords", "Orphan URLs", &["dataforseo.labs.enabled"], "M5-C01"),
    ("Organic Keywords", "Main Keyword Not In Title", &["dataforseo.labs.enabled"], "M5-C01"),
    ("Organic Keywords", "Errors", &["dataforseo.labs.enabled"], "M5-L01"),
    ("Rankings", "All", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Top 3", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Top 10", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Not Ranking", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Different URL Ranking", &["dataforseo.serp.enabled"], "M5-C01"),
    ("Rankings", "No Main Keyword", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Pending", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Errors", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Has Featured Snippet", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Has Local Pack", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Has People Also Ask", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "AI Overview Present", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "Cited In AI Overview", &["dataforseo.serp.enabled"], "M5-S01"),
    ("Rankings", "AI Overview Not Cited", &["dataforseo.serp.enabled"], "M5-C01"),
    ("LLM Mentions", "All", &["dataforseo.llm.enabled"], "M5-M01"),
    ("LLM Mentions", "Mentioned", &["dataforseo.llm.enabled"], "M5-M01"),
    ("LLM Mentions", "Not Mentioned", &["dataforseo.llm.enabled"], "M5-M01"),
    ("LLM Mentions", "Mentioned But Non-Indexable", &["dataforseo.llm.enabled"], "M5-M01"),
    ("LLM Mentions", "Orphan URLs", &["dataforseo.llm.enabled"], "M5-C01"),
    ("LLM Mentions", "Errors", &["dataforseo.llm.enabled"], "M5-M01"),
    ("Link Metrics", "Lost Backlinks", &["dataforseo.backlinks.enabled"], "M5-B01"),
    ("Link Metrics", "Non-200 With Backlinks", &[], "M5-C01"),
    ("Link Metrics", "Non-Indexable With Backlinks", &[], "M5-C01"),
    ("Link Metrics", "Redirect With Backlinks", &[], "M5-C01"),
    ("Link Metrics", "Redirect To Error With Backlinks", &[], "M5-C01"),
];

/// Ob der Eintrag vorbereitet ist: ein Tab (`filter = None`) oder einer seiner Filter.
fn is_prepared(tab: &str, filter: Option<&str>) -> bool {
    match filter {
        None => TABS.contains(&tab),
        Some(f) => FILTERS
            .iter()
            .any(|(t, id, ..)| *t == tab && id.eq_ignore_ascii_case(f)),
    }
}

/// Hängt die vorbereiteten Filter an, die das Tab-Modul noch nicht selbst definiert.
pub(super) fn add_filters(tab: &mut TabDef) {
    for (_, id, requires, _) in FILTERS.iter().filter(|(t, ..)| *t == tab.id) {
        if !tab.filters.iter().any(|f| f.id.eq_ignore_ascii_case(id)) {
            tab.filters
                .push(FilterDef::placeholder(id, FilterKind::Live, requires));
        }
    }
}

/// Entfernt vorbereitete Tabs und Filter ohne Auswertung.
pub fn without_unbuilt(tabs: Vec<TabDef>) -> Vec<TabDef> {
    tabs.into_iter()
        .filter(|t| !(t.is_stub() && is_prepared(t.id, None)))
        .map(|mut t| {
            let id = t.id;
            t.filters
                .retain(|f| !(f.is_stub() && is_prepared(id, Some(f.id))));
            t
        })
        .collect()
}

/// Ob `tab`/`filter` vorbereitet ist und noch keine Auswertung hat.
pub(crate) fn is_unbuilt(tabs: &[TabDef], tab: &str, filter: &str) -> bool {
    is_prepared(tab, Some(filter))
        && !tabs
            .iter()
            .any(|t| t.id == tab && t.filters.iter().any(|f| f.id == filter))
}

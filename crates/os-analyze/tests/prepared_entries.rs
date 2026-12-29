//! Vorbereitete Tabs, Filter und Issues (M4-R0a, docs/plan/M4.md 4.7.1): gleich den Registerdateien, nirgends angeboten,
//! und sichtbar, sobald sie eine Auswertung haben (05 UI-004, K4-106).

use std::collections::BTreeSet;
use std::path::Path;

use os_analyze::defs::TabDef;
use os_analyze::issues::{self, Lang, PREPARED_FILES};
use os_analyze::{names, tabs};
use os_model::CrawlConfig;

struct Entry {
    tab: String,
    filter: String,
    requires: Vec<String>,
    package: String,
    issue: bool,
    needs_crawl_analysis: bool,
}

fn register() -> Vec<Entry> {
    let mut out = Vec::new();
    for file in ["M4-filters.toml", "M5-filters.toml"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/plan")
            .join(file);
        let doc: toml::Table = std::fs::read_to_string(path).unwrap().parse().unwrap();
        for tab in doc["prepared"].as_array().unwrap() {
            for f in tab["filters"].as_array().unwrap() {
                let flag = |key: &str| f.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
                assert_eq!(f["kind"].as_str(), Some("live"));
                out.push(Entry {
                    tab: tab["id"].as_str().unwrap().into(),
                    filter: f["id"].as_str().unwrap().into(),
                    requires: f
                        .get("requires")
                        .and_then(|r| r.as_array())
                        .into_iter()
                        .flatten()
                        .map(|k| k.as_str().unwrap().to_string())
                        .collect(),
                    package: f["package"].as_str().unwrap().into(),
                    issue: flag("issue"),
                    needs_crawl_analysis: flag("needs_crawl_analysis"),
                });
            }
        }
    }
    out
}

fn find<'a>(tabs: &'a [TabDef], id: &str) -> Option<&'a TabDef> {
    tabs.iter().find(|t| t.id == id)
}

// spec: TECH-320, TECH-321, TECH-322, TECH-323, ONPAGE-182, AI-056, AI-073, D4S-026, D4S-032, D4S-041, D4S-042, D4S-043
// spec: D4S-051, D4S-061, D4S-062
#[test]
fn the_prepared_table_is_the_register_and_every_entry_is_a_stub() {
    let register = register();
    let expected: Vec<_> = register
        .iter()
        .map(|e| {
            let requires: Vec<&str> = e.requires.iter().map(String::as_str).collect();
            (
                e.tab.as_str(),
                e.filter.as_str(),
                requires,
                e.package.as_str(),
            )
        })
        .collect();
    let actual: Vec<_> = tabs::prepared::FILTERS
        .iter()
        .map(|(tab, filter, requires, package)| (*tab, *filter, requires.to_vec(), *package))
        .collect();
    assert_eq!(actual, expected);

    let all = tabs::all_with_prepared();
    for (tab, filter, ..) in tabs::prepared::FILTERS {
        let tab = find(&all, tab).unwrap();
        let f = tab.filters.iter().find(|f| f.id == *filter).unwrap();
        assert!(f.is_stub() || *filter == "All", "{}:{filter}", tab.id);
    }
    // UI-004: „Social“ direkt nach „Structured Data“, die DataForSEO-Tabs nach „AI Search“.
    let ids: Vec<&str> = all.iter().map(|t| t.id).collect();
    for pair in [
        ["Structured Data", "Social"],
        ["AI Search", "Organic Keywords"],
        ["Organic Keywords", "Rankings"],
        ["Rankings", "LLM Mentions"],
    ] {
        assert!(ids.windows(2).any(|w| w == pair), "{pair:?}");
    }
    // Anzeige des Schwellenfilters wie in TECH-323.
    let cfg = CrawlConfig::default();
    let label = names::label("Social Image Over {social.image_max_bytes} MB", &cfg);
    assert_eq!(label, "Social Image Over 5 MB");
}

// spec: UI-004 [M4]
#[test]
fn no_list_offers_a_prepared_entry_and_its_name_is_unknown() {
    let cfg = CrawlConfig::default();
    for (what, offered) in [
        ("all", tabs::all()),
        ("all_registered", tabs::all_registered()),
        ("configured", tabs::configured(&cfg)),
        ("ohne KI", tabs::configured_for_switch(&cfg, None, false)),
    ] {
        for id in tabs::prepared::TABS {
            assert!(find(&offered, id).is_none(), "{what}: {id}");
        }
        for (tab, filter, ..) in tabs::prepared::FILTERS {
            let name = format!("{tab}:{filter}");
            assert!(
                names::resolve_in(&offered, &name).is_err(),
                "{what}: {name}"
            );
        }
    }
    for e in register().iter().filter(|e| e.issue) {
        assert!(
            issues::entry_for(&e.tab, &e.filter).is_none(),
            "{}",
            e.filter
        );
    }
}

// spec: UI-063, UI-064, D4S-069, TECH-321, TECH-322, TECH-323, ONPAGE-182, AI-041
#[test]
fn every_prepared_issue_is_valid_with_texts_in_both_languages() {
    // Gegen das volle Register gelten alle Filter als gebaut.
    let entries = issues::prepared_entries(&tabs::all_with_prepared()).unwrap();
    let register = register();
    let key =
        |tab: &str, filter: &str, analysis: bool| (tab.to_string(), filter.to_string(), analysis);
    let expected: BTreeSet<_> = register
        .iter()
        .filter(|e| e.issue)
        .map(|e| key(&e.tab, &e.filter, e.needs_crawl_analysis))
        .collect();
    let actual: BTreeSet<_> = entries
        .iter()
        .map(|e| key(&e.tab, &e.filter, e.needs_crawl_analysis))
        .collect();
    assert_eq!(actual, expected);
    let dfs = PREPARED_FILES
        .iter()
        .find(|f| f.module == "dataforseo")
        .unwrap();
    assert_eq!(
        issues::parse_catalog(dfs.catalog).unwrap().len(),
        13,
        "D4S-069"
    );

    // Zusammen mit dem angebotenen Katalog bleiben Kennungen und Regeln gültig.
    let mut all = issues::catalog().to_vec();
    all.extend(entries.iter().cloned());
    let problems = issues::validate(&all);
    assert!(problems.is_empty(), "{problems:?}");

    let ids: BTreeSet<&str> = entries.iter().map(|e| e.id.as_str()).collect();
    for f in PREPARED_FILES {
        for (lang, src) in [(Lang::De, f.de), (Lang::En, f.en)] {
            let doc: toml::Table = src.parse().unwrap();
            for (id, text) in doc["issues"].as_table().unwrap() {
                assert!(ids.contains(id.as_str()), "{id}: Text ohne Eintrag");
                for part in ["what", "why", "fix"] {
                    let text = text[part].as_str().unwrap();
                    assert!(!text.is_empty(), "{id} {} {part}", lang.code());
                }
            }
            for e in issues::parse_catalog(f.catalog).unwrap() {
                assert!(
                    doc["issues"].get(&e.id).is_some(),
                    "{}: Text ({}) fehlt",
                    e.id,
                    lang.code()
                );
            }
        }
    }
    // Nur ONPAGE-182 ist ab Werk aus; der Filter ist gebaut und steht im angebotenen Katalog.
    let off: Vec<&str> = all
        .iter()
        .filter(|e| !e.default_enabled)
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(off, ["images-missing-title-attribute"]);
}

// spec: UI-004 [M4]
#[test]
fn an_entry_with_content_is_offered_without_further_changes() {
    let mut list = tabs::all_with_prepared();
    let keywords = list
        .iter_mut()
        .find(|t| t.id == "Organic Keywords")
        .unwrap();
    keywords.population = "u.is_internal = 1";
    for f in keywords.filters.iter_mut() {
        if f.id == "Cannibalization" {
            f.predicate = "u.id = 1";
        }
    }
    let images = list.iter_mut().find(|t| t.id == "Images").unwrap();
    for f in images.filters.iter_mut() {
        if f.id == "Alt Text Not Describing Image (AI)" {
            f.predicate = "u.id = 1";
        }
    }
    let offered = tabs::prepared::without_unbuilt(list);
    let keywords = find(&offered, "Organic Keywords").unwrap();
    let ids: Vec<&str> = keywords.filters.iter().map(|f| f.id).collect();
    assert_eq!(ids, ["All", "Cannibalization"]);
    assert!(names::resolve_in(&offered, "images:alt text not describing image (ai)").is_ok());
    assert!(find(&offered, "Rankings").is_none());
    let issues: Vec<String> = issues::prepared_entries(&offered)
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(
        issues,
        [
            "images-alt-text-not-describing-image-ai",
            "organic-keywords-cannibalization"
        ]
    );
}

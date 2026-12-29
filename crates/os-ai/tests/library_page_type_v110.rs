//! Fix 1.1.1, Befund A4-17: Bibliotheksfrage `page-type` Version 1.1.0 (08 AI-050, Nachtrag 09.12.2026 „Startseite hat
//! Vorrang“; Versionierung nach AI-031). Vergleich der mitgelieferten Datei gegen die eingecheckte Kopie der Version 1.0.0
//! (`tests/fixtures/ai/library-1.0.0/page-type.question.json`): nur `version`, `instructions` und die Beschreibungen von
//! `homepage` und `category` unterscheiden sich, und zwar zeichengenau im Wortlaut des Nachtrags.
use std::path::{Path, PathBuf};

use os_ai::decisions::format::{self, Version};
use os_ai::decisions::library::{bundled, change_kind, next_version, update_notice, ChangeKind};
use serde_json::Value;

/// Wortlaut des Nachtrags 09.12.2026 zu AI-050 (`instructions`).
const INSTRUCTIONS: &str = "Classify the page by its main purpose. Use the address, the title, the headings, the \
detected structured data types and the main content to decide what a visitor mainly finds or does on this page, and \
pick the one type that fits best. First check the address: the entry page of the website, whose address has no path \
beyond \"/\" or only a language or country folder such as \"/en/\" or \"/de-at/\", is the homepage, even when it mainly \
lists products, categories or posts. For every other page, judge the page on its own, not the website as a whole: a \
page that lists several products or posts is a category page, a page about one single product or offer is a product \
page. Choose \"error\" when the page shows an error, says that the content is not available or has no usable content. \
Choose \"other\" only when none of the other types applies.";
/// Wortlaut des Nachtrags: Beschreibung des Werts `homepage`.
const HOMEPAGE: &str =
    "The entry page of the website, reached at the root address or at the root of a language or \
country version; it introduces the site as a whole and often lists products, categories or posts.";
/// Wortlaut des Nachtrags: Beschreibung des Werts `category`.
const CATEGORY: &str =
    "An overview or listing that leads to several products, posts or other items and is not the \
entry page of the website.";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    let p = repo_root().join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn json(rel: &str) -> Value {
    serde_json::from_str(&read(rel)).unwrap()
}

const CURRENT: &str = "resources/ai/questions/library/page-type.question.json";
const V100: &str = "tests/fixtures/ai/library-1.0.0/page-type.question.json";

// spec: AI-050 [M4]
// spec: AI-031 [M4]
// Nachtrag 09.12.2026, Kriterium 1: „Die Bibliotheksdatei `page-type` hat Version 1.1.0; `instructions` und die
// Beschreibungen von `homepage` und `category` entsprechen zeichengenau dem Wortlaut oben; die übrigen Felder sind
// gegenüber 1.0.0 unverändert (Vergleich im Test gegen eine eingecheckte Kopie der Version 1.0.0).“
#[test]
fn page_type_1_1_0_has_the_wording_of_the_addendum_and_keeps_all_other_fields() {
    let new = json(CURRENT);
    let old = json(V100);
    assert_eq!(old["version"], "1.0.0", "Fixture ist die Version 1.0.0");
    assert_eq!(new["version"], "1.1.0");
    assert_eq!(new["instructions"].as_str(), Some(INSTRUCTIONS));
    assert_ne!(old["instructions"], new["instructions"]);

    let (nc, oc) = (
        new["choices"].as_array().unwrap(),
        old["choices"].as_array().unwrap(),
    );
    assert_eq!(nc.len(), 14);
    assert_eq!(
        nc.iter().map(|c| &c["value"]).collect::<Vec<_>>(),
        oc.iter().map(|c| &c["value"]).collect::<Vec<_>>(),
        "Werte und Reihenfolge unverändert"
    );
    for (n, o) in nc.iter().zip(oc) {
        let value = n["value"].as_str().unwrap();
        match value {
            "homepage" => assert_eq!(n["description"].as_str(), Some(HOMEPAGE)),
            "category" => assert_eq!(n["description"].as_str(), Some(CATEGORY)),
            _ => assert_eq!(n, o, "Wert {value} unverändert"),
        }
        if matches!(value, "homepage" | "category") {
            assert_ne!(n["description"], o["description"], "{value} geändert");
            let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
            assert_eq!(keys(n), keys(o), "{value}: keine weiteren Felder");
        }
    }

    // Alle übrigen Felder (`id`, `name`, `type`, `subject`, `inputs` …) gleich; keine Felder hinzugekommen oder entfallen.
    let rest = |v: &Value| {
        let mut m = v.as_object().unwrap().clone();
        for k in ["version", "instructions", "choices"] {
            m.remove(k);
        }
        m
    };
    assert_eq!(rest(&new), rest(&old));
}

// spec: AI-050 [M4]
// spec: AI-031 [M4]
// Die eingebettete Systemfrage ist die Datei 1.1.0; gegenüber 1.0.0 eine inhaltliche Änderung (Minor-Erhöhung nach
// AI-031, „Minor-Erhöhung“ im Nachtrag), und ein Crawl mit Antworten der Version 1.0.0 erhält den Hinweis
// „Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?“.
#[test]
fn bundled_page_type_is_a_minor_update_of_1_0_0() {
    let old = format::parse(&read(V100)).expect("1.0.0 gültig");
    let new = bundled()
        .unwrap()
        .into_iter()
        .find(|q| q.id == "page-type")
        .expect("page-type eingebettet");
    assert_eq!(new, format::parse(&read(CURRENT)).unwrap());
    assert_eq!(old.version, Version::new(1, 0, 0));
    assert_eq!(new.version, Version::new(1, 1, 0));
    assert_eq!(change_kind(&old, &new), ChangeKind::Content);
    assert_eq!(next_version(&old, &new), new.version);
    assert_eq!(
        update_notice(old.version, new.version).as_deref(),
        Some("Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?")
    );
}

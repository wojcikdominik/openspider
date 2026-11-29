//! llms.txt / llms-full.txt prüfen (AI-123): Inhaltsprüfung gegen die Fixture `tests/fixtures/ai/search-llms/`
//! (je Befundcode ein Host `llms-invalid-<code>.test`, gültige Datei `llms-valid.test`). Abruf, Linkabgleich und
//! Speichern prüft `crates/os-app/tests/ai_search_s02.rs` gegen dieselbe Fixture über die Testsite.

use std::path::PathBuf;

use os_analyze::ai_search::llms_txt::{
    check_full, check_llms, Code, Severity, AREA_COLUMNS, DEFAULT_SIZE_WARNING_BYTES, LLMS_FILTERS,
    READ_LIMIT_BYTES,
};

fn fixture(host: &str, file: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/search-llms/hosts")
        .join(host)
        .join(file);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

// spec: AI-123
// Gültige Datei (H1, Blockzitat, 2 H2-Abschnitte, `## Optional`, 6 Links) → `Valid = true`, `Sections = 3`, `Links = 6`.
#[test]
fn valid_fixture_has_three_sections_and_six_links() {
    let p = check_llms(&fixture("llms-valid.test", "llms.txt"));
    assert!(p.valid(), "{:?}", p.findings);
    assert!(p.findings.is_empty());
    assert_eq!(p.sections, 3);
    assert_eq!(p.links.len(), 6);
    assert_eq!(p.title.as_deref(), Some("Beispiel-Website"));
    let optional: Vec<&str> = p
        .links
        .iter()
        .filter(|l| l.optional)
        .map(|l| l.title.as_str())
        .collect();
    assert_eq!(optional, ["Seite E", "Seite F"]);
    assert_eq!(p.links[0].description, "Einstieg");
    assert_eq!(p.links[2].href, "blog/c.html");
    assert!(p.utf8);
}

// spec: AI-123
// Befundcodes mit Zeilennummer – je Befund ein Fixture-Fall; jeder macht die Datei ungültig.
#[test]
fn every_finding_code_has_a_fixture_case_with_its_line() {
    let cases = [
        ("missing-h1", Code::MissingH1, 1),
        ("multiple-h1", Code::MultipleH1, 7),
        ("h1-not-first", Code::H1NotFirst, 1),
        ("heading-level", Code::HeadingLevel, 7),
        ("invalid-link-item", Code::InvalidLinkItem, 6),
        ("empty-section", Code::EmptySection, 3),
        ("not-utf8", Code::NotUtf8, 6),
        ("html-instead-of-markdown", Code::HtmlInsteadOfMarkdown, 1),
    ];
    for (host, code, line) in cases {
        let p = check_llms(&fixture(&format!("llms-invalid-{host}.test"), "llms.txt"));
        let found: Vec<(Code, u32)> = p.findings.iter().map(|f| (f.code, f.line)).collect();
        assert_eq!(found, [(code, line)], "{host}");
        assert_eq!(p.findings[0].severity, Severity::Error, "{host}");
        assert_eq!(code.as_str(), host.replace('-', "_"), "{host}");
        assert!(!p.valid(), "{host}");
    }
}

// spec: AI-123
// Antwort 200 mit HTML-Fehlerseite (Soft-404) → `html_instead_of_markdown`, ungültig (Text der Route von
// `llms-html.test` aus `scenario.toml`).
#[test]
fn soft_404_html_page_is_not_markdown() {
    let scenario: toml::Table = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/ai/search-llms/scenario.toml"),
    )
    .unwrap()
    .parse()
    .unwrap();
    let route = scenario["route"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["host"].as_str() == Some("llms-html.test"))
        .unwrap();
    let p = check_llms(route["body"].as_str().unwrap().as_bytes());
    assert_eq!(p.findings.len(), 1);
    assert_eq!(p.findings[0].code, Code::HtmlInsteadOfMarkdown);
    assert!(!p.valid());
    assert_eq!(p.sections, 0);
}

// spec: AI-123
// `llms-full.txt`: Größe über der Warnschwelle (Standard 10 MB) → Warnung `large_file`, Datei bleibt gültig; die
// Lesegrenze ist 50 MB.
#[test]
fn full_file_checks_size_encoding_and_structure() {
    let body = fixture("llms-valid.test", "llms-full.txt");
    let small = check_full(&body, body.len() as u64, DEFAULT_SIZE_WARNING_BYTES);
    assert!(small.findings.is_empty(), "{:?}", small.findings);
    assert_eq!(small.sections, 1);
    let big = check_full(&body, 60 * 1024 * 1024, DEFAULT_SIZE_WARNING_BYTES);
    assert_eq!(big.findings.len(), 1);
    assert_eq!(big.findings[0].code, Code::LargeFile);
    assert_eq!(big.findings[0].severity, Severity::Warning);
    assert!(big.valid());
    assert_eq!(DEFAULT_SIZE_WARNING_BYTES, 10 * 1024 * 1024);
    assert_eq!(READ_LIMIT_BYTES, 50 * 1024 * 1024);
    let not_utf8 = check_full(b"# A\n\xff\n", 6, DEFAULT_SIZE_WARNING_BYTES);
    assert_eq!(not_utf8.findings[0].code, Code::NotUtf8);
    assert_eq!(not_utf8.findings[0].line, 2);
}

// spec: AI-123
// Ausgabe: Spalten des Bereichs „llms.txt“ und die vier Filter in der Reihenfolge des Tabs „AI Search“.
#[test]
fn area_columns_and_filters_follow_the_spec() {
    assert_eq!(
        AREA_COLUMNS,
        [
            "Host",
            "File",
            "Status Code",
            "Content Type",
            "Size",
            "Encoding",
            "Valid",
            "Errors",
            "Warnings",
            "Sections",
            "Links",
            "Broken Links",
            "Non-Indexable Links",
            "External Links",
        ]
    );
    let tab = os_analyze::tabs::ai_search::tab();
    let ids: Vec<&str> = tab.filters.iter().map(|f| f.id).collect();
    for (filter, flag, predicate) in LLMS_FILTERS {
        assert!(ids.contains(&filter), "{filter}");
        assert!(predicate.contains(flag), "{filter}");
    }
}

// spec: UI-064 [M4]
// Vorgeschlagene Einträge der Kategorie „AI Search“ für AI-123 (Fixture `issues-proposal.toml`): Typ, Priorität und Regelcodes
// wie 08 AI-123 bzw. UI-064, gültig zusammen mit dem vorhandenen Katalog, Filter im Tab „AI Search“ vorhanden; eine fehlende
// llms.txt ist kein Issue. Offen bleibt der Snapshot gegen den Katalog selbst (Bericht M4-S02, Meldung 1).
#[test]
fn proposed_ai_search_issues_follow_ai_123_and_validate() {
    use os_analyze::issues::{catalog, parse_catalog, validate};
    use os_model::{IssuePriority, IssueType};
    let text = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/ai/search-llms/issues-proposal.toml"),
    )
    .unwrap();
    let proposed = parse_catalog(&text).unwrap();
    let got: Vec<(&str, IssueType, IssuePriority, &str, &str)> = proposed
        .iter()
        .map(|e| {
            (
                e.filter.as_str(),
                e.issue_type,
                e.priority,
                e.type_rule.as_str(),
                e.priority_rule.as_str(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (
                "Invalid llms.txt",
                IssueType::Warning,
                IssuePriority::Low,
                "T-W2",
                "P-L1"
            ),
            (
                "llms.txt With Broken Links",
                IssueType::Issue,
                IssuePriority::Low,
                "T-I1",
                "P-L2"
            ),
        ]
    );
    assert!(proposed.iter().all(|e| e.tab == "AI Search"));
    assert!(!proposed.iter().any(|e| e.filter == "Missing llms.txt"));
    let mut all = catalog().to_vec();
    all.extend(proposed.iter().cloned());
    assert!(validate(&all).is_empty(), "{:?}", validate(&all));
    let tab = os_analyze::tabs::ai_search::tab();
    for e in &proposed {
        assert!(tab.filters.iter().any(|f| f.id == e.filter), "{}", e.filter);
    }
}

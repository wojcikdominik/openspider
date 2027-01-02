//! Unabhängige Abnahme M4-M01, Teil 2: HTML, Markdown und DOCX zeigen denselben Plan, und fremde Zeichen in Titeln, URLs,
//! Segment- und Modellnamen bleiben in jedem Format reiner Text; dazu die Gewichtung mit Klicks.
//!
//! Soll nur aus `docs/spec/08-ai.md` AI-106, AI-107 und `06-output-ops.md` OUT-008.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeMap;

use os_export::ai_report::{file_name, to_docx_parts, to_html, to_markdown, Logo, Style};
use os_model::ai::audit::{
    ActionPlan, AuditFacts, AuditInput, AuditIssue, AuditLanguage, AuditOptions, Effort, IssueFact,
    OverviewFact, PlanAction, PlanSummary, SegmentFact,
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use quick_xml::events::Event as Xml;

const SITE: &str = "http://m01.example/";

/// Zeichenfolgen, die in mindestens einem der Formate etwas auslösen würden.
const HOSTILE: &[&str] = &[
    "<script>alert(1)</script>",
    "\"><img src=x onerror=alert(1)>",
    "' onmouseover='alert(1)",
    "</style></title><iframe src=//evil.example>",
    "<!-- offen",
    "&lt;b&gt;schon maskiert&lt;/b&gt;",
    "&#60;script&#62;",
    "[Klick](https://evil.example/a)",
    "![Bild](https://evil.example/b.png)",
    "[Verweis]: https://evil.example/c",
    "<https://evil.example/d>",
    "| Zelle | mehr | noch mehr |",
    "a|b|c",
    "|---|---|",
    "`code` ``` *kursiv* **fett** _x_ ~~weg~~",
    "\\| \\` \\[x](https://evil.example/e)",
    "# Keine Überschrift",
    "- kein Punkt",
    "1. keine Nummer",
    "=HYPERLINK(\"https://evil.example/f\")",
    "]]><w:p/>",
    "{{count:unbekannt}}",
];

const CONTROL: &str = "vor\u{0}\u{1}\u{8}\u{b}\u{c}\u{1b}[31m\u{7f}\u{85}nach";
const BREAKS: &str = "Zeile\n\n# Eins\r\n\r\n---\n\n| a | b |\n|---|---|\n\n<div>zwei</div>";

const HOSTILE_URLS: &[&str] = &[
    "http://m01.example/a|b|c",
    "http://m01.example/x](https://evil.example/)",
    "http://m01.example/?q=<script>alert(1)</script>",
    "http://m01.example/\"onmouseover=\"alert(1)",
    "javascript:alert(1)",
];

fn issue(id: &str, priority: &str, examples: &[&str]) -> AuditIssue {
    AuditIssue {
        id: id.into(),
        name: format!("Name {id}"),
        issue_type: "Issue".into(),
        priority: priority.into(),
        description: "Beschreibung".into(),
        how_to_fix: "Behebung".into(),
        examples: examples.iter().map(|s| s.to_string()).collect(),
    }
}

fn action(id: &str, title: &str, rationale: &str, steps: &[&str]) -> PlanAction {
    PlanAction {
        issue_ids: vec![id.into()],
        title: title.into(),
        rationale: rationale.into(),
        steps: steps.iter().map(|s| s.to_string()).collect(),
        effort: Some(Effort::M),
        checked: false,
        ai: true,
    }
}

fn fact(count: u64, pct: f64, indexable_count: u64, clicks: u64) -> IssueFact {
    IssueFact {
        count,
        pct: Some(pct),
        indexable_count,
        clicks: Some(clicks),
    }
}

/// Plan mit drei Maßnahmen und auffälligen Zahlen.
fn plan(language: AuditLanguage) -> ActionPlan {
    ActionPlan {
        input: AuditInput {
            options: AuditOptions {
                language,
                ..AuditOptions::default()
            },
            site: SITE.into(),
            crawl_date: "2026-12-27".into(),
            total_issues: 3,
            facts: AuditFacts {
                issues: BTreeMap::from([
                    ("alpha".to_string(), fact(12_345, 61.73, 12_001, 7_654_321)),
                    ("beta".to_string(), fact(4_711, 23.56, 4_002, 8_088)),
                    ("gamma".to_string(), fact(42, 0.21, 33, 9)),
                ]),
                overview: vec![OverviewFact {
                    section: "Summary".into(),
                    item: "Total URLs Crawled".into(),
                    urls: Some(20_003),
                    pct: None,
                }],
                segments: vec![SegmentFact {
                    name: "Ratgeber".into(),
                    urls: 311,
                    indexable: 298,
                    issues: 77,
                }],
            },
            issues: vec![
                issue("alpha", "High", &["http://m01.example/a"]),
                issue("beta", "Medium", &["http://m01.example/b"]),
                issue("gamma", "Low", &["http://m01.example/c"]),
            ],
        },
        summary: PlanSummary {
            text: "Fazitmarke: {{count:beta}} zuerst.".into(),
            checked: true,
        },
        actions: vec![
            action(
                "alpha",
                "Titelmarke Zebra",
                "Betrifft {{count:alpha}} Adressen, also {{pct:alpha}}.",
                &["Schrittmarke Eins", "Schrittmarke Zwei"],
            ),
            action(
                "beta",
                "Titelmarke Apfel",
                "Betrifft {{count:beta}} Adressen, also {{pct:beta}}.",
                &["Schrittmarke Drei"],
            ),
            action(
                "gamma",
                "Titelmarke Mango",
                "Betrifft {{count:gamma}} Adressen, also {{pct:gamma}}.",
                &["Schrittmarke Vier"],
            ),
        ],
        model: "openai/modellmarke".into(),
        policy: "unrestricted".into(),
        created_at: "2026-12-27T10:00:00Z".into(),
    }
}

/// Derselbe Plan, `text` in jedem Text aus Modell, Website, Segment und Modellname.
fn hostile_plan(text: &str) -> ActionPlan {
    let mut p = plan(AuditLanguage::De);
    p.summary.text = format!("Anfang {text} Ende");
    for a in &mut p.actions {
        a.title = format!("Titelmarke {text} Ende");
        a.rationale = format!("Anfang {text} Ende");
        a.steps = vec![format!("Schrittmarke {text} Ende"), text.to_string()];
    }
    for i in &mut p.input.issues {
        i.name = format!("Name {text}");
        i.examples = HOSTILE_URLS.iter().map(|s| s.to_string()).collect();
    }
    p.input.facts.segments[0].name = text.to_string();
    p.input.options.segment = Some(text.to_string());
    p.model = format!("openai/{text}");
    p
}

// ---------------------------------------------------------------------------------------------------------------
// Lesen der Formate

#[derive(Debug, Default)]
struct Element {
    name: String,
    attrs: Vec<(String, String)>,
}

/// Elemente und sichtbarer Text einer HTML-Datei. Jedes rohe `<` beginnt ein Element.
struct Html {
    elements: Vec<Element>,
    text: String,
    css: String,
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').expect("maskiertes & endet mit ;");
        let entity = &rest[1..end];
        out.push(match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => '\u{a0}',
            _ => {
                let n = entity.strip_prefix('#').expect("bekannte Entität");
                let code = match n.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => n.parse(),
                };
                char::from_u32(code.unwrap()).unwrap()
            }
        });
        rest = &rest[end + 1..];
    }
    out + rest
}

fn html(source: &str) -> Html {
    let mut out = Html {
        elements: Vec::new(),
        text: String::new(),
        css: String::new(),
    };
    let mut rest = source;
    let mut title = false;
    while let Some(i) = rest.find('<') {
        if !title {
            out.text.push_str(&unescape(&rest[..i]));
        }
        out.text.push('\n');
        rest = &rest[i + 1..];
        // Ende des Elements außerhalb von Anführungszeichen.
        let mut quote = None;
        let end = rest
            .char_indices()
            .find(|(_, c)| {
                match quote {
                    Some(q) if q == *c => quote = None,
                    None if *c == '"' || *c == '\'' => quote = Some(*c),
                    None if *c == '>' => return true,
                    _ => {}
                }
                false
            })
            .expect("Element endet")
            .0;
        let tag = rest[..end].trim_end_matches('/').trim();
        rest = &rest[end + 1..];
        if tag.starts_with('!') || tag.starts_with('/') {
            title &= tag != "/title";
            continue;
        }
        let (name, mut attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let mut element = Element {
            name: name.to_ascii_lowercase(),
            attrs: Vec::new(),
        };
        loop {
            attrs = attrs.trim_start();
            if attrs.is_empty() {
                break;
            }
            let stop = attrs
                .find(|c: char| c == '=' || c.is_whitespace())
                .unwrap_or(attrs.len());
            let key = attrs[..stop].to_ascii_lowercase();
            attrs = &attrs[stop..];
            let mut value = String::new();
            if let Some(v) = attrs.strip_prefix('=') {
                let q = v.chars().next().unwrap();
                assert!(q == '"' || q == '\'', "Attributwert ohne Anführungszeichen");
                let close = v[1..].find(q).unwrap();
                value = unescape(&v[1..=close]);
                attrs = &v[close + 2..];
            }
            element.attrs.push((key, value));
        }
        title |= element.name == "title";
        if element.name == "style" {
            let close = rest.find("</style").expect("style endet");
            out.css.push_str(&rest[..close]);
            rest = &rest[close..];
        }
        out.elements.push(element);
    }
    out.text.push_str(&unescape(rest));
    out
}

fn markdown(source: &str) -> (Vec<Event<'_>>, String) {
    let events: Vec<Event> = Parser::new_ext(source, Options::ENABLE_TABLES).collect();
    let mut text = String::new();
    for e in &events {
        match e {
            Event::Text(t) | Event::Code(t) => text.push_str(t),
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Link) => {}
            Event::End(_) => text.push('\n'),
            _ => {}
        }
    }
    (events, text)
}

type Parts = Vec<(&'static str, Vec<u8>)>;

fn part(parts: &Parts, name: &str) -> String {
    let (_, bytes) = parts
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("{name} fehlt"));
    String::from_utf8(bytes.clone()).unwrap()
}

/// (Formatvorlage, Text) je Absatz von `word/document.xml`; prüft zugleich die Wohlgeformtheit.
fn paragraphs(parts: &Parts) -> Vec<(String, String)> {
    let xml = part(parts, "word/document.xml");
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut out = Vec::new();
    let (mut style, mut text, mut inside) = (String::new(), String::new(), false);
    loop {
        match reader.read_event().expect("wohlgeformt") {
            Xml::Start(e) | Xml::Empty(e) if e.local_name().as_ref() == "pStyle" => {
                style = e
                    .attributes()
                    .flatten()
                    .find(|a| a.key.local_name().as_ref() == "val")
                    .map(|a| a.value.to_string())
                    .unwrap_or_default();
            }
            Xml::Start(e) if e.local_name().as_ref() == "t" => inside = true,
            Xml::End(e) if e.local_name().as_ref() == "t" => inside = false,
            Xml::Text(t) if inside => text.push_str(&t),
            Xml::GeneralRef(r) if inside => text.push_str(&unescape(&format!("&{};", &*r))),
            Xml::End(e) if e.local_name().as_ref() == "p" => {
                out.push((std::mem::take(&mut style), std::mem::take(&mut text)));
            }
            Xml::Eof => return out,
            _ => {}
        }
    }
}

fn docx_text(parts: &Parts) -> String {
    let lines: Vec<String> = paragraphs(parts).into_iter().map(|p| p.1).collect();
    lines.join("\n")
}

/// Text ohne Leerraum.
fn dense(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Zahlen in Textreihenfolge.
fn numbers(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .map(|t| t.trim_matches(['.', ',']))
        .filter(|t| t.chars().any(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

fn all_texts(p: &ActionPlan) -> [(&'static str, String); 3] {
    let style = Style::default();
    [
        ("HTML", html(&to_html(p, &style)).text),
        ("Markdown", markdown(&to_markdown(p)).1),
        ("DOCX", docx_text(&to_docx_parts(p, &style))),
    ]
}

// ---------------------------------------------------------------------------------------------------------------
// Gleicher Inhalt

// spec: AI-107
#[test]
fn all_formats_have_the_same_actions_order_and_numbers() {
    for language in [AuditLanguage::De, AuditLanguage::En] {
        let texts = all_texts(&plan(language));
        for (format, text) in &texts {
            let mut from = 0;
            for mark in [
                "Fazitmarke",
                "Titelmarke Zebra",
                "Schrittmarke Eins",
                "Schrittmarke Zwei",
                "Titelmarke Apfel",
                "Schrittmarke Drei",
                "Titelmarke Mango",
                "Schrittmarke Vier",
            ] {
                let at = text[from..].find(mark);
                from += at.unwrap_or_else(|| panic!("{format}: {mark} fehlt oder steht falsch"));
            }
            assert!(!text.contains("{{"), "{format}: Platzhalter sichtbar");
        }
        let expected = numbers(&texts[0].1);
        for (format, text) in &texts[1..] {
            assert_eq!(numbers(text), expected, "{format} {language:?}");
        }
    }
}

// spec: AI-106
// Platzhalter und Tabellen zeigen die Werte der Faktendatei.
#[test]
fn placeholders_and_tables_show_the_facts() {
    for (format, text) in all_texts(&plan(AuditLanguage::De)) {
        let digits: Vec<String> = numbers(&text)
            .iter()
            .map(|n| n.replace('.', "").replace(',', "."))
            .collect();
        for value in [
            "12345", "61.73", "4711", "23.56", "42", "0.21", "20003", "311", "298",
        ] {
            assert!(digits.iter().any(|d| d == value), "{format}: {value} fehlt");
        }
        let text = dense(&text).replace('.', "");
        assert!(
            text.contains("Betrifft12345Adressen,also61,73%"),
            "{format}: {text}"
        );
    }
}

// spec: AI-106
#[test]
fn sections_and_fixed_texts_follow_the_language() {
    let german = [
        "Kurzfazit",
        "Kennzahlen",
        "Maßnahmen",
        "Anhang",
        "Priorität",
        "Betroffene URLs",
        "Aufwand",
        "Text geprüft",
        "KI-formuliert, Zahlen aus Crawl-Daten",
    ];
    for (format, text) in all_texts(&plan(AuditLanguage::De)) {
        for word in german {
            assert!(text.contains(word), "{format}: {word} fehlt");
        }
    }
    let mut en = plan(AuditLanguage::En);
    en.summary.text = "All good.".into();
    for a in &mut en.actions {
        a.title = "Fix it".into();
        a.rationale = "Because.".into();
        a.steps = vec!["Do it".into()];
    }
    en.input.facts.segments.clear();
    for (format, text) in all_texts(&en) {
        for word in german {
            assert!(!text.contains(word), "{format}: deutsch {word}");
        }
        assert!(
            !text.contains(['ä', 'ö', 'ü', 'ß', 'Ä', 'Ö', 'Ü']),
            "{format}"
        );
    }
}

// spec: AI-107
// Kopfbereich: Website, Crawl-Datum, Segment, Sprache, Modell, KI-Richtlinie.
#[test]
fn the_head_names_site_date_segment_language_model_and_policy() {
    let mut p = plan(AuditLanguage::De);
    p.input.options.segment = Some("Segmentmarke".into());
    for (format, text) in all_texts(&p) {
        for value in [
            SITE,
            "Segmentmarke",
            "Deutsch",
            "modellmarke",
            "KI-Richtlinie",
        ] {
            assert!(text.contains(value), "{format}: {value} fehlt");
        }
        assert!(
            text.contains("2026-12-27") || text.contains("27.12.2026"),
            "{format}: Crawl-Datum fehlt"
        );
    }
    let mut with = |policy: &str| {
        p.policy = policy.into();
        all_texts(&p)
    };
    let (free, eu, local) = (with("unrestricted"), with("eu-only"), with("local-only"));
    for i in 0..free.len() {
        assert_ne!(free[i], eu[i]);
        assert_ne!(eu[i], local[i]);
    }
}

// spec: OUT-008
// spec: AI-107
#[test]
fn file_names_follow_the_export_convention() {
    let mut p = plan(AuditLanguage::De);
    for ext in ["html", "pdf", "docx", "md"] {
        assert_eq!(file_name(&p, ext), format!("ai_action_plan.{ext}"));
    }
    p.input.options.segment = Some("Blog Artikel".into());
    assert_eq!(
        file_name(&p, "md"),
        "ai_action_plan_segment_blog_artikel.md"
    );
    for text in HOSTILE.iter().chain([&CONTROL, &BREAKS, &"../../etc/x"]) {
        p.input.options.segment = Some((*text).into());
        let name = file_name(&p, "html");
        assert!(
            name.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-.".contains(c)),
            "{name}"
        );
        assert!(name.len() <= 125, "{name}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Fremde Zeichen

fn plans() -> Vec<(String, ActionPlan)> {
    HOSTILE
        .iter()
        .chain([&CONTROL, &BREAKS])
        .map(|t| (t.to_string(), hostile_plan(t)))
        .collect()
}

fn own_link(url: &str) -> bool {
    url.starts_with('#') || url.starts_with(SITE)
}

fn check_html(name: &str, source: &str, baseline: &[String]) {
    let doc = html(source);
    let names: Vec<String> = doc.elements.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, baseline, "{name}: andere Elemente als ohne Angriff");
    for e in &doc.elements {
        assert!(
            ![
                "script", "iframe", "object", "embed", "link", "base", "form", "svg", "frame",
                "video", "audio", "source"
            ]
            .contains(&e.name.as_str()),
            "{name}: <{}>",
            e.name
        );
        for (key, value) in &e.attrs {
            assert!(!key.starts_with("on"), "{name}: {key}");
            match key.as_str() {
                "href" => assert!(own_link(value), "{name}: href={value}"),
                "src" | "srcset" | "background" | "action" | "data" | "poster" => {
                    assert!(value.starts_with("data:"), "{name}: {key}={value}");
                }
                "style" => assert!(!value.contains("url("), "{name}: {value}"),
                _ => {}
            }
        }
    }
    assert!(!doc.css.contains("@import") && !doc.css.contains("http"));
}

fn no_control(format: &str, name: &str, text: &str) {
    let found = text
        .chars()
        .find(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
    assert_eq!(found, None, "{format} {name:?}");
}

/// Elemente desselben Plans mit harmlosem Text gleicher Bauart.
fn html_baseline(style: &Style) -> Vec<String> {
    let mut p = hostile_plan("harmlos");
    for i in &mut p.input.issues {
        i.examples = HOSTILE_URLS.iter().map(|s| s.to_string()).collect();
    }
    html(&to_html(&p, style))
        .elements
        .into_iter()
        .map(|e| e.name)
        .collect()
}

// spec: AI-107
#[test]
fn html_keeps_foreign_markup_as_text() {
    let baseline = html_baseline(&Style::default());
    for (text, p) in plans() {
        let source = to_html(&p, &Style::default());
        check_html(&text, &source, &baseline);
        no_control("HTML", &text, &source);
    }
}

// spec: AI-107
#[test]
fn html_links_only_to_the_site_itself() {
    let source = to_html(&plan(AuditLanguage::De), &Style::default());
    let doc = html(&source);
    for e in &doc.elements {
        for (key, value) in &e.attrs {
            if value.starts_with("http") || value.starts_with("//") {
                assert_eq!(key, "href");
                assert!(value.starts_with(SITE), "{value}");
            }
        }
    }
    assert!(!doc.css.is_empty(), "Styles sind eingebettet");
}

// spec: AI-107
#[test]
fn markdown_keeps_foreign_markup_as_text() {
    let shape = |source: &str| -> Vec<String> {
        markdown(source)
            .0
            .iter()
            .filter_map(|e| match e {
                Event::Start(Tag::Heading { level, .. }) => Some(format!("{level}")),
                Event::Start(Tag::Table(columns)) => Some(format!("Tabelle {}", columns.len())),
                Event::Start(Tag::TableRow) => Some("Zeile".into()),
                Event::Start(Tag::TableCell) => Some("Zelle".into()),
                Event::Start(Tag::List(first)) => Some(format!("Liste {first:?}")),
                Event::Start(Tag::Item) => Some("Eintrag".into()),
                Event::Start(Tag::CodeBlock(_)) => Some("Codeblock".into()),
                Event::Start(Tag::BlockQuote(_)) => Some("Zitat".into()),
                Event::Rule => Some("Linie".into()),
                _ => None,
            })
            .collect()
    };
    let baseline = shape(&to_markdown(&hostile_plan("harmlos")));
    for (text, p) in plans() {
        let source = to_markdown(&p);
        no_control("Markdown", &text, &source);
        assert_eq!(shape(&source), baseline, "{text}: anderer Aufbau");
        for e in markdown(&source).0 {
            match e {
                Event::Html(h) | Event::InlineHtml(h) => panic!("{text}: HTML {h}"),
                Event::Start(Tag::Image { dest_url, .. }) => panic!("{text}: Bild {dest_url}"),
                Event::Start(Tag::Link { dest_url, .. }) => {
                    assert!(own_link(&dest_url), "{text}: Link {dest_url}");
                }
                _ => {}
            }
        }
    }
}

// spec: AI-107
#[test]
fn docx_keeps_foreign_markup_as_text() {
    let baseline = paragraphs(&to_docx_parts(&hostile_plan("harmlos"), &Style::default())).len();
    for (text, p) in plans() {
        let parts = to_docx_parts(&p, &Style::default());
        assert_eq!(paragraphs(&parts).len(), baseline, "{text}: andere Absätze");
        for (name, bytes) in &parts {
            let Ok(xml) = std::str::from_utf8(bytes) else {
                panic!("{name} ist kein UTF-8");
            };
            no_control("DOCX", &text, xml);
            let mut reader = quick_xml::Reader::from_str(xml);
            loop {
                match reader
                    .read_event()
                    .unwrap_or_else(|e| panic!("{name}: {e}"))
                {
                    Xml::Eof => break,
                    Xml::Start(e) | Xml::Empty(e) => {
                        let tag = e.local_name().as_ref().to_string();
                        assert!(
                            !["instrText", "fldSimple", "altChunk", "object"]
                                .contains(&tag.as_str()),
                            "{text}: {tag}"
                        );
                        let attr = |key: &str| {
                            e.attributes()
                                .flatten()
                                .find(|a| a.key.as_ref() == key)
                                .map(|a| unescape(&a.value))
                        };
                        if tag == "Relationship"
                            && attr("TargetMode").as_deref() == Some("External")
                        {
                            let target = attr("Target").unwrap();
                            assert!(own_link(&target), "{text}: {target}");
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

// spec: AI-107
// Der Text selbst geht nicht verloren: maskiert, nicht gelöscht.
#[test]
fn foreign_text_stays_readable_in_every_format() {
    for text in HOSTILE.iter().filter(|t| !t.contains("{{")) {
        for (format, out) in all_texts(&hostile_plan(text)) {
            assert!(dense(&out).contains(&dense(text)), "{format}: {text}");
        }
    }
    for (format, out) in all_texts(&hostile_plan(CONTROL)) {
        assert!(out.contains("vor") && out.contains("nach"), "{format}");
    }
}

// spec: AI-106
#[test]
fn a_placeholder_of_an_unknown_issue_shows_no_number_and_no_braces() {
    let mut p = plan(AuditLanguage::De);
    p.actions[0].title = "Titel {{count:unbekannt}}".into();
    p.actions[0].rationale = "Es sind {{pct:unbekannt}}.".into();
    p.actions[0].steps = vec!["Schritt {{count:unbekannt}}".into()];
    for (format, text) in all_texts(&p) {
        assert!(!text.contains("{{"), "{format}: {text}");
        assert!(!text.contains("unbekannt"), "{format}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Word und Aussehen

/// Kennung → Name der Absatzvorlagen aus `word/styles.xml`.
fn styles(parts: &Parts) -> BTreeMap<String, String> {
    let xml = part(parts, "word/styles.xml");
    let mut reader = quick_xml::Reader::from_str(&xml);
    let (mut id, mut out) = (String::new(), BTreeMap::new());
    loop {
        match reader.read_event().unwrap() {
            Xml::Start(e) | Xml::Empty(e) => {
                let attr = |key: &str| {
                    e.attributes()
                        .flatten()
                        .find(|a| a.key.local_name().as_ref() == key)
                        .map(|a| a.value.to_string())
                };
                match e.local_name().as_ref() {
                    "style" => id = attr("styleId").unwrap_or_default(),
                    "name" => {
                        out.insert(id.clone(), attr("val").unwrap_or_default().to_lowercase());
                    }
                    _ => {}
                }
            }
            Xml::Eof => return out,
            _ => {}
        }
    }
}

// spec: AI-107
#[test]
fn docx_uses_the_real_heading_styles_tables_and_lists() {
    let parts = to_docx_parts(&plan(AuditLanguage::De), &Style::default());
    let names = styles(&parts);
    let with = |style: &str| -> Vec<String> {
        paragraphs(&parts)
            .into_iter()
            .filter(|(id, _)| names.get(id).is_some_and(|n| n == style))
            .map(|(_, text)| text)
            .collect()
    };
    let first = with("heading 1");
    for section in ["Kurzfazit", "Kennzahlen", "Maßnahmen", "Anhang"] {
        assert!(first.iter().any(|t| t == section), "{section}: {first:?}");
    }
    let second = with("heading 2");
    for title in ["Zebra", "Apfel", "Mango"] {
        assert!(second.iter().any(|t| t.contains(title)), "{second:?}");
    }
    let document = part(&parts, "word/document.xml");
    assert!(document.contains("<w:tbl>"), "echte Tabelle");
    assert!(document.contains("<w:numPr>") || names.values().any(|n| n.starts_with("list")));
    for name in ["[Content_Types].xml", "_rels/.rels", "word/document.xml"] {
        part(&parts, name);
    }
}

// spec: AI-107
#[test]
fn the_heading_colour_applies_and_cannot_carry_markup() {
    let style = Style::new(None, Some("#12AB9F")).unwrap();
    let p = plan(AuditLanguage::De);
    assert!(html(&to_html(&p, &style))
        .css
        .to_uppercase()
        .contains("#12AB9F"));
    assert!(part(&to_docx_parts(&p, &style), "word/styles.xml")
        .to_uppercase()
        .contains("12AB9F"));
    for bad in [
        "red;}</style><script>alert(1)</script>",
        "#12AB9F;background:url(//evil.example)",
        "url(https://evil.example)",
    ] {
        assert!(Style::new(None, Some(bad)).is_err(), "{bad}");
    }
}

// spec: AI-107
// Ein SVG-Logo darf mitgebrachte Skripte und Verweise nicht in den Bericht tragen.
#[test]
fn an_svg_logo_is_embedded_as_an_image_only() {
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\"><rect width=\"8\" height=\"8\"/></svg>";
    let logo = Logo::parse(svg.as_bytes().to_vec()).expect("SVG ist erlaubt");
    let source = to_html(
        &plan(AuditLanguage::De),
        &Style::new(Some(logo), None).unwrap(),
    );
    let doc = html(&source);
    let images: Vec<&Element> = doc.elements.iter().filter(|e| e.name == "img").collect();
    assert_eq!(images.len(), 1);
    assert!(images[0]
        .attrs
        .iter()
        .any(|(k, v)| k == "src" && v.starts_with("data:image/svg+xml")));

    let hostile = "<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"><script>alert(1)</script><image href=\"https://evil.example/x.png\"/></svg>";
    if let Ok(logo) = Logo::parse(hostile.as_bytes().to_vec()) {
        let style = Style::new(Some(logo), None).unwrap();
        let baseline = html_baseline(&style);
        check_html("SVG", &to_html(&hostile_plan("harmlos"), &style), &baseline);
    }
    assert!(Logo::parse(b"<html><script>alert(1)</script></html>".to_vec()).is_err());
    assert!(Logo::parse(b"GIF89a".to_vec()).is_err());
}

// ---------------------------------------------------------------------------------------------------------------
// Reihenfolge aus dem Crawl

/// Zwei gleich wichtige Issues: `/kurz` ohne Meta Description, `/lang-…` ohne H2; beide indexierbar.
async fn crawl() -> os_engine::testing::FixtureCrawl {
    const META: &str = "<meta name=\"description\" content=\"Eine Beschreibung mit mehr als siebzig Zeichen, damit weder die untere Grenze noch die obere greift.\">";
    let page = |title: &str, meta: &str, h2: &str, links: &str| {
        format!("<!doctype html><html lang=\"de\"><head><title>{title} mit genug Zeichen für den Title</title>{meta}</head><body><h1>{title}</h1>{h2}{links}</body></html>")
    };
    let dir = tempfile::tempdir().unwrap();
    let mut toml = String::new();
    for (path, body) in [
        (
            "/",
            page(
                "Start",
                META,
                "<h2>Start zwei</h2>",
                "<a href=\"/ohne-meta\">a</a><a href=\"/ohne-h2\">b</a><a href=\"/noindex\">c</a>",
            ),
        ),
        ("/ohne-meta", page("Eins", "", "<h2>Eins zwei</h2>", "")),
        (
            "/ohne-h2",
            page("Zwei", &META.replace("Eine", "Keine"), "", ""),
        ),
        (
            "/noindex",
            page("Drei", "<meta name=\"robots\" content=\"noindex\">", "", ""),
        ),
    ] {
        toml.push_str(&format!(
            "[[route]]\npath = \"{path}\"\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''{body}'''\n\n"
        ));
    }
    std::fs::write(dir.path().join("scenario.toml"), toml).unwrap();
    os_engine::testing::crawl_dir_with(dir.path(), "/", config(), os_engine::testing::test_deps())
        .await
}

fn config() -> os_model::CrawlConfig {
    let mut cfg = os_model::CrawlConfig::default();
    cfg.issues.ignore_non_indexable = false;
    cfg
}

fn collect(fx: &os_engine::testing::FixtureCrawl) -> AuditInput {
    os_export::ai_report::collect(
        &fx.file,
        &config(),
        &AuditOptions {
            scope: os_model::ai::audit::AuditScope::All,
            ..AuditOptions::default()
        },
        &|tabs| tabs,
        &os_model::CancelToken::new(),
    )
    .unwrap()
}

fn click(fx: &os_engine::testing::FixtureCrawl, path: &str, clicks: f64) {
    let changed = fx
        .file
        .conn()
        .execute(
            "INSERT INTO api_values (url_id, source, metric, level, v_real, fetched_at) \
             SELECT id, 'gsc', 'clicks', 'url', ?2, '2026-12-27T12:00:00.000Z' FROM urls WHERE url = ?1",
            (fx.site.url(path), clicks),
        )
        .unwrap();
    assert_eq!(changed, 1, "{path}");
}

fn position(input: &AuditInput, id: &str) -> usize {
    input
        .issues
        .iter()
        .position(|i| i.id == id)
        .unwrap_or_else(|| panic!("{id} fehlt: {:?}", input.issues))
}

const NO_META: &str = "meta-description-missing";
const NO_H2: &str = "h2-missing";

// spec: AI-106
// Gleiche Priorität (Low), gleich viele betroffene indexierbare URLs: erst entscheidet die Issue-ID, dann die Klicks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clicks_weight_the_order_within_a_priority() {
    let fx = crawl().await;
    let input = collect(&fx);
    let (meta, h2) = (&input.facts.issues[NO_META], &input.facts.issues[NO_H2]);
    assert_eq!((meta.count, meta.indexable_count), (2, 1), "{meta:?}");
    assert_eq!((h2.count, h2.indexable_count), (2, 1), "{h2:?}");
    assert_eq!((meta.clicks, h2.clicks), (None, None), "ohne Klickdaten");
    assert!(position(&input, NO_H2) < position(&input, NO_META));

    click(&fx, "/ohne-meta", 250.0);
    click(&fx, "/ohne-h2", 3.0);
    let input = collect(&fx);
    assert_eq!(input.facts.issues[NO_META].clicks, Some(250));
    assert_eq!(input.facts.issues[NO_H2].clicks, Some(3));
    assert!(position(&input, NO_META) < position(&input, NO_H2));

    // Klicks heben ein Issue nie über eine höhere Priorität.
    let rank = |p: &str| ["High", "Medium", "Low"].iter().position(|x| *x == p);
    let ranks: Vec<_> = input.issues.iter().map(|i| rank(&i.priority)).collect();
    assert!(ranks.is_sorted(), "{ranks:?}");
    assert!(ranks.iter().all(Option::is_some));
}

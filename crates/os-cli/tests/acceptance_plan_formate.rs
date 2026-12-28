//! Unabhängige Abnahme: Export des Maßnahmenplans auf der Kommandozeile als Markdown, HTML, Word und PDF.
//!
//! Erwartungen ausschließlich aus `docs/spec/08-ai.md` AI-106, AI-107, AI-022 und `06-output-ops.md` OUT-194, OUT-195
//! (Klarstellung 28.12.2026), OUT-008, OUT-204, OUT-207. Alles läuft gegen den ai-mock und die Fixture-Site; der Schlüssel
//! ist erfunden. Außer in den Tests `requires_chromium_…` zeigt `OPENSPIDER_CHROMIUM` immer auf eine fehlende Datei.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use common::{file_names, read_csv, read_xlsx, resolve, Env, Run};
use os_model::config::ProviderEndpoint;
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::AiMock;
use os_testsite::mocks::MockServer;
use os_testsite::{fixtures_root, TestSite};
use serde_json::{json, Value};

const KEY: &str = "sk-TEST-PLAN-FORMATE-ACCEPTANCE";
const PLAN: &str = "AI:Action Plan";
const BOTH: &str = "AI:Action Plan,Crawl Overview";
const DOCUMENTS: [&str; 4] = ["md", "html", "pdf", "docx"];
const SITE: &str = "http://ai.test/";
/// Auftrag, den Plan im selben Aufruf zu erstellen (AI-022).
const SUMMARY: [&str; 5] = [
    "--ai-tasks",
    "audit-summary",
    "--ai-consent",
    "--api-budget",
    "1",
];

// ---------------------------------------------------------------------------------------------------------------------
// Aufbau
// ---------------------------------------------------------------------------------------------------------------------

struct Lab {
    env: Env,
    mock: AiMock,
    _server: MockServer,
    site: TestSite,
    /// Echtes Chromium benutzen statt eines fehlenden Pfads.
    chromium: bool,
}

impl Lab {
    async fn new() -> Lab {
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        let env = Env::new();
        let mut settings = AppSettings::load(env.home.path()).unwrap();
        settings.ai_app.preview_enabled = true;
        settings.ai_app.redact_personal_data = false;
        settings.ai_app.provider_endpoints.insert(
            "openai".into(),
            ProviderEndpoint {
                timeout_seconds: 20,
                concurrent_requests: 1,
                base_url: Some(format!("http://{}/openai/v1", server.addr())),
                ..Default::default()
            },
        );
        settings.save(env.home.path()).unwrap();
        let site = common::site("ai/site").await;
        let mut cfg = CrawlConfig::default();
        cfg.speed.threads = 1;
        // Der Name des Segments steht in den gesendeten Fakten und wählt die Antwort des Mocks.
        cfg.segments.list = serde_json::from_value(json!([{
            "name": "MOCK-ID:m01-plan",
            "color": "#336699",
            "groups": [{"conditions": [{"field": "Address", "op": "contains", "value": "/"}]}]
        }]))
        .unwrap();
        std::fs::write(
            env.work.path().join("plan.osconfig"),
            cfg.to_osconfig_string().unwrap(),
        )
        .unwrap();
        Lab {
            env,
            mock,
            _server: server,
            site,
            chromium: false,
        }
    }

    /// Lab mit einem fertigen Crawl ohne Plan.
    async fn crawled() -> (Lab, PathBuf) {
        let lab = Lab::new().await;
        let run = lab.crawl(&[]).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let files = lab.env.crawl_files();
        assert_eq!(files.len(), 1, "{files:?}");
        let file = files[0].clone();
        (lab, file)
    }

    /// Lab mit einem Crawl, der den Plan der Vorlage `ai/audit/plan.json` enthält.
    async fn with_plan() -> (Lab, PathBuf) {
        let (lab, file) = Lab::crawled().await;
        let plan = std::fs::read_to_string(fixtures_root().join("ai/audit/plan.json")).unwrap();
        CrawlFile::open(&file, OpenMode::ReadWrite)
            .unwrap()
            .set_meta(os_model::ai::audit::PLAN_META_KEY, &plan)
            .unwrap();
        (lab, file)
    }

    async fn run(&self, args: &[&str]) -> Run {
        let mut cmd = self.env.command();
        cmd.args(args).env("OPENSPIDER_AI_KEY_OPENAI", KEY);
        if !self.chromium {
            cmd.env("OPENSPIDER_CHROMIUM", self.missing_chromium());
        }
        let run = tokio::task::spawn_blocking(move || Run::from_output(cmd.output().unwrap()))
            .await
            .unwrap();
        assert!(!run.dump().contains(KEY), "Schlüssel in der Ausgabe");
        run
    }

    async fn crawl(&self, extra: &[&str]) -> Run {
        let resolve = resolve(&self.site);
        let profile = self.env.work.path().join("plan.osconfig");
        let profile = profile.display().to_string();
        let base = ["--crawl", SITE, "--resolve", &resolve, "--config", &profile];
        self.run(&[&base[..], extra].concat()).await
    }

    async fn load(&self, file: &Path, extra: &[&str]) -> Run {
        let file = file.display().to_string();
        self.run(&[&["--load-crawl", &file][..], extra].concat())
            .await
    }

    fn missing_chromium(&self) -> String {
        self.env
            .work
            .path()
            .join("fehlt")
            .join("chromium")
            .display()
            .to_string()
    }

    /// Eigener Ausgabeordner je Lauf.
    fn out(&self, name: &str) -> (PathBuf, String) {
        let dir = self.env.work.path().join(format!("out-{name}"));
        let text = dir.display().to_string();
        (dir, text)
    }

    /// Abrufe der Website und Anfragen an den KI-Anbieter.
    fn traffic(&self) -> (usize, usize) {
        (
            self.site.requests().len(),
            self.mock
                .requests()
                .iter()
                .filter(|r| !r.path.starts_with("/__mock"))
                .count(),
        )
    }

    fn assert_nothing_happened(&self, run: &Run, what: &str) {
        assert_eq!(run.code, 2, "{what}: {}", run.dump());
        assert_eq!(
            self.traffic(),
            (0, 0),
            "{what}: Abrufe der Website, KI-Requests"
        );
        assert!(
            self.env.crawl_files().is_empty(),
            "{what}: Crawl-Datei angelegt"
        );
    }

    /// Exportiert den gespeicherten Plan; `None` = ohne `--export-format`. Prüft Exit-Code, Dateiname und dass nichts gesendet
    /// wird.
    async fn export(&self, file: &Path, format: Option<&str>) -> Vec<u8> {
        let before = self.traffic();
        let (dir, out) = self.out(&format!("export-{}", format.unwrap_or("standard")));
        let mut args = vec!["--save-report", PLAN, "--output-folder", &out, "--strict"];
        if let Some(f) = format {
            args.extend(["--export-format", f]);
        }
        let run = self.load(file, &args).await;
        assert_eq!(run.code, 0, "{format:?}: {}", run.dump());
        let name = format!("ai_action_plan.{}", format.unwrap_or("md"));
        assert_eq!(
            file_names(&dir),
            [name.as_str()],
            "{format:?}: {}",
            run.dump()
        );
        assert_eq!(self.traffic(), before, "{format:?}: Export sendet etwas");
        std::fs::read(dir.join(name)).unwrap()
    }
}

/// Zeilen der Ausgabe, die CSV als Format nennen (Dateinamen `….csv` zählen nicht).
fn csv_notice(run: &Run) -> bool {
    [&run.stdout, &run.stderr]
        .iter()
        .flat_map(|t| t.lines())
        .any(|l| l.to_lowercase().replace(".csv", "").contains("csv"))
}

// ---------------------------------------------------------------------------------------------------------------------
// Lesen der Formate
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Debug)]
enum Token {
    Open {
        name: String,
        attrs: BTreeMap<String, String>,
        empty: bool,
    },
    Close(String),
    Text(String),
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let end = rest.find(';').expect("maskiertes & endet mit ;");
        out.push(match &rest[..end] {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => '\u{a0}',
            n => {
                let n = n.strip_prefix('#').expect("bekannte Entität");
                let code = match n.strip_prefix('x') {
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

/// Zerlegt HTML oder XML; jedes rohe `<` beginnt ein Element, Attributwerte stehen in Anführungszeichen.
fn tokens(source: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut rest = source;
    while let Some(i) = rest.find('<') {
        if i > 0 {
            out.push(Token::Text(unescape(&rest[..i])));
        }
        rest = &rest[i + 1..];
        let mut quote: Option<char> = None;
        let end = rest
            .char_indices()
            .find(|(_, c)| match quote {
                Some(q) => {
                    if q == *c {
                        quote = None;
                    }
                    false
                }
                None => {
                    if matches!(c, '"' | '\'') {
                        quote = Some(*c);
                    }
                    *c == '>'
                }
            })
            .expect("Element endet")
            .0;
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if tag.starts_with(['?', '!']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            out.push(Token::Close(name.trim().to_string()));
            continue;
        }
        let empty = tag.ends_with('/');
        let tag = tag.trim_end_matches('/').trim();
        let (name, mut left) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let mut attrs = BTreeMap::new();
        loop {
            left = left.trim_start();
            if left.is_empty() {
                break;
            }
            let stop = left
                .find(|c: char| c == '=' || c.is_whitespace())
                .unwrap_or(left.len());
            let key = left[..stop].to_string();
            left = left[stop..].trim_start();
            let mut value = String::new();
            if let Some(v) = left.strip_prefix('=') {
                let v = v.trim_start();
                let q = v.chars().next().unwrap();
                assert!(matches!(q, '"' | '\''), "Attribut {key} ohne Anführung");
                let close = v[1..].find(q).unwrap();
                value = unescape(&v[1..=close]);
                left = &v[close + 2..];
            }
            assert_eq!(attrs.insert(key, value), None, "Attribut doppelt: {tag}");
        }
        // Inhalt von `style` ist kein Markup.
        let style = name == "style" && !empty;
        out.push(Token::Open {
            name: name.to_string(),
            attrs,
            empty,
        });
        if style {
            if let Some(close) = rest.find("</style") {
                out.push(Token::Text(rest[..close].to_string()));
                rest = &rest[close..];
            }
        }
    }
    if !rest.is_empty() {
        out.push(Token::Text(unescape(rest)));
    }
    out
}

/// Sichtbare Zeilen des HTML-Körpers, je Block eine.
fn html_lines(source: &str) -> Vec<String> {
    let body = &source[source.find("<body").expect("body")..];
    let mut lines = vec![String::new()];
    for t in tokens(body) {
        match t {
            Token::Text(t) => lines.last_mut().unwrap().push_str(&t),
            Token::Open { name, .. } | Token::Close(name) => {
                if !["span", "a", "strong", "em", "b", "i", "code"].contains(&name.as_str()) {
                    lines.push(String::new());
                }
            }
        }
    }
    clean(lines)
}

/// Sichtbare Zeilen des Markdown: ohne Überschriften-, Listen- und Tabellenzeichen und ohne Maskierung.
fn md_lines(source: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for line in source.lines() {
        let line = line.trim();
        if let Some(h) = line.strip_prefix('#') {
            lines.push(h.trim_start_matches('#').to_string());
        } else if line.starts_with('|') {
            if line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                continue;
            }
            let cells = line.replace("\\|", "\u{1}");
            lines.extend(cells.split('|').map(|c| c.replace('\u{1}', "|")));
        } else {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            let item = match line[digits..].strip_prefix(". ") {
                Some(item) if digits > 0 => item,
                _ => line.strip_prefix("- ").unwrap_or(line),
            };
            lines.push(item.to_string());
        }
    }
    clean(lines)
}

fn clean(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect()
}

/// Text ohne Formatzeichen: `%XX` aufgelöst, danach nur Buchstaben und Ziffern.
fn plain(text: &str) -> String {
    let b = text.as_bytes();
    let (mut bytes, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let code = (b[i] == b'%')
            .then(|| b.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        bytes.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    letters(&String::from_utf8_lossy(&bytes))
}

fn letters(text: &str) -> String {
    text.replace('ﬁ', "fi")
        .replace('ﬂ', "fl")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Zahlen in Textreihenfolge, mit Tausender- und Dezimalzeichen.
fn numbers(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .flat_map(|l| {
            l.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
                .map(|t| t.trim_matches(['.', ',']).to_string())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Zeilen von der Überschrift `from` bis vor die Überschrift `to`.
fn section(lines: &[String], from: &str, to: &str, format: &str) -> Vec<String> {
    let at = |head: &str| {
        lines
            .iter()
            .position(|l| l.trim() == head)
            .unwrap_or_else(|| panic!("{format}: Abschnitt {head} fehlt in {lines:#?}"))
    };
    lines[at(from)..at(to)].to_vec()
}

/// Hauptabschnitte des Markdown (Überschriften zweiter Ebene).
fn sections(md: &str) -> Vec<String> {
    md.lines()
        .filter_map(|l| l.strip_prefix("## "))
        .map(str::to_string)
        .collect()
}

/// Gleiche Maßnahmen, gleiche Reihenfolge, gleiche Zahlen wie im Markdown (Textvergleich nach Formatentfernung).
fn assert_same(md: &str, lines: &[String], format: &str) {
    let heads = sections(md);
    assert_eq!(heads.len(), 4, "Abschnitte nach AI-106: {heads:?}");
    let expected = md_lines(md);
    let text = |l: &[String]| plain(&section(l, &heads[2], &heads[3], format).join("\n"));
    assert_eq!(text(lines), text(&expected), "{format}: Maßnahmen");
    let decoded = |l: &[String]| -> Vec<String> {
        // Beispieladressen dürfen je Format verschieden maskiert sein (`%60` statt „`“).
        let l: Vec<String> = l.iter().filter(|l| !l.contains("://")).cloned().collect();
        numbers(&l)
    };
    assert_eq!(decoded(lines), decoded(&expected), "{format}: Zahlen");
}

/// Werte der Vorlage `ai/audit/plan.json` in der vorgegebenen Reihenfolge der Maßnahmen.
fn assert_fixture_plan(lines: &[String], format: &str) {
    let text = letters(&lines.join("\n"));
    let mut from = 0;
    for mark in [
        "https://www.example.com/",
        "2026-12-20",
        "openai/gpt-6-luna",
        "Kurzfazit",
        "Zuerst die Titel: 1.237 Seiten (12,5 %) haben keinen.",
        "Kennzahlen",
        "9.896",
        "Titel <script>alert(1)</script> ergänzen",
        "1.237",
        "12,5",
        "1.200",
        "4.500",
        "Vorlage *prüfen*",
        "1.237 Titel schreiben",
        "H1: Missing",
        "Seiten ohne H1.",
        "H1 ergänzen.",
        "Anhang",
        "KI-formuliert, Zahlen aus Crawl-Daten",
    ] {
        let at = text[from..].find(&letters(mark));
        from += at
            .unwrap_or_else(|| panic!("{format}: {mark} fehlt oder steht falsch: {lines:#?}"))
            + letters(mark).len();
    }
    assert!(!text.contains("countpage"), "{format}: Platzhalter");
}

/// AI-107: keine `http(s)://`-Referenzen in `src`/`href` außer Links auf die Website selbst.
fn assert_self_contained(html: &str, site: &str) {
    let mut style = false;
    for t in tokens(html) {
        match t {
            Token::Open { name, attrs, .. } => {
                style = name == "style";
                for (key, value) in &attrs {
                    let v = value.trim().to_lowercase();
                    let external = v.contains("http://") || v.contains("https://");
                    match key.to_lowercase().as_str() {
                        "href" if name == "a" => assert!(
                            (!external && !v.starts_with("//")) || value.starts_with(site),
                            "Link nach außen: {value}"
                        ),
                        "src" | "srcset" | "href" | "xlink:href" | "data" | "poster" | "action"
                        | "background" | "style" => {
                            assert!(
                                !external && !v.starts_with("//"),
                                "<{name} {key}={value}> lädt extern"
                            );
                        }
                        _ => {}
                    }
                }
                assert!(name != "script", "Skript im HTML");
            }
            Token::Text(css) if style => {
                assert!(
                    !css.contains("@import") && !css.contains("//"),
                    "Styles laden extern: {css}"
                );
            }
            Token::Text(_) => {}
            Token::Close(_) => style = false,
        }
    }
}

// ---- Word ----

type Parts = BTreeMap<String, Vec<u8>>;

/// Teile des Pakets; jeder Name kommt nur einmal vor.
fn unzip(bytes: &[u8]) -> Parts {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("ZIP-Paket");
    let mut parts = Parts::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().expect("Name des Teils").into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).expect("Teil lesbar");
        assert!(parts.insert(name.clone(), data).is_none(), "doppelt {name}");
    }
    parts
}

/// Wohlgeformtes XML: ein Wurzelelement, alles in der richtigen Reihenfolge geschlossen.
fn xml(parts: &Parts, name: &str) -> Vec<Token> {
    let bytes = parts
        .get(name)
        .unwrap_or_else(|| panic!("{name} fehlt: {:?}", parts.keys()));
    let text = std::str::from_utf8(bytes).unwrap_or_else(|_| panic!("{name}: kein UTF-8"));
    let tokens = tokens(text.trim_start_matches('\u{feff}'));
    let (mut open, mut roots) = (Vec::new(), 0);
    for t in &tokens {
        match t {
            Token::Open { name, empty, .. } => {
                roots += usize::from(open.is_empty());
                if !empty {
                    open.push(name.clone());
                }
            }
            Token::Close(end) => assert_eq!(open.pop().as_ref(), Some(end), "{name}"),
            Token::Text(t) => assert!(!open.is_empty() || t.trim().is_empty(), "{name}: {t}"),
        }
    }
    assert_eq!((open.len(), roots), (0, 1), "{name}: nicht wohlgeformt");
    tokens
}

fn elements<'a>(
    tokens: &'a [Token],
    wanted: &'a str,
) -> impl Iterator<Item = &'a BTreeMap<String, String>> {
    tokens.iter().filter_map(move |t| match t {
        Token::Open { name, attrs, .. } if name == wanted => Some(attrs),
        _ => None,
    })
}

/// Paketstruktur nach OPC: Inhaltstypen für alle Teile, Beziehungen mit vorhandenen Zielen, verwendete Beziehungen definiert.
fn assert_package(parts: &Parts) {
    const TYPES: &str = "[Content_Types].xml";
    let types = xml(parts, TYPES);
    let defaults: BTreeSet<String> = elements(&types, "Default")
        .map(|a| a["Extension"].to_lowercase())
        .collect();
    let overrides: BTreeMap<String, String> = elements(&types, "Override")
        .map(|a| {
            (
                a["PartName"].trim_start_matches('/').to_string(),
                a["ContentType"].clone(),
            )
        })
        .collect();
    for name in overrides.keys() {
        assert!(parts.contains_key(name), "Inhaltstyp ohne Teil: {name}");
    }
    assert_eq!(
        overrides.get("word/document.xml").map(String::as_str),
        Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml")
    );
    for name in parts.keys().filter(|n| *n != TYPES) {
        let ext = name.rsplit('.').next().unwrap().to_lowercase();
        assert!(
            overrides.contains_key(name) || defaults.contains(&ext),
            "{name} ohne Inhaltstyp"
        );
        if ext == "xml" || ext == "rels" {
            xml(parts, name);
        }
    }
    let mut document = None;
    for name in parts.keys().filter(|n| n.ends_with(".rels")) {
        // `word/_rels/document.xml.rels` gehört zu `word/document.xml`.
        let base = name.split("_rels/").next().unwrap();
        let mut ids = BTreeSet::new();
        for rel in elements(&xml(parts, name), "Relationship") {
            assert!(ids.insert(rel["Id"].clone()), "{name}: Id doppelt");
            if rel.get("TargetMode").is_some_and(|m| m == "External") {
                assert!(
                    rel["Type"].ends_with("/hyperlink"),
                    "{name}: externe Ressource {rel:?}"
                );
                continue;
            }
            let target = match rel["Target"].strip_prefix('/') {
                Some(absolute) => absolute.to_string(),
                None => {
                    let mut path: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
                    for step in rel["Target"].split('/') {
                        match step {
                            ".." => {
                                path.pop();
                            }
                            "." => {}
                            s => path.push(s),
                        }
                    }
                    path.join("/")
                }
            };
            assert!(parts.contains_key(&target), "{name}: Ziel {target} fehlt");
            if name == "_rels/.rels" && rel["Type"].ends_with("/officeDocument") {
                document = Some(target);
            }
        }
        let source = name.replace("_rels/", "").replace(".rels", "");
        if source.is_empty() || !parts.contains_key(&source) {
            continue;
        }
        for t in xml(parts, &source) {
            if let Token::Open { attrs, .. } = t {
                for key in ["r:id", "r:embed", "r:link"] {
                    if let Some(id) = attrs.get(key) {
                        assert!(ids.contains(id), "{source}: Beziehung {id} fehlt");
                    }
                }
            }
        }
    }
    assert_eq!(document.as_deref(), Some("word/document.xml"));
}

#[derive(Debug, Default, Clone)]
struct Paragraph {
    /// Name der Formatvorlage in Kleinbuchstaben (`heading 1`); leer ohne Vorlage.
    style: String,
    text: String,
}

/// Absätze mit dem Namen ihrer in `word/styles.xml` definierten Formatvorlage.
fn paragraphs(parts: &Parts) -> Vec<Paragraph> {
    let styles = style_names(parts, "paragraph");
    let mut out = Vec::new();
    let (mut p, mut text) = (Paragraph::default(), false);
    for t in xml(parts, "word/document.xml") {
        match t {
            Token::Open { name, attrs, empty } => match name.as_str() {
                "w:p" => p = Paragraph::default(),
                "w:pStyle" => {
                    let id = &attrs["w:val"];
                    p.style = styles
                        .get(id)
                        .unwrap_or_else(|| panic!("Formatvorlage {id} nicht definiert"))
                        .clone();
                }
                "w:t" => text = !empty,
                "w:br" | "w:tab" => p.text.push(' '),
                _ => {}
            },
            Token::Text(t) if text => p.text.push_str(&t),
            Token::Text(_) => {}
            Token::Close(name) => match name.as_str() {
                "w:t" => text = false,
                "w:p" => out.push(std::mem::take(&mut p)),
                _ => {}
            },
        }
    }
    out
}

/// Formatvorlagen einer Art: Kennung → Name in Kleinbuchstaben.
fn style_names(parts: &Parts, kind: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut current = None;
    for t in xml(parts, "word/styles.xml") {
        if let Token::Open { name, attrs, .. } = t {
            if name == "w:style" {
                current = (attrs.get("w:type").map(String::as_str) == Some(kind))
                    .then(|| attrs["w:styleId"].clone());
            } else if name == "w:name" {
                if let Some(id) = current.take() {
                    out.insert(id, attrs["w:val"].to_lowercase());
                }
            }
        }
    }
    out
}

fn docx_lines(parts: &Parts) -> Vec<String> {
    clean(paragraphs(parts).into_iter().map(|p| p.text).collect())
}

/// `Heading 1` und `Heading 2` sind definiert und in Gebrauch, jeder Hauptabschnitt trägt eine davon.
fn assert_headings(parts: &Parts, heads: &[String]) {
    let paragraphs = paragraphs(parts);
    for style in ["heading 1", "heading 2"] {
        assert!(
            paragraphs
                .iter()
                .any(|p| p.style == style && !p.text.trim().is_empty()),
            "{style} nicht verwendet: {paragraphs:#?}"
        );
    }
    for head in heads {
        assert!(
            paragraphs
                .iter()
                .any(|p| p.text.trim() == head
                    && ["heading 1", "heading 2"].contains(&p.style.as_str())),
            "{head} ist keine Überschrift: {paragraphs:#?}"
        );
    }
}

// ---- PDF ----

/// Text eines PDF; ein unlesbares PDF oder eines ohne Text ist ein Fehler.
fn pdf_text(bytes: &[u8]) -> String {
    assert!(bytes.starts_with(b"%PDF-"));
    let mut cfg = CrawlConfig::default();
    cfg.pdf.store = true;
    let r = os_parse::pdf::parse(bytes, &os_parse::ParseConfig::from_crawl_config(&cfg));
    assert_eq!(r.error, None);
    r.text.expect("durchsuchbarer Text")
}

/// Titel der Lesezeichen (`/Title` als Klartext oder UTF-16).
fn bookmarks(bytes: &[u8]) -> Vec<String> {
    let raw: String = bytes.iter().map(|b| char::from(*b)).collect();
    assert!(raw.contains("/Outlines"), "PDF ohne Lesezeichen");
    raw.split("/Title")
        .skip(1)
        .filter_map(|t| {
            let t = t.trim_start();
            if let Some(hex) = t.strip_prefix('<') {
                let units: Vec<u16> = hex.as_bytes()[..hex.find('>')?]
                    .chunks(4)
                    .filter_map(|c| u16::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
                    .filter(|u| *u != 0xfeff)
                    .collect();
                return Some(String::from_utf16_lossy(&units));
            }
            let t = t.strip_prefix('(')?;
            Some(t[..t.find(')')?].to_string())
        })
        .collect()
}

/// Durchsuchbarer Text mit denselben Zeilen in derselben Reihenfolge wie im Markdown, Lesezeichen je Hauptabschnitt.
fn assert_pdf(md: &str, bytes: &[u8]) {
    let heads = sections(md);
    assert_eq!(heads.len(), 4, "{heads:?}");
    let text = letters(&pdf_text(bytes));
    let mut from = 0;
    // Adressen sind je Format verschieden maskiert und zählen hier nicht.
    for line in md_lines(md).iter().filter(|l| !l.contains("://")) {
        let wanted = letters(line);
        let at = text[from..].find(&wanted);
        from += at.unwrap_or_else(|| panic!("PDF: „{line}“ fehlt oder steht falsch in {text}"))
            + wanted.len();
    }
    let marks = bookmarks(bytes);
    let found: Vec<&String> = marks.iter().filter(|m| heads.contains(m)).collect();
    assert_eq!(found, heads.iter().collect::<Vec<_>>(), "{marks:?}");
}

// ---------------------------------------------------------------------------------------------------------------------
// Inhalt der Formate
// ---------------------------------------------------------------------------------------------------------------------

// spec: AI-107 [M4]
// spec: OUT-194 [M4]
// spec: OUT-008
// acceptance: independent
// Vorhandener Plan: ohne Format entsteht `ai_action_plan.md` wie die Golden-Datei, ausdrücklich `md` ist dasselbe. HTML und Word
// enthalten dieselben Maßnahmen, Reihenfolge und Zahlen. Dateinamen nach OUT-008 ohne Datum; kein Export sendet etwas.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_format_has_the_same_actions_order_and_numbers() {
    let (lab, file) = Lab::with_plan().await;
    let golden = std::fs::read_to_string(
        fixtures_root()
            .parent()
            .unwrap()
            .join("golden/ai/action-plan.md"),
    )
    .unwrap()
    .replace("\r\n", "\n");
    let standard = String::from_utf8(lab.export(&file, None).await).unwrap();
    assert_eq!(standard, golden);
    let md = String::from_utf8(lab.export(&file, Some("md")).await).unwrap();
    assert_eq!(md, standard, "`md` ist der Standard");
    assert_fixture_plan(&md_lines(&md), "Markdown");

    let html = String::from_utf8(lab.export(&file, Some("html")).await).unwrap();
    let lines = html_lines(&html);
    assert_fixture_plan(&lines, "HTML");
    assert_same(&md, &lines, "HTML");

    let lines = docx_lines(&unzip(&lab.export(&file, Some("docx")).await));
    assert_fixture_plan(&lines, "Word");
    assert_same(&md, &lines, "Word");
}

// spec: AI-107 [M4]
// acceptance: independent
// Eigenständiges HTML: eingebettete Styles, keine externen Ressourcen, Links nur auf die Website selbst.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn html_loads_no_external_resources() {
    let (lab, file) = Lab::with_plan().await;
    let html = String::from_utf8(lab.export(&file, Some("html")).await).unwrap();
    assert!(html
        .trim_start()
        .to_lowercase()
        .starts_with("<!doctype html"));
    assert!(html.contains("<style"), "Styles sind eingebettet");
    assert_self_contained(&html, "https://www.example.com/");
}

// spec: AI-107 [M4]
// acceptance: independent
// Word: gültige Paketstruktur; Überschriften, Tabellen und Aufzählungen als echte, definierte Formatvorlagen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn docx_is_a_valid_package_with_word_styles() {
    let (lab, file) = Lab::with_plan().await;
    let parts = unzip(&lab.export(&file, Some("docx")).await);
    assert_package(&parts);
    let heads = ["Kurzfazit", "Kennzahlen", "Maßnahmen", "Anhang"].map(String::from);
    assert_headings(&parts, &heads);

    let paragraphs = paragraphs(&parts);
    for item in ["Vorlage *prüfen*", "H1 ergänzen."] {
        assert!(
            paragraphs
                .iter()
                .any(|p| p.text.contains(item) && p.style.starts_with("list")),
            "Schritt „{item}“ ohne Listen-Formatvorlage: {paragraphs:#?}"
        );
    }
    let document = xml(&parts, "word/document.xml");
    let tables = elements(&document, "w:tbl").count();
    assert!(tables >= 2, "Kopfbereich und Kennzahlen: {tables} Tabellen");
    let known = style_names(&parts, "table");
    let used: Vec<&String> = elements(&document, "w:tblStyle")
        .map(|a| &a["w:val"])
        .collect();
    assert_eq!(used.len(), tables, "Tabelle ohne Formatvorlage");
    for id in used {
        assert!(known.contains_key(id), "Tabellenvorlage {id} fehlt");
    }
}

// spec: AI-107 [M4]
// spec: AI-022 [M4]
// spec: OUT-195
// acceptance: independent
// Plan im selben Aufruf erstellen und als Word speichern (Chromium fehlt und wird dafür nicht gebraucht). Der gespeicherte Plan
// ergibt danach in jedem Format dieselben Maßnahmen, ohne neue Requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_plan_is_saved_in_the_requested_format() {
    let lab = Lab::new().await;
    let (dir, out) = lab.out("neu");
    let save = [
        "--strict",
        "--save-report",
        PLAN,
        "--export-format",
        "docx",
        "--output-folder",
        &out,
    ];
    let run = lab.crawl(&[&SUMMARY[..], &save].concat()).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(file_names(&dir), ["ai_action_plan.docx"]);
    assert!(lab.traffic().1 > 0, "Plan ohne KI-Request: {}", run.dump());
    let parts = unzip(&std::fs::read(dir.join("ai_action_plan.docx")).unwrap());

    let file = lab.env.crawl_files().remove(0);
    let md = String::from_utf8(lab.export(&file, None).await).unwrap();
    let html = String::from_utf8(lab.export(&file, Some("html")).await).unwrap();
    assert_package(&parts);
    assert_headings(&parts, &sections(&md));
    assert_same(&md, &docx_lines(&parts), "Word");
    assert_same(&md, &html_lines(&html), "HTML");
    assert_self_contained(&html, SITE);

    // Reihenfolge und Titel stammen aus dem gespeicherten Plan.
    let plan: Value = serde_json::from_str(
        &CrawlFile::open(&file, OpenMode::ReadOnly)
            .unwrap()
            .get_meta(os_model::ai::audit::PLAN_META_KEY)
            .unwrap()
            .expect("Plan in der Crawl-Datei"),
    )
    .unwrap();
    let titles: Vec<String> = plan["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| letters(a["title"].as_str().unwrap()))
        .collect();
    assert!(titles.len() >= 2, "{titles:?}");
    let shown: Vec<String> = md
        .lines()
        .filter_map(|l| l.strip_prefix("### "))
        .map(|l| letters(l.split_once(". ").unwrap().1))
        .collect();
    assert_eq!(shown, titles);
}

// spec: AI-107 [M4]
// spec: OUT-195
// spec: OUT-008
// acceptance: independent
// Rendering-Test mit echtem Chromium; ohne Chromium schlägt er fehl. Vorhandener Plan als PDF: durchsuchbarer Text mit denselben
// Maßnahmen und Zahlen, Lesezeichen je Hauptabschnitt, Dateiname `ai_action_plan.pdf`; im selben Aufruf bleibt der andere Export CSV.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_pdf_has_searchable_text_and_bookmarks() {
    let (mut lab, file) = Lab::with_plan().await;
    lab.chromium = true;
    let md = String::from_utf8(lab.export(&file, None).await).unwrap();
    let pdf = lab.export(&file, Some("pdf")).await;
    assert_pdf(&md, &pdf);

    let (dir, out) = lab.out("gemischt");
    let run = lab
        .load(
            &file,
            &[
                "--save-report",
                BOTH,
                "--export-format",
                "pdf",
                "--output-folder",
                &out,
            ],
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(
        file_names(&dir),
        ["ai_action_plan.pdf", "crawl_overview.csv"]
    );
    assert!(csv_notice(&run), "{}", run.dump());
}

// spec: AI-107 [M4]
// spec: AI-022 [M4]
// acceptance: independent
// Rendering-Test mit echtem Chromium: Crawl, Plan und PDF in einem Aufruf.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_a_new_plan_is_saved_as_pdf() {
    let mut lab = Lab::new().await;
    lab.chromium = true;
    let (dir, out) = lab.out("neu");
    let save = [
        "--strict",
        "--save-report",
        PLAN,
        "--export-format",
        "pdf",
        "--output-folder",
        &out,
    ];
    let run = lab.crawl(&[&SUMMARY[..], &save].concat()).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(file_names(&dir), ["ai_action_plan.pdf"]);
    let pdf = std::fs::read(dir.join("ai_action_plan.pdf")).unwrap();
    let file = lab.env.crawl_files().remove(0);
    let md = String::from_utf8(lab.export(&file, None).await).unwrap();
    assert_pdf(&md, &pdf);
}

// ---------------------------------------------------------------------------------------------------------------------
// Formatwahl
// ---------------------------------------------------------------------------------------------------------------------

// spec: OUT-195
// spec: OUT-194 [M4]
// acceptance: independent
// Klarstellung 28.12.2026: Ein Dokumentformat gilt nur für den Plan, alle anderen Exporte bleiben CSV, und die Ausgabe weist
// darauf hin. Ohne andere Exporte gibt es keinen Hinweis.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_document_format_leaves_other_exports_as_csv() {
    let (lab, file) = Lab::with_plan().await;
    for format in ["md", "html", "docx"] {
        let (dir, out) = lab.out(&format!("gemischt-{format}"));
        let args = [
            "--save-report",
            BOTH,
            "--export-tabs",
            "Internal:All",
            "--export-format",
            format,
            "--output-folder",
            &out,
        ];
        let run = lab.load(&file, &args).await;
        assert_eq!(run.code, 0, "{format}: {}", run.dump());
        let plan = format!("ai_action_plan.{format}");
        assert_eq!(
            file_names(&dir),
            [plan.as_str(), "crawl_overview.csv", "internal_all.csv"],
            "{format}"
        );
        for name in ["crawl_overview.csv", "internal_all.csv"] {
            assert!(read_csv(&dir.join(name)).len() > 1, "{format}: {name}");
        }
        assert!(csv_notice(&run), "{format}: kein Hinweis: {}", run.dump());

        let (_, out) = lab.out(&format!("allein-{format}"));
        let args = [
            "--save-report",
            PLAN,
            "--export-format",
            format,
            "--output-folder",
            &out,
        ];
        let run = lab.load(&file, &args).await;
        assert_eq!(run.code, 0, "{format}: {}", run.dump());
        assert!(
            !csv_notice(&run),
            "{format}: Hinweis ohne Anlass: {}",
            run.dump()
        );
    }
}

// spec: OUT-195
// spec: OUT-194 [M4]
// acceptance: independent
// Klarstellung 28.12.2026: Ein Tabellenformat gilt nur für die anderen Exporte, der Plan bleibt Markdown; auch wenn der Plan der
// einzige Export ist.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_table_format_leaves_the_plan_as_markdown() {
    let (lab, file) = Lab::with_plan().await;
    let standard = lab.export(&file, None).await;
    for (format, reports, other) in [
        ("xlsx", BOTH, Some("crawl_overview.xlsx")),
        ("csv", BOTH, Some("crawl_overview.csv")),
        ("xlsx", PLAN, None),
        ("csv", PLAN, None),
    ] {
        let what = format!("{format} {reports}");
        let (dir, out) = lab.out(&format!("{format}-{}", other.is_some()));
        let args = [
            "--save-report",
            reports,
            "--export-format",
            format,
            "--output-folder",
            &out,
        ];
        let run = lab.load(&file, &args).await;
        assert_eq!(run.code, 0, "{what}: {}", run.dump());
        let mut expected = vec!["ai_action_plan.md"];
        expected.extend(other);
        assert_eq!(file_names(&dir), expected, "{what}");
        let plan = std::fs::read(dir.join("ai_action_plan.md")).unwrap();
        assert_eq!(plan, standard, "{what}");
        if other == Some("crawl_overview.xlsx") {
            assert!(read_xlsx(&dir.join("crawl_overview.xlsx")).len() > 1);
        }
    }
}

// spec: OUT-195
// spec: OUT-204
// acceptance: independent
// Klarstellung 28.12.2026: Eines der vier Dokumentformate ohne den Report `AI:Action Plan` → Exit-Code 2 vor dem Crawl; ebenso bei
// einem gespeicherten Crawl, ohne Datei.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn document_formats_need_the_action_plan() {
    let lab = Lab::new().await;
    let (dir, out) = lab.out("ohne-plan");
    let others: [&[&str]; 3] = [
        &["--save-report", "Crawl Overview"],
        &["--export-tabs", "Internal:All"],
        &["--bulk-export", "Links:All Inlinks"],
    ];
    for format in DOCUMENTS {
        for other in others {
            let args = [
                &["--export-format", format, "--output-folder", &out][..],
                other,
            ]
            .concat();
            let run = lab.crawl(&args).await;
            lab.assert_nothing_happened(&run, &format!("{format} {other:?}"));
            assert!(run.stderr.contains(format), "{}", run.dump());
            assert!(file_names(&dir).is_empty(), "{format} {other:?}");
        }
    }

    let (lab, file) = Lab::with_plan().await;
    let (dir, out) = lab.out("ohne-plan");
    for format in DOCUMENTS {
        let args = [
            "--export-format",
            format,
            "--save-report",
            "Crawl Overview",
            "--output-folder",
            &out,
        ];
        let run = lab.load(&file, &args).await;
        assert_eq!(run.code, 2, "{format}: {}", run.dump());
        assert!(file_names(&dir).is_empty(), "{format}");
    }
}

// spec: OUT-195
// spec: OUT-204
// acceptance: independent
// Unbekanntes Format → Exit-Code 2 mit Liste gültiger Werte; `gsheet` ohne Konto → Exit-Code 2. Beides vor dem Crawl und vor dem
// ersten KI-Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_formats_and_sheets_without_account_end_before_the_crawl() {
    let lab = Lab::new().await;
    let (dir, out) = lab.out("falsch");
    for (format, reports) in [
        ("odt", PLAN),
        ("markdown", BOTH),
        ("odt", "Crawl Overview"),
        ("gsheet", BOTH),
    ] {
        let what = format!("{format} {reports}");
        let save = [
            "--save-report",
            reports,
            "--export-format",
            format,
            "--output-folder",
            &out,
        ];
        let run = lab.crawl(&[&SUMMARY[..], &save].concat()).await;
        lab.assert_nothing_happened(&run, &what);
        assert!(file_names(&dir).is_empty(), "{what}");
        if format != "gsheet" {
            let words: BTreeSet<&str> = run
                .stderr
                .split(|c: char| !c.is_ascii_alphanumeric())
                .collect();
            for valid in [&["csv", "xls", "xlsx", "gsheet"][..], &DOCUMENTS[..]].concat() {
                assert!(
                    words.contains(valid),
                    "{what}: {valid} fehlt: {}",
                    run.dump()
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Fehlendes Chromium
// ---------------------------------------------------------------------------------------------------------------------

// spec: OUT-195
// spec: AI-022 [M4]
// spec: OUT-207
// acceptance: independent
// Klarstellung 28.12.2026: PDF, Plan soll erst entstehen, Chromium fehlt → Exit-Code 2 vor dem ersten Abruf mit Hinweis auf
// `--install-browser`. Gleich, ob der fehlende Pfad aus der Umgebung oder aus dem Profil stammt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_pdf_without_chromium_ends_before_the_first_request() {
    let lab = Lab::new().await;
    let (dir, out) = lab.out("pdf");
    let path = format!("rendering.chromium_path={}", lab.missing_chromium());
    for (reports, set) in [(PLAN, false), (BOTH, false), (PLAN, true)] {
        let what = format!("{reports}, Pfad im Profil: {set}");
        let save = [
            "--save-report",
            reports,
            "--export-format",
            "pdf",
            "--output-folder",
            &out,
        ];
        let mut args = [&SUMMARY[..], &save].concat();
        if set {
            args.extend(["--set", &path]);
        }
        let run = lab.crawl(&args).await;
        lab.assert_nothing_happened(&run, &what);
        assert!(
            run.stderr.contains("--install-browser"),
            "{what}: {}",
            run.dump()
        );
        assert!(file_names(&dir).is_empty(), "{what}");
    }
}

// spec: OUT-195
// spec: AI-022 [M4]
// acceptance: independent
// Dasselbe bei einem gespeicherten Crawl ohne Plan: Exit-Code 2 mit Hinweis, kein KI-Request, kein Plan in der Datei.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_crawl_without_chromium_sends_no_ai_request_for_a_pdf() {
    let (lab, file) = Lab::crawled().await;
    let before = lab.traffic();
    let (dir, out) = lab.out("pdf");
    let save = [
        "--save-report",
        PLAN,
        "--export-format",
        "pdf",
        "--output-folder",
        &out,
    ];
    let run = lab.load(&file, &[&SUMMARY[..], &save].concat()).await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(run.stderr.contains("--install-browser"), "{}", run.dump());
    assert_eq!(lab.traffic(), before, "{}", run.dump());
    assert!(file_names(&dir).is_empty());
    let plan = CrawlFile::open(&file, OpenMode::ReadOnly)
        .unwrap()
        .get_meta(os_model::ai::audit::PLAN_META_KEY)
        .unwrap();
    assert_eq!(plan, None);
}

// spec: OUT-195
// spec: OUT-204
// acceptance: independent
// Klarstellung 28.12.2026: Vorhandener Plan, Chromium fehlt → Exportfehler (Exit-Code 4) ohne PDF-Datei und ohne Request. OUT-204:
// Nur dieser Export ist gescheitert, der andere liegt vor; die letzte Zeile auf stderr nennt den Exit-Code.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_existing_plan_without_chromium_is_an_export_error() {
    let (lab, file) = Lab::with_plan().await;
    let before = lab.traffic();
    for (reports, files) in [(PLAN, vec![]), (BOTH, vec!["crawl_overview.csv"])] {
        let (dir, out) = lab.out(&format!("pdf-{}", files.len()));
        let args = [
            "--save-report",
            reports,
            "--export-format",
            "pdf",
            "--output-folder",
            &out,
        ];
        let run = lab.load(&file, &args).await;
        assert_eq!(run.code, 4, "{reports}: {}", run.dump());
        assert_eq!(file_names(&dir), files, "{reports}: {}", run.dump());
        assert!(run.last_line().contains('4'), "{reports}: {}", run.dump());
    }
    assert_eq!(lab.traffic(), before);
}

// ---------------------------------------------------------------------------------------------------------------------
// Crawl ohne Plan
// ---------------------------------------------------------------------------------------------------------------------

// spec: OUT-194 [M4]
// spec: OUT-195
// acceptance: independent
// Ohne KI-Lauf im Crawl gilt in jedem Format die Voraussetzungsregel: Warnung mit Namen des Reports, kein Abbruch, Exit-Code 0, mit
// `--strict` 4; kein KI-Request. Die übrigen Exporte entstehen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_without_a_plan_is_a_warning_in_every_format() {
    let (lab, file) = Lab::crawled().await;
    for format in [None, Some("md"), Some("html"), Some("docx")] {
        for (strict, code) in [(false, 0), (true, 4)] {
            let (dir, out) = lab.out(&format!("{}-{strict}", format.unwrap_or("standard")));
            let mut args = vec!["--save-report", BOTH, "--output-folder", &out];
            args.extend(format.iter().flat_map(|f| ["--export-format", *f]));
            args.extend(strict.then_some("--strict"));
            let run = lab.load(&file, &args).await;
            assert_eq!(run.code, code, "{format:?}: {}", run.dump());
            assert!(run.stderr.contains(PLAN), "{format:?}: {}", run.dump());
            assert!(
                file_names(&dir).contains(&"crawl_overview.csv".to_string()),
                "{format:?}: {}",
                run.dump()
            );
        }
    }
    assert_eq!(lab.traffic().1, 0, "KI-Request ohne Auftrag");
}

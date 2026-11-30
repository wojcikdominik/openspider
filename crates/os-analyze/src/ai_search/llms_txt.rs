//! llms.txt / llms-full.txt erkennen und prüfen (AI-123; M4-S02).
//!
//! * [`check_llms`] prüft den Inhalt einer `llms.txt` gegen das öffentliche llms.txt-Format (Markdown): genau eine H1
//!   als erste Überschrift, optional ein Blockzitat und Fließtext, danach Abschnitte mit H2-Überschrift und Linklisten
//!   `- [Titel](URL)` mit optionalem `: Beschreibung`; `## Optional` kennzeichnet verzichtbare Links.
//! * [`check_full`] prüft eine `llms-full.txt` auf Größe, Kodierung und Markdown-Grundstruktur.
//! * [`LinkCheck`]/[`LlmsFile::summarize`] zählen die verlinkten URLs (defekt, nicht indexierbar, extern); die
//!   Zustände kommen aus den Crawl-Daten ([`crawled_link`]) oder aus dem Abruf durch den Aufrufer.
//! * [`save`]/[`load`] speichern das Ergebnis in der Crawl-Datei (`crawl_meta[`[`META_KEY`]`]`) und setzen die
//!   Marken der vier llms.txt-Filter an der Host-Zeile ([`LLMS_FILTERS`]).
//!
//! Abgerufen wird in `os-app` (Command `ai.searchRun`): je internem Host einmal `/llms.txt` und `/llms-full.txt` mit
//! dem Crawl-User-Agent, robots.txt-Modus des Crawls und dem Rate-Limit des Fetchers. Eine fehlende Datei ist kein
//! Issue (08 Offene Punkte 5), nur der Filter `Missing llms.txt`.

use std::collections::{BTreeMap, BTreeSet};

use os_store::{queries, StoreError};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

/// Schlüssel in `crawl_meta`.
pub const META_KEY: &str = "ai_search.llms_txt";
/// Version des gespeicherten Formats.
pub const SCHEMA: u32 = 1;
/// Pfad der llms.txt.
pub const LLMS_PATH: &str = "/llms.txt";
/// Pfad der llms-full.txt.
pub const LLMS_FULL_PATH: &str = "/llms-full.txt";
/// Speicherschutz: höchstens so viele Bytes werden gelesen (AI-123: 50 MB).
pub const READ_LIMIT_BYTES: u64 = 50 * 1024 * 1024;
/// Standard der Größenwarnung für `llms-full.txt` (AI-123: 10 MB).
pub const DEFAULT_SIZE_WARNING_BYTES: u64 = 10 * 1024 * 1024;

/// Spalten des Bereichs „llms.txt“ im Tab „AI Search“ (kanonische Namen, AI-123 „Ausgabe“).
pub const AREA_COLUMNS: [&str; 14] = [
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
];

/// Filter des Tabs „AI Search“ zu llms.txt mit ihrer Marke in `url_flags` (an der Host-Zeile, siehe [`host_row`]) und
/// dem SQL-Prädikat über `u`; der Tab (`tabs::ai_search`) verwendet sie (M4-S02b, Klärung K4-77).
pub const LLMS_FILTERS: [(&str, &str, &str); 4] = [
    (
        "Missing llms.txt",
        FLAG_MISSING,
        "EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'ai_llms_missing')",
    ),
    (
        "Invalid llms.txt",
        FLAG_INVALID,
        "EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'ai_llms_invalid')",
    ),
    (
        "llms.txt With Broken Links",
        FLAG_BROKEN,
        "EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'ai_llms_broken_links')",
    ),
    (
        "llms.txt Links To Non-Indexable",
        FLAG_NON_INDEXABLE,
        "EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'ai_llms_non_indexable_links')",
    ),
];

/// Marke: Host ohne llms.txt.
pub const FLAG_MISSING: &str = "ai_llms_missing";
/// Marke: llms.txt mit Fehlern.
pub const FLAG_INVALID: &str = "ai_llms_invalid";
/// Marke: llms.txt mit defekten Links.
pub const FLAG_BROKEN: &str = "ai_llms_broken_links";
/// Marke: llms.txt mit Links auf nicht indexierbare URLs.
pub const FLAG_NON_INDEXABLE: &str = "ai_llms_non_indexable_links";

const FLAGS: [&str; 4] = [FLAG_MISSING, FLAG_INVALID, FLAG_BROKEN, FLAG_NON_INDEXABLE];

/// Welche Datei.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileKind {
    #[serde(rename = "llms.txt")]
    Llms,
    #[serde(rename = "llms-full.txt")]
    LlmsFull,
}

impl FileKind {
    /// Dateiname (Spalte `File`).
    pub fn as_str(self) -> &'static str {
        match self {
            FileKind::Llms => "llms.txt",
            FileKind::LlmsFull => "llms-full.txt",
        }
    }

    /// Pfad auf dem Host.
    pub fn path(self) -> &'static str {
        match self {
            FileKind::Llms => LLMS_PATH,
            FileKind::LlmsFull => LLMS_FULL_PATH,
        }
    }
}

/// Befundcode (AI-123).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// Keine H1.
    MissingH1,
    /// Mehr als eine H1.
    MultipleH1,
    /// Eine Überschrift steht vor der H1.
    H1NotFirst,
    /// H3 oder tiefer als Abschnittsüberschrift.
    HeadingLevel,
    /// Listeneintrag ohne Markdown-Link.
    InvalidLinkItem,
    /// Abschnitt ohne Link.
    EmptySection,
    /// Kein gültiges UTF-8.
    NotUtf8,
    /// Die Datei beginnt mit `<!doctype` oder `<html`.
    HtmlInsteadOfMarkdown,
    /// `llms-full.txt` über der Größenwarnung.
    LargeFile,
}

impl Code {
    /// Kanonischer Code, z. B. `missing_h1`.
    pub fn as_str(self) -> &'static str {
        match self {
            Code::MissingH1 => "missing_h1",
            Code::MultipleH1 => "multiple_h1",
            Code::H1NotFirst => "h1_not_first",
            Code::HeadingLevel => "heading_level",
            Code::InvalidLinkItem => "invalid_link_item",
            Code::EmptySection => "empty_section",
            Code::NotUtf8 => "not_utf8",
            Code::HtmlInsteadOfMarkdown => "html_instead_of_markdown",
            Code::LargeFile => "large_file",
        }
    }

    /// Fehler (macht die Datei ungültig) oder Warnung. Nur `large_file` ist eine Warnung (Auslegung, Bericht M4-S02).
    pub fn severity(self) -> Severity {
        match self {
            Code::LargeFile => Severity::Warning,
            _ => Severity::Error,
        }
    }
}

/// Schwere eines Befunds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// Ein Befund mit Zeilennummer (1-basiert).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub code: Code,
    pub severity: Severity,
    pub line: u32,
    /// Inhalt der Zeile (gekürzt auf 200 Zeichen) bzw. Zusatzangabe; leer = keine.
    #[serde(default)]
    pub detail: String,
}

impl Finding {
    fn new(code: Code, line: u32, detail: &str) -> Finding {
        Finding {
            code,
            severity: code.severity(),
            line,
            detail: detail.chars().take(200).collect(),
        }
    }
}

/// Ein Linkeintrag einer Abschnitts-Linkliste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkItem {
    pub line: u32,
    /// Überschrift des Abschnitts.
    pub section: String,
    /// Im Abschnitt `## Optional`.
    pub optional: bool,
    pub title: String,
    /// Ziel wie notiert.
    pub href: String,
    /// `: Beschreibung`, falls vorhanden.
    #[serde(default)]
    pub description: String,
}

/// Ergebnis der Inhaltsprüfung.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Parsed {
    /// Befunde nach Zeile.
    pub findings: Vec<Finding>,
    /// Anzahl der H2-Abschnitte (einschließlich `## Optional`).
    pub sections: u32,
    /// Linkeinträge der Abschnitte.
    pub links: Vec<LinkItem>,
    /// Text der (ersten) H1.
    pub title: Option<String>,
    /// Text ist gültiges UTF-8.
    pub utf8: bool,
}

impl Parsed {
    /// Ohne Fehler (Warnungen zählen nicht).
    pub fn valid(&self) -> bool {
        self.findings.iter().all(|f| f.severity != Severity::Error)
    }
}

/// Text aus den Bytes: UTF-8 (BOM entfernt) oder – mit Befund `not_utf8` in der Zeile des ersten ungültigen Bytes – der
/// verlustbehaftet dekodierte Text.
fn decode(bytes: &[u8], findings: &mut Vec<Finding>) -> (String, bool) {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_string(), true),
        Err(e) => {
            let at = e.valid_up_to();
            let line = 1 + bytes[..at].iter().filter(|b| **b == b'\n').count() as u32;
            findings.push(Finding::new(
                Code::NotUtf8,
                line,
                &format!("byte offset {at}"),
            ));
            (String::from_utf8_lossy(bytes).into_owned(), false)
        }
    }
}

/// Beginnt der Text mit `<!doctype` oder `<html` (Groß-/Kleinschreibung egal, nach Leerraum)? Liefert die Zeile.
fn html_start(text: &str) -> Option<u32> {
    let trimmed = text.trim_start();
    let lower: String = trimmed
        .chars()
        .take(9)
        .collect::<String>()
        .to_ascii_lowercase();
    if lower.starts_with("<!doctype") || lower.starts_with("<html") {
        let skipped = &text[..text.len() - trimmed.len()];
        Some(1 + skipped.matches('\n').count() as u32)
    } else {
        None
    }
}

/// ATX-Überschrift: (Ebene, Text). Bis zu drei Leerzeichen Einzug, `#` … `######`, danach Leerraum oder Zeilenende.
fn heading(line: &str) -> Option<(usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let level = rest.len() - rest.trim_start_matches('#').len();
    if !(1..=6).contains(&level) {
        return None;
    }
    let after = &rest[level..];
    if !(after.is_empty() || after.starts_with([' ', '\t'])) {
        return None;
    }
    let text = after.trim().trim_end_matches('#').trim_end();
    Some((level, text))
}

/// Listeneintrag (`-`, `*`, `+`): Inhalt nach der Markierung.
fn list_item(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let rest = t
        .strip_prefix("- ")
        .or_else(|| t.strip_prefix("* "))
        .or_else(|| t.strip_prefix("+ "))
        .or_else(|| t.strip_prefix("-\t"))?;
    Some(rest.trim())
}

/// `[Titel](URL)` mit optionalem `: Beschreibung`.
fn link_item(content: &str) -> Option<(String, String, String)> {
    let rest = content.strip_prefix('[')?;
    let close = rest.find("](")?;
    let title = &rest[..close];
    if title.trim().is_empty() {
        return None;
    }
    let after = &rest[close + 2..];
    let end = after.find(')')?;
    let href = after[..end].trim();
    if href.is_empty() || href.contains(char::is_whitespace) {
        return None;
    }
    let tail = after[end + 1..].trim();
    let description = if tail.is_empty() {
        String::new()
    } else {
        tail.strip_prefix(':')?.trim().to_string()
    };
    Some((title.trim().to_string(), href.to_string(), description))
}

/// Zeilen ohne den Inhalt eingezäunter Codeblöcke (```` ``` ```` / `~~~`): (Zeilennummer, Text).
fn content_lines(text: &str) -> Vec<(u32, &str)> {
    let mut out = Vec::new();
    let mut fence: Option<&str> = None;
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let t = line.trim_start();
        let marker = if t.starts_with("```") {
            Some("```")
        } else if t.starts_with("~~~") {
            Some("~~~")
        } else {
            None
        };
        match (fence, marker) {
            (None, Some(m)) => fence = Some(m),
            (Some(f), Some(m)) if f == m => fence = None,
            (None, None) => out.push((i as u32 + 1, line)),
            _ => {}
        }
    }
    out
}

/// Prüft den Inhalt einer `llms.txt` (AI-123).
pub fn check_llms(bytes: &[u8]) -> Parsed {
    let mut parsed = Parsed::default();
    let (text, utf8) = decode(bytes, &mut parsed.findings);
    parsed.utf8 = utf8;
    if let Some(line) = html_start(&text) {
        parsed
            .findings
            .push(Finding::new(Code::HtmlInsteadOfMarkdown, line, ""));
        return parsed;
    }

    struct Section {
        line: u32,
        title: String,
        optional: bool,
        links: u32,
    }
    let mut h1_line: Option<u32> = None;
    let mut first_heading: Option<(u32, usize, String)> = None;
    let mut section: Option<Section> = None;
    let close = |s: Option<Section>, findings: &mut Vec<Finding>| {
        if let Some(s) = s {
            if s.links == 0 {
                findings.push(Finding::new(Code::EmptySection, s.line, &s.title));
            }
        }
    };

    for (no, line) in content_lines(&text) {
        if let Some((level, title)) = heading(line) {
            if first_heading.is_none() {
                first_heading = Some((no, level, line.trim().to_string()));
            }
            match level {
                1 => {
                    if h1_line.is_some() {
                        parsed
                            .findings
                            .push(Finding::new(Code::MultipleH1, no, line.trim()));
                    } else {
                        h1_line = Some(no);
                        parsed.title = Some(title.to_string());
                    }
                    close(section.take(), &mut parsed.findings);
                }
                2 => {
                    close(section.take(), &mut parsed.findings);
                    parsed.sections += 1;
                    section = Some(Section {
                        line: no,
                        title: title.to_string(),
                        optional: title.eq_ignore_ascii_case("optional"),
                        links: 0,
                    });
                }
                _ => {
                    if h1_line.is_some() {
                        parsed
                            .findings
                            .push(Finding::new(Code::HeadingLevel, no, line.trim()));
                    }
                }
            }
            continue;
        }
        let Some(s) = section.as_mut() else {
            continue;
        };
        if let Some(content) = list_item(line) {
            match link_item(content) {
                Some((title, href, description)) => {
                    s.links += 1;
                    parsed.links.push(LinkItem {
                        line: no,
                        section: s.title.clone(),
                        optional: s.optional,
                        title,
                        href,
                        description,
                    });
                }
                None => parsed
                    .findings
                    .push(Finding::new(Code::InvalidLinkItem, no, line.trim())),
            }
        }
    }
    close(section.take(), &mut parsed.findings);

    match (h1_line, &first_heading) {
        (None, _) => parsed.findings.push(Finding::new(Code::MissingH1, 1, "")),
        (Some(h1), Some((first, _, text))) if *first < h1 => {
            parsed
                .findings
                .push(Finding::new(Code::H1NotFirst, *first, text));
        }
        _ => {}
    }
    parsed.findings.sort_by_key(|f| (f.line, f.code));
    parsed
}

/// Prüft eine `llms-full.txt` (AI-123): Kodierung, Markdown-Grundstruktur (keine HTML-Seite, mindestens eine H1) und
/// Größe (`size` = Größe der Datei, auch wenn nur bis [`READ_LIMIT_BYTES`] gelesen wurde).
pub fn check_full(bytes: &[u8], size: u64, size_warning_bytes: u64) -> Parsed {
    let mut parsed = Parsed::default();
    let (text, utf8) = decode(bytes, &mut parsed.findings);
    parsed.utf8 = utf8;
    if size > size_warning_bytes {
        parsed.findings.push(Finding::new(
            Code::LargeFile,
            1,
            &format!("{size} bytes > {size_warning_bytes} bytes"),
        ));
    }
    if let Some(line) = html_start(&text) {
        parsed
            .findings
            .push(Finding::new(Code::HtmlInsteadOfMarkdown, line, ""));
    } else {
        for (_, line) in content_lines(&text) {
            match heading(line) {
                Some((1, title)) if parsed.title.is_none() => {
                    parsed.title = Some(title.to_string());
                }
                Some((2, _)) => parsed.sections += 1,
                _ => {}
            }
        }
        if parsed.title.is_none() {
            parsed.findings.push(Finding::new(Code::MissingH1, 1, ""));
        }
    }
    parsed.findings.sort_by_key(|f| (f.line, f.code));
    parsed
}

/// Wie die Datei abgerufen wurde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FetchState {
    /// Antwort 2xx, Inhalt geprüft.
    Checked,
    /// Keine 2xx-Antwort (z. B. 404): Filter `Missing llms.txt`, kein Befund.
    Missing,
    /// Keine Antwort (Status 0).
    NoResponse,
    /// Nach robots.txt-Modus „Respektieren“ gesperrt: nicht abgerufen.
    BlockedByRobots,
}

/// Prüfstand eines verlinkten Ziels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkSource {
    /// Aus den Crawl-Daten.
    Crawl,
    /// Für die Prüfung abgerufen („verlinkte URLs crawlen“).
    Fetched,
    /// Externes Ziel, nicht geprüft.
    External,
    /// Internes Ziel ohne Crawl-Daten, nicht abgerufen (Option aus).
    NotChecked,
    /// Internes Ziel, nach robots.txt gesperrt.
    BlockedByRobots,
    /// Ziel nicht auflösbar.
    Invalid,
}

/// Ein verlinktes Ziel einer `llms.txt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkCheck {
    pub line: u32,
    pub title: String,
    pub href: String,
    /// Gegen die Datei-URL aufgelöstes, normalisiertes Ziel (leer, wenn nicht auflösbar).
    pub url: String,
    pub optional: bool,
    pub internal: bool,
    pub source: LinkSource,
    /// Statuscode (0 = keine Antwort), falls bekannt.
    #[serde(default)]
    pub status_code: Option<u16>,
    /// Indexierbar, falls bekannt.
    #[serde(default)]
    pub indexable: Option<bool>,
}

impl LinkCheck {
    /// Defekt: internes Ziel ohne Antwort oder mit 4xx/5xx.
    pub fn broken(&self) -> bool {
        self.internal && self.status_code.is_some_and(|s| s == 0 || s >= 400)
    }

    /// Nicht indexierbar (und nicht defekt): internes Ziel laut Crawl-Daten bzw. Abruf nicht indexierbar oder nach
    /// robots.txt gesperrt.
    pub fn non_indexable(&self) -> bool {
        self.internal
            && !self.broken()
            && (self.source == LinkSource::BlockedByRobots || self.indexable == Some(false))
    }
}

/// Ergebnis je (Host, Datei): eine Zeile des Bereichs „llms.txt“ samt Detailangaben.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmsFile {
    pub host: String,
    pub file: FileKind,
    /// Abgerufene URL (nach Weiterleitungen die letzte).
    pub url: String,
    pub state: FetchState,
    #[serde(default)]
    pub status_code: Option<u16>,
    #[serde(default)]
    pub content_type: String,
    /// Größe der Datei in Bytes (aus `Content-Length` bzw. gelesen).
    #[serde(default)]
    pub size: Option<u64>,
    /// Tatsächlich gelesene Bytes (höchstens [`READ_LIMIT_BYTES`]).
    #[serde(default)]
    pub read_bytes: u64,
    /// `UTF-8` bzw. `not UTF-8`; leer ohne Inhalt.
    #[serde(default)]
    pub encoding: String,
    /// Nur bei geprüftem Inhalt.
    #[serde(default)]
    pub valid: Option<bool>,
    pub errors: u32,
    pub warnings: u32,
    pub sections: u32,
    pub links: u32,
    pub broken_links: u32,
    pub non_indexable_links: u32,
    pub external_links: u32,
    pub findings: Vec<Finding>,
    pub link_checks: Vec<LinkCheck>,
}

impl LlmsFile {
    /// Zeile ohne Inhalt (nicht abgerufen, fehlend, keine Antwort).
    pub fn without_content(
        host: &str,
        file: FileKind,
        url: &str,
        state: FetchState,
        status_code: Option<u16>,
        content_type: &str,
    ) -> LlmsFile {
        LlmsFile {
            host: host.to_string(),
            file,
            url: url.to_string(),
            state,
            status_code,
            content_type: content_type.to_string(),
            size: None,
            read_bytes: 0,
            encoding: String::new(),
            valid: None,
            errors: 0,
            warnings: 0,
            sections: 0,
            links: 0,
            broken_links: 0,
            non_indexable_links: 0,
            external_links: 0,
            findings: Vec::new(),
            link_checks: Vec::new(),
        }
    }

    /// Zeile mit geprüftem Inhalt (`link_checks` setzt der Aufrufer danach, dann [`Self::summarize`]).
    #[allow(clippy::too_many_arguments)]
    pub fn checked(
        host: &str,
        file: FileKind,
        url: &str,
        status_code: u16,
        content_type: &str,
        size: u64,
        read_bytes: u64,
        parsed: &Parsed,
    ) -> LlmsFile {
        let mut out = LlmsFile::without_content(
            host,
            file,
            url,
            FetchState::Checked,
            Some(status_code),
            content_type,
        );
        out.size = Some(size);
        out.read_bytes = read_bytes;
        out.encoding = if parsed.utf8 { "UTF-8" } else { "not UTF-8" }.into();
        out.valid = Some(parsed.valid());
        out.sections = parsed.sections;
        out.findings = parsed.findings.clone();
        out.summarize();
        out
    }

    /// Zählt Befunde und Links neu.
    pub fn summarize(&mut self) {
        self.errors = self
            .findings
            .iter()
            .filter(|f| f.severity == Severity::Error)
            .count() as u32;
        self.warnings = self.findings.len() as u32 - self.errors;
        if self.file == FileKind::Llms && self.state == FetchState::Checked {
            self.links = self.link_checks.len() as u32;
        }
        self.broken_links = self.link_checks.iter().filter(|l| l.broken()).count() as u32;
        self.non_indexable_links = self
            .link_checks
            .iter()
            .filter(|l| l.non_indexable())
            .count() as u32;
        self.external_links = self
            .link_checks
            .iter()
            .filter(|l| l.source == LinkSource::External)
            .count() as u32;
    }

    /// Fehlt die Datei (keine 2xx-Antwort bzw. keine Antwort)?
    pub fn missing(&self) -> bool {
        matches!(self.state, FetchState::Missing | FetchState::NoResponse)
    }

    /// Werte in der Reihenfolge von [`AREA_COLUMNS`].
    pub fn values(&self) -> [String; AREA_COLUMNS.len()] {
        let opt = |v: Option<u64>| v.map(|n| n.to_string()).unwrap_or_default();
        let checked = self.state == FetchState::Checked;
        let count = |n: u32| {
            if checked {
                n.to_string()
            } else {
                String::new()
            }
        };
        [
            self.host.clone(),
            self.file.as_str().to_string(),
            self.status_code.map(|s| s.to_string()).unwrap_or_default(),
            self.content_type.clone(),
            opt(self.size),
            self.encoding.clone(),
            match self.valid {
                Some(true) => "true".into(),
                Some(false) => "false".into(),
                None => String::new(),
            },
            count(self.errors),
            count(self.warnings),
            count(self.sections),
            count(self.links),
            count(self.broken_links),
            count(self.non_indexable_links),
            count(self.external_links),
        ]
    }
}

/// Optionen der Prüfung (AI-123 „Eingaben/Konfiguration“).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LlmsOptions {
    /// „verlinkte URLs crawlen“ (Standard an, nur interne URLs).
    pub crawl_links: bool,
    /// Größenwarnung `llms-full.txt` ab (Standard 10 MB).
    pub size_warning_bytes: u64,
}

impl Default for LlmsOptions {
    fn default() -> Self {
        LlmsOptions {
            crawl_links: true,
            size_warning_bytes: DEFAULT_SIZE_WARNING_BYTES,
        }
    }
}

/// Gespeichertes Ergebnis einer Prüfung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredLlms {
    pub schema: u32,
    pub checked_at: String,
    pub options: LlmsOptions,
    /// Je Host `llms.txt` und `llms-full.txt`, Hosts sortiert.
    pub files: Vec<LlmsFile>,
}

/// Stand einer gecrawlten URL für den Linkabgleich.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawledLink {
    /// Statuscode (0 = keine Antwort).
    pub status_code: u16,
    /// `urls.indexability = 'Indexable'`.
    pub indexable: bool,
    /// Nach robots.txt gesperrt (nicht abgerufen).
    pub robots_blocked: bool,
}

/// Stand einer URL laut Crawl-Daten (`urls.url` = URL Encoded Address); `None`, wenn sie nicht abgerufen wurde.
pub fn crawled_link(conn: &Connection, encoded: &str) -> Result<Option<CrawledLink>, StoreError> {
    let row = conn
        .query_row(
            "SELECT status_code, indexability, robots_blocked FROM urls WHERE url = ?1",
            params![encoded],
            |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?;
    Ok(row.and_then(|(status, indexability, blocked)| {
        if blocked != 0 {
            return Some(CrawledLink {
                status_code: status.unwrap_or(0) as u16,
                indexable: false,
                robots_blocked: true,
            });
        }
        status.map(|s| CrawledLink {
            status_code: u16::try_from(s).unwrap_or(0),
            indexable: indexability.as_deref() == Some("Indexable"),
            robots_blocked: false,
        })
    }))
}

/// Interne Origins des Crawls (`schema://host[:port]`), sortiert.
pub fn internal_origins(conn: &Connection) -> Result<Vec<String>, StoreError> {
    let mut stmt =
        conn.prepare("SELECT DISTINCT origin FROM urls WHERE is_internal = 1 ORDER BY origin")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(StoreError::from)
}

/// Host-Zeile eines Origins für die llms.txt-Filter (08 AI-123, Nachtrag 29.11.2026, Klärung K4-77): die Startseite
/// `<origin>/`, wenn sie zur Grundmenge des Tabs „AI Search“ gehört (`tabs::ai_search::POPULATION`, gecrawlte interne
/// HTML-URLs), sonst die URL der Grundmenge dieses Origins mit der kleinsten Kennung; `None` ohne solche URL (der Host
/// erscheint dann nur im Bereich „llms.txt“).
pub fn host_row(conn: &Connection, origin: &str) -> Result<Option<i64>, StoreError> {
    let population = crate::tabs::ai_search::POPULATION;
    let root: Option<i64> = conn
        .query_row(
            &format!(
                "SELECT u.id FROM urls u WHERE (u.url = ?1 OR u.url = ?2) AND {population} \
                 ORDER BY u.id LIMIT 1"
            ),
            params![format!("{origin}/"), origin],
            |r| r.get(0),
        )
        .optional()?;
    if root.is_some() {
        return Ok(root);
    }
    Ok(conn
        .query_row(
            &format!(
                "SELECT u.id FROM urls u WHERE u.origin = ?1 AND {population} ORDER BY u.id LIMIT 1"
            ),
            params![origin],
            |r| r.get(0),
        )
        .optional()?)
}

/// Speichert das Ergebnis und setzt die Marken der llms.txt-Filter an den Host-Zeilen (ersetzt eine frühere Prüfung
/// vollständig, eine Transaktion, Änderungsfeed wie beim Teilschritt „Sitemaps“).
///
/// Die Transaktion beginnt mit `BEGIN IMMEDIATE` (wie `access::save`, `analysis/steps/images.rs`): Sie liest zuerst
/// (Host-Zeilen, vorhandene Marken) und schreibt dann. Eine verzögerte Transaktion bekäme beim Hochstufen sofort
/// `SQLITE_BUSY` („database is locked“), ohne im Busy-Timeout zu warten, wenn ein anderer Schreiber (Crawl-Analyse,
/// WAL-Rückführung nach dem Crawl-Ende) die Sperre hält oder seit dem Lesen veröffentlicht hat (M4-S02b, Nacharbeit 3).
/// `conn` darf nicht schon in einer Transaktion sein.
pub fn save(conn: &Connection, stored: &StoredLlms) -> Result<(), StoreError> {
    let json = serde_json::to_string(stored)
        .map_err(|e| StoreError::InvalidInput(format!("ai_search.llms_txt: {e}")))?;
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let mut desired: BTreeMap<(i64, &'static str), String> = BTreeMap::new();
    for f in stored.files.iter().filter(|f| f.file == FileKind::Llms) {
        let Some(id) = host_row(&tx, &f.host)? else {
            continue;
        };
        let marks = [
            (FLAG_MISSING, f.missing()),
            (FLAG_INVALID, f.valid == Some(false)),
            (FLAG_BROKEN, f.broken_links > 0),
            (FLAG_NON_INDEXABLE, f.non_indexable_links > 0),
        ];
        for (flag, on) in marks {
            if on {
                desired.insert((id, flag), f.url.clone());
            }
        }
    }
    let mut existing: BTreeMap<(i64, &'static str), String> = BTreeMap::new();
    {
        let mut stmt =
            tx.prepare("SELECT url_id, flag, value FROM url_flags WHERE flag IN (?1, ?2, ?3, ?4)")?;
        let rows = stmt.query_map(params![FLAGS[0], FLAGS[1], FLAGS[2], FLAGS[3]], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (id, flag, value) = row?;
            if let Some(flag) = FLAGS.iter().find(|f| **f == flag) {
                existing.insert((id, flag), value.unwrap_or_default());
            }
        }
    }
    let mut changed: BTreeSet<i64> = BTreeSet::new();
    {
        let mut delete = tx.prepare("DELETE FROM url_flags WHERE url_id = ?1 AND flag = ?2")?;
        for key in existing.keys() {
            if !desired.contains_key(key) {
                delete.execute(params![key.0, key.1])?;
                changed.insert(key.0);
            }
        }
        let mut insert = tx.prepare(
            "INSERT OR REPLACE INTO url_flags (url_id, flag, value) VALUES (?1, ?2, ?3)",
        )?;
        for (key, value) in &desired {
            if existing.get(key) != Some(value) {
                insert.execute(params![key.0, key.1, value])?;
                changed.insert(key.0);
            }
        }
    }
    tx.execute(
        "INSERT OR REPLACE INTO crawl_meta (key, value) VALUES (?1, ?2)",
        params![META_KEY, json],
    )?;
    if !changed.is_empty() {
        let seq = i64::try_from(queries::change_seq(&tx)?).unwrap_or(i64::MAX - 1) + 1;
        {
            let mut stamp = tx.prepare("UPDATE urls SET change_seq = ?1 WHERE id = ?2")?;
            for id in &changed {
                stamp.execute(params![seq, id])?;
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO crawl_meta (key, value) VALUES ('change_seq', ?1)",
            params![seq.to_string()],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Das gespeicherte Ergebnis (`None` = noch nicht geprüft).
pub fn load(conn: &Connection) -> Result<Option<StoredLlms>, StoreError> {
    let text: Option<String> = conn
        .query_row(
            "SELECT value FROM crawl_meta WHERE key = ?1",
            params![META_KEY],
            |r| r.get(0),
        )
        .optional()?;
    text.map(|t| {
        serde_json::from_str(&t)
            .map_err(|e| StoreError::InvalidInput(format!("ai_search.llms_txt: {e}")))
    })
    .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(p: &Parsed) -> Vec<(&'static str, u32)> {
        p.findings
            .iter()
            .map(|f| (f.code.as_str(), f.line))
            .collect()
    }

    // spec: AI-123
    #[test]
    fn valid_file_with_optional_section() {
        let text = "# Site\n\n> Kurz.\n\nText ohne Überschrift.\n\n## Docs\n\n- [A](/a): Erste\n- [B](https://x.test/b)\n\n\
                    ## Blog\n- [C](c.html)\n\n## Optional\n- [D](/d)\n";
        let p = check_llms(text.as_bytes());
        assert!(p.valid(), "{:?}", p.findings);
        assert_eq!(p.sections, 3);
        assert_eq!(p.links.len(), 4);
        assert_eq!(p.title.as_deref(), Some("Site"));
        assert_eq!(p.links[0].description, "Erste");
        assert!(p.links[3].optional && !p.links[2].optional);
    }

    // spec: AI-123
    #[test]
    fn findings_carry_their_line() {
        assert_eq!(
            codes(&check_llms(b"Nur Text\n## A\n- [x](/x)\n")),
            [("missing_h1", 1)]
        );
        assert_eq!(
            codes(&check_llms(b"# A\n## S\n- [x](/x)\n# B\n")),
            [("multiple_h1", 4)]
        );
        assert_eq!(
            codes(&check_llms(b"## Vorher\n- [x](/x)\n# A\n")),
            [("h1_not_first", 1)]
        );
        assert_eq!(
            codes(&check_llms(b"# A\n## S\n- [x](/x)\n### Tief\n- [y](/y)\n")),
            [("heading_level", 4)]
        );
        assert_eq!(
            codes(&check_llms(b"# A\n## S\n- [x](/x)\n- kein Link\n")),
            [("invalid_link_item", 4)]
        );
        assert_eq!(
            codes(&check_llms(b"# A\n## Leer\nnur Text\n## S\n- [x](/x)\n")),
            [("empty_section", 2)]
        );
        assert_eq!(
            codes(&check_llms(b"# A\n## S\n- [x](/x)\n- [\xE4](/y)\n")),
            [("not_utf8", 4)]
        );
        assert_eq!(
            codes(&check_llms(b"\n  <!DOCTYPE html><html>\n# A\n")),
            [("html_instead_of_markdown", 2)]
        );
        assert_eq!(
            codes(&check_llms(b"<html><body># A</body></html>")),
            [("html_instead_of_markdown", 1)]
        );
    }

    // spec: AI-123
    #[test]
    fn code_blocks_bom_and_link_forms() {
        let p = check_llms(
            "\u{feff}# A\n```\n# kein H1\n```\n## S\n* [x](/x) : d\n+ [y](/y)\n".as_bytes(),
        );
        assert!(p.valid(), "{:?}", p.findings);
        assert_eq!(p.links.len(), 2);
        assert_eq!(p.links[0].description, "d");
        assert_eq!(link_item("[t](/a b)"), None);
        assert_eq!(link_item("[](/a)"), None);
        assert_eq!(link_item("[t](/a) Rest"), None);
        assert_eq!(heading("#Kein"), None);
        assert_eq!(heading("    # Code"), None);
        assert_eq!(heading("## Titel ##"), Some((2, "Titel")));
    }

    // spec: AI-123
    #[test]
    fn full_file_size_encoding_and_structure() {
        let p = check_full(
            b"# Seite\n\nText\n## Teil\n",
            11 * 1024 * 1024,
            DEFAULT_SIZE_WARNING_BYTES,
        );
        assert_eq!(codes(&p), [("large_file", 1)]);
        assert!(p.valid());
        assert_eq!(p.sections, 1);
        assert_eq!(
            codes(&check_full(b"Text", 4, DEFAULT_SIZE_WARNING_BYTES)),
            [("missing_h1", 1)]
        );
        assert_eq!(
            codes(&check_full(
                b"<!doctype html>",
                15,
                DEFAULT_SIZE_WARNING_BYTES
            )),
            [("html_instead_of_markdown", 1)]
        );
    }

    // spec: AI-123
    #[test]
    fn link_states_and_counts() {
        let link = |internal, source, status, indexable| LinkCheck {
            line: 1,
            title: "t".into(),
            href: "/x".into(),
            url: "http://h.test/x".into(),
            optional: false,
            internal,
            source,
            status_code: status,
            indexable,
        };
        let mut f = LlmsFile::checked(
            "http://h.test",
            FileKind::Llms,
            "http://h.test/llms.txt",
            200,
            "text/plain",
            10,
            10,
            &check_llms(b"# A\n## S\n- [x](/x)\n"),
        );
        f.link_checks = vec![
            link(true, LinkSource::Crawl, Some(404), Some(false)),
            link(true, LinkSource::Fetched, Some(0), None),
            link(true, LinkSource::Crawl, Some(200), Some(false)),
            link(true, LinkSource::BlockedByRobots, None, None),
            link(true, LinkSource::Crawl, Some(200), Some(true)),
            link(false, LinkSource::External, None, None),
        ];
        f.summarize();
        assert_eq!(
            (
                f.links,
                f.broken_links,
                f.non_indexable_links,
                f.external_links
            ),
            (6, 2, 2, 1)
        );
        let v = f.values();
        assert_eq!(v[1], "llms.txt");
        assert_eq!(v[6], "true");
        let missing = LlmsFile::without_content(
            "http://h.test",
            FileKind::Llms,
            "http://h.test/llms.txt",
            FetchState::Missing,
            Some(404),
            "text/html",
        );
        assert!(missing.missing());
        assert_eq!(missing.values()[6], "");
        assert_eq!(missing.values()[10], "");
    }
}

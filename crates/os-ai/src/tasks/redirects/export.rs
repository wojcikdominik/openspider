//! Prüfungen und Ausgabe der Weiterleitungen (AI-084).
//!
//! * `.htaccess`: `Redirect` vergleicht nur den Anfang des Pfads und steht deshalb nur bei Dateien, unter denen keine bekannte
//!   Adresse liegt. Verzeichnisse und Pfade ohne Dateiendung bekommen `RedirectMatch` mit genauem Pfad, Quellen mit
//!   Query-String `RewriteRule`.
//! * nginx: `location = …` je Pfad (Datei gehört in den `server`-Block), ab [`MAP_FROM`] Einträgen `map` (gehört in den
//!   `http`-Block; die eine Zeile für den `server`-Block steht als Kommentar dabei). `map` vergleicht ohne Groß- und
//!   Kleinschreibung; Adressen, die sich von einer bekannten nur darin unterscheiden, stehen dort als regulärer Ausdruck.
//! * Alle Adressen gehen durch den URL-Parser; Zeilenumbrüche und andere Steuerzeichen können die Ausgabe nicht verlassen.
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use reqwest::Url;
use serde::{Deserialize, Serialize};

use super::resolve::{MappingStatus, Row};
use super::{normalize, HostRewrite};

/// Ab so vielen Einträgen schreibt der nginx-Export einen `map`-Block.
pub const MAP_FROM: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportFormat {
    #[default]
    Htaccess,
    Nginx,
    Csv,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportOptions {
    pub format: ExportFormat,
    /// 301 oder 308.
    pub status_code: u16,
    /// Ziele ohne Schema und Host.
    pub relative: bool,
    pub include_review: bool,
    pub include_fallback: bool,
    pub resolve_chains: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Htaccess,
            status_code: 301,
            relative: false,
            include_review: false,
            include_fallback: false,
            resolve_chains: false,
        }
    }
}

/// Eine Weiterleitung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub source: String,
    pub target: String,
}

/// Zeilen mit einem der gewählten Status (AI-084).
pub fn selected(rows: &[Row], options: &ExportOptions) -> Vec<Entry> {
    rows.iter()
        .filter(|r| match r.mapping_status {
            MappingStatus::Mapped => true,
            MappingStatus::Review => options.include_review,
            MappingStatus::Unmapped => {
                options.include_fallback && r.method.is_some_and(|m| m.is_fallback())
            }
            MappingStatus::StillLive | MappingStatus::Excluded => false,
        })
        .filter_map(|r| {
            Some(Entry {
                source: r.old_address.clone(),
                target: r.new_address.clone()?,
            })
        })
        .collect()
}

/// Befund der Prüfung (Spalte `Issue`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IssueKind {
    /// Das Ziel ist selbst Quelle einer Weiterleitung.
    Chain,
    Loop,
    #[serde(rename = "self")]
    SelfRedirect,
    TargetNotIndexable,
    DuplicateSource,
}

/// Zeile des Prüfberichts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub issue: IssueKind,
    pub old_address: String,
    pub new_address: String,
}

/// Ergebnis der Prüfungen: Befunde und die Einträge, die in die Datei gehen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checked {
    pub issues: Vec<Issue>,
    pub entries: Vec<Entry>,
}

/// Prüft die Einträge. `indexable` sagt, ob ein Ziel im Ziel-Crawl indexierbar ist und mit 200 antwortet.
///
/// Nicht exportiert werden Weiterleitungen auf sich selbst, alle Zeilen, die in einer Schleife enden, und bei mehrfacher Quelle
/// die späteren Zeilen. Ketten und nicht indexierbare Ziele werden gemeldet und exportiert.
pub fn check(
    entries: &[Entry],
    rewrites: &[HostRewrite],
    indexable: impl Fn(&str) -> bool,
    resolve_chains: bool,
) -> Checked {
    let mut out = Checked::default();
    let moved =
        |a: &str| normalize::rewrite(a, rewrites).map_or_else(|| a.to_string(), |u| u.to_string());
    let mut report = |issue, e: &Entry| {
        out.issues.push(Issue {
            issue,
            old_address: e.source.clone(),
            new_address: e.target.clone(),
        });
    };
    // Quelle unter altem und neuem Host → Eintrag: Eine Kette entsteht erst auf dem neuen Host.
    let mut by_source: HashMap<String, usize> = HashMap::new();
    let mut kept: Vec<usize> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (i, e) in entries.iter().enumerate() {
        if !seen.insert(normalize::key(&e.source)) {
            report(IssueKind::DuplicateSource, e);
            continue;
        }
        by_source.entry(normalize::key(&e.source)).or_insert(i);
        by_source.entry(moved(&e.source)).or_insert(i);
        kept.push(i);
    }
    let next = |i: usize| by_source.get(&normalize::key(&entries[i].target)).copied();
    for i in kept {
        let e = &entries[i];
        if next(i) == Some(i) {
            report(IssueKind::SelfRedirect, e);
            continue;
        }
        // Folgt den Weiterleitungen bis zum Ende; ein schon besuchter Eintrag heißt Schleife.
        let mut path = BTreeSet::from([i]);
        let mut last = i;
        let looped = loop {
            match next(last) {
                None => break false,
                Some(n) if n == last || !path.insert(n) => break n != last,
                Some(n) => last = n,
            }
        };
        if looped {
            report(IssueKind::Loop, e);
            continue;
        }
        if last != i {
            report(IssueKind::Chain, e);
        }
        let target = if resolve_chains {
            &entries[last].target
        } else {
            &e.target
        };
        if !indexable(target) {
            report(IssueKind::TargetNotIndexable, e);
        }
        out.entries.push(Entry {
            source: e.source.clone(),
            target: target.clone(),
        });
    }
    out
}

/// Quelle und Ziel, wie der Webserver sie sieht.
struct Rule {
    /// Pfad ohne Kodierung.
    path: String,
    /// Kodiert wie im Request.
    raw_path: String,
    query: Option<String>,
    target: String,
}

impl Rule {
    fn request_uri(&self) -> String {
        match &self.query {
            Some(q) => format!("{}?{q}", self.raw_path),
            None => self.raw_path.clone(),
        }
    }
}

fn target_of(url: &Url, relative: bool) -> String {
    if !relative {
        return url.to_string();
    }
    match url.query() {
        Some(q) => format!("{}?{q}", url.path()),
        None => url.path().to_string(),
    }
}

/// Regeln ohne Host; gleiche Pfade verschiedener Hosts (http/https, mit und ohne `www`) ergeben eine Regel.
/// Rückgabe: Regeln und die Einträge, deren Pfad schon mit einem anderen Ziel belegt ist.
fn rules(entries: &[Entry], relative: bool) -> (Vec<Rule>, Vec<&Entry>) {
    let mut seen: HashMap<(String, Option<String>), String> = HashMap::new();
    let mut conflicts = Vec::new();
    let mut out = Vec::new();
    for e in entries {
        let (Some(source), Some(target)) =
            (normalize::parse(&e.source), normalize::parse(&e.target))
        else {
            continue;
        };
        let rule = Rule {
            path: normalize::percent_decode(source.path()),
            raw_path: source.path().to_string(),
            query: source.query().map(str::to_string),
            target: target_of(&target, relative),
        };
        let key = (rule.path.clone(), rule.query.clone());
        match seen.get(&key) {
            Some(known) if *known == rule.target => {}
            Some(_) => conflicts.push(e),
            None => {
                seen.insert(key, rule.target.clone());
                out.push(rule);
            }
        }
    }
    (out, conflicts)
}

/// Fertige Datei samt Befunden, die erst der Export kennt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    /// Weiterleitungen in der Datei.
    pub written: usize,
    pub issues: Vec<Issue>,
}

/// Schreibt die geprüften Einträge. `known` sind weitere Adressen (erreichbare Seiten der neuen Website, übrige alte Adressen),
/// die eine Regel nicht treffen darf.
pub fn render<'a>(
    entries: &'a [Entry],
    options: &ExportOptions,
    known: impl IntoIterator<Item = &'a str>,
) -> Rendered {
    if options.format == ExportFormat::Csv {
        return Rendered {
            text: csv(entries, options),
            written: entries.len(),
            issues: Vec::new(),
        };
    }
    let (rules, conflicts) = rules(entries, options.relative);
    let known: Vec<Url> = known
        .into_iter()
        .chain(entries.iter().map(|e| &*e.target))
        .filter_map(normalize::parse)
        .collect();
    let status = options.status_code;
    let text = match options.format {
        ExportFormat::Nginx if rules.len() >= MAP_FROM => nginx_map(&rules, status, &known),
        ExportFormat::Nginx => nginx_locations(&rules, status),
        _ => {
            let paths = known
                .iter()
                .map(|u| normalize::percent_decode(u.path()))
                .collect();
            htaccess(&rules, status, paths)
        }
    };
    Rendered {
        text,
        written: rules.len(),
        issues: conflicts
            .into_iter()
            .map(|e| Issue {
                issue: IssueKind::DuplicateSource,
                old_address: e.source.clone(),
                new_address: e.target.clone(),
            })
            .collect(),
    }
}

fn csv(entries: &[Entry], options: &ExportOptions) -> String {
    let cell = |text: &str| {
        if text.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text.to_string()
        }
    };
    let mut out = String::from("Source,Target,Status Code\r\n");
    for e in entries {
        let target = match normalize::parse(&e.target) {
            Some(url) if options.relative => target_of(&url, true),
            _ => e.target.clone(),
        };
        let _ = write!(
            out,
            "{},{},{}\r\n",
            cell(&e.source),
            cell(&target),
            options.status_code
        );
    }
    out
}

/// Maskiert Text für einen regulären Ausdruck; Zeichen, die eine Konfigurationsdatei stören, als `\xHH`.
fn regex_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            // Der Rückstrich, weil Apache `\\` in Anführungszeichen schon beim Lesen der Datei verkürzt.
            '"' | ' ' | '#' | '\\' => {
                let _ = write!(out, "\\x{:02X}", c as u32);
            }
            c if c.is_ascii_control() => {
                let _ = write!(out, "\\x{:02X}", c as u32);
            }
            '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Liegt eine der Adressen unterhalb von `path`? `sorted` nach Pfad.
fn covers_other(path: &str, paths: &BTreeSet<String>) -> bool {
    let below = format!("{}/", path.trim_end_matches('/'));
    if path == "/" {
        return true;
    }
    // `Redirect /a/` trifft auch `/a/` selbst nicht als „andere“ Adresse, wohl aber `/a/b`.
    paths
        .range(below.clone()..)
        .take_while(|p| p.starts_with(&below))
        .any(|p| p != path)
}

/// Endet der Pfad auf einen Dateinamen mit Endung? Nur dann hat er üblicherweise keine Unterseiten.
fn is_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or("");
    name.rsplit_once('.').is_some_and(|(_, end)| {
        (1..=5).contains(&end.len())
            && end.chars().all(|c| c.is_ascii_alphanumeric())
            && end.contains(|c: char| c.is_ascii_alphabetic())
    })
}

/// Lässt `RedirectMatch` das Ziel unverändert? Apache kodiert dort den Teil vor dem Query-String neu (aus `%C3` würde `%25C3`)
/// und ersetzt `$1`.
fn fits_redirect_match(target: &str) -> bool {
    let path = target.split('?').next().unwrap_or("");
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_.+!*'(),:@&=/~".contains(c);
    path.chars().all(plain) && !target.contains(['$', '\\', '#'])
}

fn htaccess(rules: &[Rule], status: u16, mut paths: BTreeSet<String>) -> String {
    paths.extend(rules.iter().map(|r| r.path.clone()));
    let (mut rewrite, mut exact, mut plain) = (Vec::new(), Vec::new(), Vec::new());
    for r in rules {
        if r.query.is_some() || r.path.contains(|c: char| c.is_control()) {
            rewrite.push(r);
        } else if is_file(&r.path) && !covers_other(&r.path, &paths) {
            plain.push(r);
        } else if fits_redirect_match(&r.target) {
            exact.push(r);
        } else {
            rewrite.push(r);
        }
    }
    let mut out = String::from("# OpenSpider redirect mapping\n");
    if !rewrite.is_empty() {
        out.push_str("RewriteEngine On\n");
    }
    // Mit Query-String zuerst: Die Regel ohne Query träfe sonst auch diese Aufrufe.
    rewrite.sort_by_key(|r| r.query.is_none());
    for r in rewrite {
        // Der Pfad steht in `.htaccess` ohne führenden Schrägstrich; `%` und `$` wären im Ziel Rückverweise.
        let path = regex_escape(r.path.strip_prefix('/').unwrap_or(&r.path));
        let target = r
            .target
            .replace('\\', "%5C")
            .replace('%', "\\%")
            .replace('$', "\\$");
        let mut flags = format!("R={status},NE,L");
        if let Some(q) = &r.query {
            let _ = writeln!(
                out,
                "RewriteCond %{{QUERY_STRING}} \"^{}$\"",
                regex_escape(q)
            );
            flags.push_str(",QSD");
        }
        let _ = writeln!(out, "RewriteRule \"^{path}$\" \"{target}\" [{flags}]");
    }
    let quoted = |text: &str| {
        if text.contains([' ', '"', '\'', '\\', '#']) {
            format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
        } else {
            text.to_string()
        }
    };
    // Apache nimmt den ersten Treffer: genaue Pfade zuerst, danach längere vor kürzeren.
    for r in exact {
        let _ = writeln!(
            out,
            "RedirectMatch {status} \"^{}$\" {}",
            regex_escape(&r.path),
            quoted(&r.target)
        );
    }
    plain.sort_by(|a, b| b.path.len().cmp(&a.path.len()).then(a.path.cmp(&b.path)));
    for r in plain {
        let _ = writeln!(
            out,
            "Redirect {status} {} {}",
            quoted(&r.path),
            quoted(&r.target)
        );
    }
    out
}

/// Text in Anführungszeichen für nginx.
fn nginx_quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Ziel für nginx; `$` leitete dort eine Variable ein.
fn nginx_target(text: &str) -> String {
    nginx_quote(&text.replace('$', "%24"))
}

/// Braucht die Regel den unveränderten Aufruf (`$request_uri`)? Der Pfad, den `location` und `$uri` sehen, ist dekodiert, hat
/// keinen Query-String und keine doppelten Schrägstriche.
fn needs_raw(r: &Rule) -> bool {
    r.query.is_some() || r.path.contains("//") || r.path.contains(|c: char| c.is_control())
}

/// Muster für `$request_uri`; ohne eigenen Query-String gilt die Regel mit jedem angehängten.
fn raw_pattern(r: &Rule) -> String {
    let end = if r.query.is_some() { "$" } else { "(\\?|$)" };
    format!("^{}{end}", regex_escape(&r.request_uri()))
}

fn nginx_locations(rules: &[Rule], status: u16) -> String {
    let mut out =
        String::from("# OpenSpider redirect mapping: include this file in the \"server\" block.\n");
    let (mut raw, plain): (Vec<&Rule>, Vec<&Rule>) = rules.iter().partition(|r| needs_raw(r));
    raw.sort_by_key(|r| r.query.is_none());
    for r in raw {
        let _ = writeln!(
            out,
            "if ($request_uri ~ {}) {{ return {status} {}; }}",
            nginx_quote(&raw_pattern(r)),
            nginx_target(&r.target)
        );
    }
    for r in plain {
        let _ = writeln!(
            out,
            "location = {} {{ return {status} {}; }}",
            nginx_quote(&r.path),
            nginx_target(&r.target)
        );
    }
    out
}

/// Zeilen eines `map`-Blocks. nginx vergleicht Schlüssel ohne Groß- und Kleinschreibung und sieht sie vor den regulären
/// Ausdrücken an; ein Schlüssel ist deshalb nur erlaubt, wenn keine bekannte Adresse ihm sonst gleicht.
struct MapLines {
    /// Kleingeschriebene Form → eine Schreibweise; `None` bei mehreren.
    spellings: HashMap<String, Option<String>>,
    keys: Vec<String>,
    patterns: Vec<String>,
    longest: usize,
}

impl MapLines {
    fn new(addresses: impl Iterator<Item = String>) -> Self {
        let mut spellings: HashMap<String, Option<String>> = HashMap::new();
        for a in addresses {
            let known = spellings
                .entry(a.to_ascii_lowercase())
                .or_insert_with(|| Some(a.clone()));
            if known.as_ref().is_some_and(|k| *k != a) {
                *known = None;
            }
        }
        Self {
            spellings,
            keys: Vec::new(),
            patterns: Vec::new(),
            longest: 0,
        }
    }
    fn add(&mut self, address: &str, target: &str) {
        let alone = self.spellings.get(&address.to_ascii_lowercase());
        if alone.is_some_and(Option::is_none) {
            self.add_pattern(&format!("^{}$", regex_escape(address)), target);
        } else {
            self.longest = self.longest.max(address.len());
            self.keys.push(Self::line(address, target));
        }
    }
    fn add_pattern(&mut self, pattern: &str, target: &str) {
        self.patterns
            .push(Self::line(&format!("~{pattern}"), target));
    }
    fn line(key: &str, target: &str) -> String {
        format!("    {} {};\n", nginx_quote(key), nginx_target(target))
    }
    fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.patterns.is_empty()
    }
    fn write(&self, out: &mut String) {
        self.keys
            .iter()
            .chain(&self.patterns)
            .for_each(|l| out.push_str(l));
    }
}

fn nginx_map(rules: &[Rule], status: u16, known: &[Url]) -> String {
    let mut out = String::from(
        "# OpenSpider redirect mapping: include this file in the \"http\" block and add this line to the \"server\" block:\n",
    );
    let _ = writeln!(
        out,
        "#   if ($openspider_redirect) {{ return {status} $openspider_redirect; }}"
    );
    let mut by_path = MapLines::new(
        rules
            .iter()
            .map(|r| r.path.clone())
            .chain(known.iter().map(|u| normalize::percent_decode(u.path()))),
    );
    let mut by_request = MapLines::new(
        rules.iter().map(Rule::request_uri).chain(
            known
                .iter()
                .filter_map(|u| Some(format!("{}?{}", u.path(), u.query()?))),
        ),
    );
    for r in rules {
        if r.query.is_some() {
            by_request.add(&r.request_uri(), &r.target);
        } else if !needs_raw(r) {
            by_path.add(&r.path, &r.target);
        }
    }
    // Nach allen Zeilen mit Query-String: Diese Muster gelten auch mit angehängtem.
    for r in rules.iter().filter(|r| r.query.is_none() && needs_raw(r)) {
        by_request.add_pattern(&raw_pattern(r), &r.target);
    }
    let longest = by_path.longest.max(by_request.longest);
    let bucket = (longest + 32).next_power_of_two().max(128);
    let _ = writeln!(out, "map_hash_bucket_size {bucket};");
    let _ = writeln!(
        out,
        "map_hash_max_size {};",
        (rules.len() * 2).next_power_of_two().max(2048)
    );
    if by_request.is_empty() {
        out.push_str("map $uri $openspider_redirect {\n    default \"\";\n");
        by_path.write(&mut out);
        out.push_str("}\n");
        return out;
    }
    // Adressen mit Query-String haben Vorrang; ohne Treffer ist der Wert leer.
    out.push_str("map $request_uri $openspider_by_request {\n");
    by_request.write(&mut out);
    out.push_str("}\nmap $uri $openspider_by_path {\n");
    by_path.write(&mut out);
    out.push_str(
        "}\nmap $openspider_by_request $openspider_redirect {\n    default $openspider_by_request;\n    \"\" $openspider_by_path;\n}\n",
    );
    out
}

/// Prüfbericht als CSV (`Issue,Old Address,New Address`).
pub fn issues_csv(issues: &[Issue]) -> String {
    let mut out = String::from("Issue,Old Address,New Address\r\n");
    for i in issues {
        let kind = serde_json::to_value(i.issue).unwrap_or_default();
        let _ = write!(
            out,
            "{},\"{}\",\"{}\"\r\n",
            kind.as_str().unwrap_or_default(),
            i.old_address.replace('"', "\"\""),
            i.new_address.replace('"', "\"\"")
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(source: &str, target: &str) -> Entry {
        let full = |host: &str, a: &str| {
            if a.contains("://") {
                a.to_string()
            } else {
                format!("https://{host}{a}")
            }
        };
        Entry {
            source: full("www.alt.example", source),
            target: full("www.neu.example", target),
        }
    }
    fn rewrites() -> Vec<HostRewrite> {
        vec![HostRewrite {
            from: "www.alt.example".into(),
            to: "www.neu.example".into(),
        }]
    }
    fn checked(entries: &[Entry], resolve: bool) -> Checked {
        check(entries, &rewrites(), |_| true, resolve)
    }
    fn kinds(c: &Checked) -> Vec<(IssueKind, &str)> {
        let path = |a: &str| a.rfind('/').unwrap_or(0);
        c.issues
            .iter()
            .map(|i| (i.issue, &i.old_address[path(&i.old_address)..]))
            .collect()
    }
    fn with(format: ExportFormat) -> ExportOptions {
        ExportOptions {
            format,
            ..ExportOptions::default()
        }
    }

    // spec: AI-084
    #[test]
    fn chain_is_reported_and_resolved_on_request() {
        let entries = [entry("/a", "/b"), entry("/b", "/c")];
        let plain = checked(&entries, false);
        assert_eq!(kinds(&plain), [(IssueKind::Chain, "/a")]);
        assert_eq!(plain.entries, entries);
        let resolved = checked(&entries, true);
        assert_eq!(resolved.entries, [entry("/a", "/c"), entry("/b", "/c")]);
        assert_eq!(kinds(&resolved), [(IssueKind::Chain, "/a")]);
    }

    // spec: AI-084
    #[test]
    fn loops_self_redirects_and_duplicates_are_not_exported() {
        let entries = [
            entry("/a", "/b"),
            entry("/b", "/a"),
            entry("/in", "/a"),
            entry("/x", "/x"),
            entry("/zu-x", "/x"),
            entry("/ok", "/ziel"),
            entry("/ok", "/anderes"),
        ];
        let c = checked(&entries, true);
        assert_eq!(
            kinds(&c),
            [
                (IssueKind::DuplicateSource, "/ok"),
                (IssueKind::Loop, "/a"),
                (IssueKind::Loop, "/b"),
                (IssueKind::Loop, "/in"),
                (IssueKind::SelfRedirect, "/x"),
                (IssueKind::Chain, "/zu-x"),
            ]
        );
        assert_eq!(c.entries, [entry("/zu-x", "/x"), entry("/ok", "/ziel")]);
    }

    // spec: AI-084
    #[test]
    fn target_must_be_indexable_with_200() {
        let c = check(&[entry("/a", "/weg")], &rewrites(), |_| false, false);
        assert_eq!(kinds(&c), [(IssueKind::TargetNotIndexable, "/a")]);
        assert_eq!(c.entries.len(), 1);
    }

    // spec: AI-084
    #[test]
    fn htaccess_masks_query_strings_spaces_and_umlauts() {
        let entries = [
            entry("/kontakt.html", "/kontakt"),
            entry("/suche?q=schuhe", "/schuhe/?a=1&b=%C3%A4"),
            entry("/Über uns.html", "/über-uns"),
            entry("/alt", "/neu"),
            entry("/alt/unter", "/unter"),
        ];
        let out = render(&entries, &with(ExportFormat::Htaccess), []);
        assert_eq!(
            out.text,
            "# OpenSpider redirect mapping\n\
             RewriteEngine On\n\
             RewriteCond %{QUERY_STRING} \"^q=schuhe$\"\n\
             RewriteRule \"^suche$\" \"https://www.neu.example/schuhe/?a=1&b=\\%C3\\%A4\" [R=301,NE,L,QSD]\n\
             RedirectMatch 301 \"^/alt$\" https://www.neu.example/neu\n\
             RedirectMatch 301 \"^/alt/unter$\" https://www.neu.example/unter\n\
             Redirect 301 \"/Über uns.html\" https://www.neu.example/%C3%BCber-uns\n\
             Redirect 301 /kontakt.html https://www.neu.example/kontakt\n"
        );
        assert_eq!(out.written, 5);
    }

    // spec: AI-084
    #[test]
    fn htaccess_rules_apply_to_their_own_address_only() {
        let options = ExportOptions {
            status_code: 308,
            relative: true,
            ..with(ExportFormat::Htaccess)
        };
        let entries = [
            entry("/galerie/", "/bilder/"),
            entry("/v1.2", "/version"),
            entry("/a+b/x%5Cy", "/ab"),
            entry("/", "/start"),
            entry("/ordner/", "/gr%C3%B6%C3%9Fe"),
            entry("/alt.html", "/neu"),
            entry("/buch.php", "/buch"),
        ];
        // Unter `/buch.php` liegt eine bekannte Seite, unter `/alt.html` keine.
        let out = render(&entries, &options, ["https://www.neu.example/buch.php/1"]).text;
        assert_eq!(
            out,
            "# OpenSpider redirect mapping\n\
             RewriteEngine On\n\
             RewriteRule \"^ordner/$\" \"/gr\\%C3\\%B6\\%C3\\%9Fe\" [R=308,NE,L]\n\
             RedirectMatch 308 \"^/galerie/$\" /bilder/\n\
             RedirectMatch 308 \"^/v1\\.2$\" /version\n\
             RedirectMatch 308 \"^/a\\+b/x\\x5Cy$\" /ab\n\
             RedirectMatch 308 \"^/$\" /start\n\
             RedirectMatch 308 \"^/buch\\.php$\" /buch\n\
             Redirect 308 /alt.html /neu\n"
        );
    }

    // spec: AI-084
    #[test]
    fn nginx_uses_exact_locations_and_the_raw_request_for_queries() {
        let entries = [
            entry("/Über uns.html", "/über-uns"),
            entry("/suche?q=a.b", "/schuhe/$1"),
        ];
        let out = render(&entries, &with(ExportFormat::Nginx), []).text;
        assert_eq!(
            out,
            "# OpenSpider redirect mapping: include this file in the \"server\" block.\n\
             if ($request_uri ~ \"^/suche\\\\?q=a\\\\.b$\") { return 301 \"https://www.neu.example/schuhe/%241\"; }\n\
             location = \"/Über uns.html\" { return 301 \"https://www.neu.example/%C3%BCber-uns\"; }\n"
        );
    }

    // spec: AI-084
    #[test]
    fn nginx_writes_a_map_from_500_entries() {
        let entries: Vec<Entry> = (0..MAP_FROM)
            .map(|i| entry(&format!("/alt/{i}"), &format!("/neu/{i}")))
            .collect();
        let few = render(&entries[1..], &with(ExportFormat::Nginx), []).text;
        assert!(!few.contains("map $") && few.contains("location = \"/alt/1\""));
        let many = render(&entries, &with(ExportFormat::Nginx), []).text;
        assert!(many.contains("map $uri $openspider_redirect {"));
        assert!(many.contains("    \"/alt/7\" \"https://www.neu.example/neu/7\";\n"));
        assert!(!many.contains("location ="));
    }

    fn map_of(entries: &[Entry], known: &[&str]) -> String {
        let mut all = entries.to_vec();
        all.extend((0..MAP_FROM).map(|i| entry(&format!("/fuell/{i}"), "/neu")));
        let known = known.iter().copied();
        render(&all, &with(ExportFormat::Nginx), known).text
    }

    // spec: AI-084
    #[test]
    fn nginx_map_keeps_addresses_apart_that_differ_only_in_case() {
        let entries = [
            entry("/Preise", "/kosten"),
            entry("/preise", "/tarife"),
            entry("/Team.html", "/menschen"),
            entry("/Suche?q=A", "/a"),
            entry("/Einzeln", "/eins"),
        ];
        let known = [
            "https://www.neu.example/team.html",
            "https://www.neu.example/suche?q=a",
        ];
        let out = map_of(&entries, &known);
        for line in [
            r#"    "~^/Preise$" "https://www.neu.example/kosten";"#,
            r#"    "~^/preise$" "https://www.neu.example/tarife";"#,
            r#"    "~^/Team\\.html$" "https://www.neu.example/menschen";"#,
            r#"    "~^/Suche\\?q=A$" "https://www.neu.example/a";"#,
            r#"    "/Einzeln" "https://www.neu.example/eins";"#,
        ] {
            assert!(out.lines().any(|l| l == line), "{line}\n{out}");
        }
        for key in [
            "\"/Preise\"",
            "\"/preise\"",
            "\"/Team.html\"",
            "\"/Suche?q=A\"",
        ] {
            assert!(!out.contains(key), "{key}\n{out}");
        }
    }

    // spec: AI-084
    #[test]
    fn nginx_map_ignores_an_appended_query_and_prefers_entries_with_their_own() {
        let entries = [
            entry("/alt%20x.html", "/neu-x"),
            entry("/alt%20x.html?id=5", "/fuenf"),
            entry("/a//b", "/ab"),
        ];
        let out = map_of(&entries, &[]);
        let block = |name: &str| {
            let from = out.find(&format!("map {name} ")).expect("Block");
            let text = &out[from..];
            text[..text.find("\n}").expect("Ende")].to_string()
        };
        // `$uri` ist dekodiert und ohne Query-String, wie der Pfad bei `location = …`.
        let path = block("$uri");
        assert!(path.contains(r#""/alt x.html" "https://www.neu.example/neu-x";"#));
        assert!(!path.contains("fuenf") && !path.contains("a//b"));
        let request = block("$request_uri");
        assert!(request.contains(r#""/alt%20x.html?id=5" "https://www.neu.example/fuenf";"#));
        assert!(request.contains(r#""~^/a//b(\\?|$)" "https://www.neu.example/ab";"#));
        let chosen = block("$openspider_by_request");
        assert!(chosen.contains("default $openspider_by_request;"));
        assert!(chosen.contains(r#""" $openspider_by_path;"#));
    }

    // spec: AI-084
    #[test]
    fn same_path_on_two_hosts_becomes_one_rule() {
        let entries = [
            entry("/a", "/b"),
            entry("http://alt.example/a", "/b"),
            entry("https://blog.alt.example/a", "/c"),
        ];
        let out = render(&entries, &with(ExportFormat::Nginx), []);
        assert_eq!(out.written, 1);
        assert_eq!(out.issues.len(), 1);
        assert_eq!(out.issues[0].issue, IssueKind::DuplicateSource);
        assert_eq!(render(&entries, &with(ExportFormat::Csv), []).written, 3);
    }

    // spec: AI-084
    #[test]
    fn csv_has_the_fixed_header_and_quotes_commas() {
        let options = with(ExportFormat::Csv);
        let out = render(&[entry("/a,b", "/c")], &options, []).text;
        assert_eq!(
            out,
            "Source,Target,Status Code\r\n\"https://www.alt.example/a,b\",https://www.neu.example/c,301\r\n"
        );
    }
}

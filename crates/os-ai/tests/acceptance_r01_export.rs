//! Unabhängige Abnahme M4-R01 (os-ai): Prüfungen und Export des Redirect-Mappings. Erwartungen nur aus
//! `docs/spec/08-ai.md` AI-084 sowie aus den Regeln von Apache (mod_alias, mod_rewrite) und nginx für ihre Dateien.
//!
//! `apache_serves_every_redirect` startet ein echtes httpd und läuft nur mit `OPENSPIDER_ACCEPT_HTTPD=<Programm>` und
//! `OPENSPIDER_ACCEPT_HTTPD_MODULES=<Ordner>` (`--ignored`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use os_ai::tasks::redirects::export::{
    check, issues_csv, render, selected, Checked, Entry, ExportFormat, ExportOptions, IssueKind,
};
use os_ai::tasks::redirects::resolve::{MappingStatus, Row};
use os_ai::tasks::redirects::{HostRewrite, Method};

const OLD: &str = "https://www.alt.example";
const NEW: &str = "https://www.neu.example";

fn entry(source: &str, target: &str) -> Entry {
    Entry {
        source: format!("{OLD}{source}"),
        target: format!("{NEW}{target}"),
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

fn issues(c: &Checked) -> Vec<(IssueKind, &str)> {
    c.issues
        .iter()
        .map(|i| (i.issue, i.old_address.strip_prefix(OLD).unwrap()))
        .collect()
}

fn options(format: ExportFormat) -> ExportOptions {
    ExportOptions {
        format,
        ..ExportOptions::default()
    }
}

fn text(entries: &[Entry], options: &ExportOptions) -> String {
    let out = render(entries, options, []);
    assert_eq!(out.written, entries.len(), "{:?}\n{}", out.issues, out.text);
    out.text
}

/// Zeilen ohne Kommentare und Leerzeilen.
fn rules(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Prüfungen

// spec: AI-084
// acceptance: independent
#[test]
fn chain_is_reported_and_resolved_on_request() {
    let e = [entry("/a", "/b"), entry("/b", "/c")];
    let c = checked(&e, false);
    assert_eq!(issues(&c), [(IssueKind::Chain, "/a")]);
    assert_eq!(c.issues[0].new_address, format!("{NEW}/b"));
    let c = checked(&e, true);
    assert_eq!(c.entries, [entry("/a", "/c"), entry("/b", "/c")]);
}

// spec: AI-084
// acceptance: independent
#[test]
fn long_chain_is_resolved_to_its_end_in_any_order() {
    let e = [
        entry("/c", "/d"),
        entry("/a", "/b"),
        entry("/d", "/e"),
        entry("/b", "/c"),
    ];
    let c = checked(&e, true);
    assert_eq!(c.entries.len(), 4);
    assert!(c.entries.iter().all(|x| x.target == format!("{NEW}/e")));
}

// spec: AI-084
// acceptance: independent
#[test]
fn chain_is_found_although_the_target_is_written_differently() {
    let e = [
        entry("/a", "/gr%C3%B6%C3%9Fe"),
        entry("/größe", "/c"),
        entry("/d", "/e#abschnitt"),
        entry("/e", "/f"),
    ];
    assert_eq!(
        issues(&checked(&e, false)),
        [(IssueKind::Chain, "/a"), (IssueKind::Chain, "/d")]
    );
}

// spec: AI-084
// acceptance: independent
#[test]
fn loops_of_any_length_are_refused_and_the_rest_is_exported() {
    for resolve in [false, true] {
        let e = [
            entry("/a", "/b"),
            entry("/b", "/a"),
            entry("/x", "/y"),
            entry("/y", "/z"),
            entry("/z", "/x"),
            entry("/gut", "/ziel"),
        ];
        let c = checked(&e, resolve);
        let loops: Vec<&str> = issues(&c)
            .into_iter()
            .filter(|(k, _)| *k == IssueKind::Loop)
            .map(|(_, a)| a)
            .collect();
        assert_eq!(loops, ["/a", "/b", "/x", "/y", "/z"], "{resolve}");
        assert_eq!(c.entries, [entry("/gut", "/ziel")], "{resolve}");
    }
}

// spec: AI-084
// acceptance: independent
#[test]
fn self_redirect_and_duplicate_source_are_reported() {
    let same = Entry {
        source: format!("{NEW}/a"),
        target: format!("{NEW}/a"),
    };
    let c = checked(std::slice::from_ref(&same), false);
    assert_eq!(c.issues.len(), 1);
    assert_eq!(c.issues[0].issue, IssueKind::SelfRedirect);
    assert_eq!(c.entries, []);
    let e = [entry("/a", "/b"), entry("/a", "/c")];
    let c = checked(&e, false);
    assert!(issues(&c).contains(&(IssueKind::DuplicateSource, "/a")));
    assert_eq!(c.entries.len(), 1, "Quellen im Export sind eindeutig");
}

// spec: AI-084
// acceptance: independent
#[test]
fn target_that_is_not_indexable_is_reported() {
    let e = [entry("/a", "/gut"), entry("/b", "/noindex")];
    let c = check(&e, &rewrites(), |a| !a.ends_with("/noindex"), false);
    assert_eq!(issues(&c), [(IssueKind::TargetNotIndexable, "/b")]);
    // Auch das aufgelöste Ziel einer Kette wird geprüft.
    let e = [entry("/a", "/b"), entry("/b", "/noindex")];
    let c = check(&e, &rewrites(), |a| !a.ends_with("/noindex"), true);
    assert!(issues(&c).contains(&(IssueKind::TargetNotIndexable, "/b")));
}

// spec: AI-084
// acceptance: independent
#[test]
fn report_has_the_columns_and_values_of_the_spec() {
    let e = [
        entry("/a\"x,y", "/b"),
        entry("/b", "/c"),
        entry("/l", "/m"),
        entry("/m", "/l"),
    ];
    let csv = issues_csv(&checked(&e, false).issues);
    let table = csv_records(&csv);
    assert_eq!(table[0], ["Issue", "Old Address", "New Address"]);
    assert!(
        table.contains(&vec![
            "chain".into(),
            format!("{OLD}/a\"x,y"),
            format!("{NEW}/b")
        ]),
        "{csv}"
    );
    assert_eq!(table.iter().filter(|r| r[0] == "loop").count(), 2);
    for (kind, name) in [
        (IssueKind::SelfRedirect, "self"),
        (IssueKind::TargetNotIndexable, "target-not-indexable"),
        (IssueKind::DuplicateSource, "duplicate-source"),
    ] {
        assert_eq!(serde_json::to_value(kind).unwrap(), name);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Auswahl

fn row(path: &str, status: MappingStatus, method: Option<Method>, target: Option<&str>) -> Row {
    Row {
        old_address: format!("{OLD}{path}"),
        old_status_code: Some(200),
        old_title: None,
        new_address: target.map(|t| format!("{NEW}{t}")),
        new_title: None,
        method,
        confidence: None,
        similarity: None,
        probability_source: None,
        mapping_status: status,
        alternatives: Vec::new(),
        candidates: Vec::new(),
        hint: None,
    }
}

// spec: AI-084
// acceptance: independent
#[test]
fn only_the_chosen_status_rows_are_exported() {
    let rows = [
        row("/m", MappingStatus::Mapped, Some(Method::Slug), Some("/1")),
        row("/r", MappingStatus::Review, Some(Method::Llm), Some("/2")),
        row("/v", MappingStatus::Review, None, None),
        row("/u", MappingStatus::Unmapped, Some(Method::Llm), Some("/3")),
        row(
            "/f",
            MappingStatus::Unmapped,
            Some(Method::FallbackParent),
            Some("/4"),
        ),
        row("/s", MappingStatus::StillLive, None, Some("/5")),
        row("/e", MappingStatus::Excluded, None, Some("/6")),
    ];
    for (review, fallback, want) in [
        (false, false, vec!["/m"]),
        (true, false, vec!["/m", "/r"]),
        (false, true, vec!["/m", "/f"]),
        (true, true, vec!["/m", "/r", "/f"]),
    ] {
        let o = ExportOptions {
            include_review: review,
            include_fallback: fallback,
            ..ExportOptions::default()
        };
        let got: Vec<String> = selected(&rows, &o).into_iter().map(|e| e.source).collect();
        let want: Vec<String> = want.iter().map(|p| format!("{OLD}{p}")).collect();
        assert_eq!(got, want);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// CSV

fn csv_records(text: &str) -> Vec<Vec<String>> {
    let (mut out, mut record, mut field, mut quoted) = (vec![], vec![], String::new(), false);
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => record.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                record.push(std::mem::take(&mut field));
                out.push(std::mem::take(&mut record));
            }
            c => field.push(c),
        }
    }
    assert!(!quoted, "offenes Anführungszeichen: {text}");
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        out.push(record);
    }
    out
}

// spec: AI-084
// acceptance: independent
#[test]
fn csv_has_the_header_and_survives_separators() {
    let e = [
        entry("/a,b?x=\"1\",2", "/c;d,e"),
        entry("/größe schuh", "/neu"),
        entry(
            "/x?a=1\nhttps://boese.example/,https://boese.example/,301",
            "/y",
        ),
    ];
    let o = ExportOptions {
        status_code: 308,
        ..options(ExportFormat::Csv)
    };
    let csv = text(&e, &o);
    let first = csv.trim_start_matches('\u{feff}').lines().next().unwrap();
    assert_eq!(first, "Source,Target,Status Code");
    let table = csv_records(&csv);
    assert_eq!(table.len(), 4, "{csv}");
    assert!(table.iter().all(|r| r.len() == 3), "{csv}");
    assert!(table[1..].iter().all(|r| r[2] == "308"), "{csv}");
    assert_eq!(table[1][1], format!("{NEW}/c;d,e"));
}

// ---------------------------------------------------------------------------------------------------------------
// .htaccess

/// Regeln mit heiklen Zeichen: (Quelle, Anfragezeile, Ziel).
fn tricky() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("/alt.html", "/alt.html", "/neu/"),
        ("/mit leer", "/mit%20leer", "/neu%20leer"),
        ("/gr%C3%B6%C3%9Fe", "/gr%C3%B6%C3%9Fe", "/groesse/%C3%BCber"),
        ("/übersicht", "/%C3%BCbersicht", "/uebersicht"),
        ("/a.b+c(d)", "/a.b+c(d)", "/klammer"),
        ("/stern*und^dach$", "/stern*und^dach$", "/stern"),
        ("/eck%5B1%5D", "/eck%5B1%5D", "/eck"),
        ("/quote%22x", "/quote%22x", "/quote"),
        ("/hash%23x", "/hash%23x", "/hash%23y"),
        ("/back%5Cslash", "/back%5Cslash", "/backslash"),
        ("/prozent%25x", "/prozent%25x", "/prozent%25y"),
        ("/apos'x", "/apos'x", "/apos'y"),
        ("/semi;x{1}", "/semi;x{1}", "/semi;y"),
        ("/suche?q=schuhe", "/suche?q=schuhe", "/schuhe/"),
        ("/suche?q=hut", "/suche?q=hut", "/huete/?farbe=rot"),
        ("/s?q=a.b*c&x=(1)", "/s?q=a.b*c&x=(1)", "/s1"),
        ("/s?q=rote%20schuhe", "/s?q=rote%20schuhe", "/s2%20neu"),
        ("/s?q=gr%C3%BCn", "/s?q=gr%C3%BCn", "/s3"),
        ("/s?q=a+b", "/s?q=a+b", "/s4"),
        ("/s?q=$1%25", "/s?q=$1%25", "/s5/$1/%251"),
        ("/leer%20q?q=1", "/leer%20q?q=1", "/s6"),
        ("/ziel-dollar", "/ziel-dollar", "/preis/$1/${HTTP_HOST}"),
        ("/z?d=1", "/z?d=1", "/preis/$0/%1/%{HTTP_HOST}"),
    ]
}

fn tricky_entries() -> Vec<Entry> {
    tricky().iter().map(|(s, _, t)| entry(s, t)).collect()
}

// spec: AI-084
// acceptance: independent
#[test]
fn plain_source_uses_redirect_and_query_uses_rewrite_rule() {
    for code in [301_u16, 308] {
        let o = ExportOptions {
            status_code: code,
            ..ExportOptions::default()
        };
        let out = text(&[entry("/alt.html", "/neu/")], &o);
        let r = rules(&out);
        assert!(
            r.iter().any(|l| l.starts_with(&format!("Redirect {code} "))
                && l.contains("/alt.html")
                && l.contains(&format!("{NEW}/neu/"))),
            "{out}"
        );
        let out = text(&[entry("/suche?q=schuhe", "/schuhe/")], &o);
        let r = rules(&out);
        let cond = r
            .iter()
            .position(|l| l.starts_with("RewriteCond %{QUERY_STRING}") && l.contains("q=schuhe"))
            .unwrap_or_else(|| panic!("{out}"));
        assert!(r[cond + 1].starts_with("RewriteRule "), "{out}");
        assert!(r[cond + 1].contains(&format!("R={code}")), "{out}");
        assert!(r[cond + 1].contains(&format!("{NEW}/schuhe/")), "{out}");
    }
}

// spec: AI-084
// acceptance: independent
#[test]
fn relative_targets_have_no_host() {
    let e = [entry("/alt", "/neu/?a=1"), entry("/suche?q=1", "/treffer")];
    for format in [
        ExportFormat::Htaccess,
        ExportFormat::Nginx,
        ExportFormat::Csv,
    ] {
        let o = ExportOptions {
            relative: true,
            ..options(format)
        };
        let out = text(&e, &o);
        assert!(!out.contains(NEW), "{out}");
        assert!(out.contains("/neu/") && out.contains("/treffer"), "{out}");
    }
}

/// Texte, die eine eigene Zeile, Anweisung oder einen Block beginnen wollen.
fn attacks() -> Vec<Entry> {
    [
        ("/a\nRedirect 301 / https://boese.example/", "/x"),
        ("/b", "/x\nRedirect 301 / https://boese.example/"),
        ("/c%0ARedirect%20301%20/%20https://boese.example/", "/x"),
        ("/d", "/x%0D%0ARedirect 301 / https://boese.example/"),
        ("/e?q=1\r\nRewriteRule .* https://boese.example/ [R]", "/x"),
        ("/f\"; return 302 \"https://boese.example/", "/x"),
        (
            "/g",
            "/x\"; } location / { return 302 https://boese.example/; }",
        ),
        ("/h'; return 302 'https://boese.example/", "/x"),
        ("/i", "/x\\"),
        ("/j\\", "/x"),
        ("/k?q=\\", "/x"),
        ("/l", "/x' ; include /etc/passwd ; '"),
        ("/m?q=\"; return 302 https://boese.example/; #", "/x"),
        ("/n", "/x\" [E=boese:1] \""),
    ]
    .iter()
    .map(|(s, t)| entry(s, t))
    .collect()
}

// spec: AI-084
// acceptance: independent
// Jede Zeile der `.htaccess` beginnt mit einer erwarteten Anweisung; auf `boese.example` zeigt keine.
#[test]
fn htaccess_cannot_be_injected_through_addresses() {
    for e in attacks() {
        let out = render(std::slice::from_ref(&e), &ExportOptions::default(), []);
        for line in rules(&out.text) {
            let words = apache_words(line);
            assert!(
                [
                    "Redirect",
                    "RedirectMatch",
                    "RewriteEngine",
                    "RewriteCond",
                    "RewriteRule",
                    "<IfModule",
                    "</IfModule>",
                    "Options",
                    "RewriteBase",
                ]
                .contains(&words[0].as_str()),
                "{e:?}\n{}",
                out.text
            );
            let target = match words[0].as_str() {
                "Redirect" | "RedirectMatch" => {
                    assert_eq!(words.len(), 4, "{line}");
                    &words[3]
                }
                "RewriteRule" => {
                    assert!((3..=4).contains(&words.len()), "{line}");
                    &words[2]
                }
                _ => continue,
            };
            assert!(target == "-" || target.starts_with(NEW), "{line}");
        }
    }
}

/// Wörter einer Apache-Zeile: durch Leerraum getrennt, `"…"`/`'…'` mit `\` vor Anführungszeichen und `\`.
fn apache_words(line: &str) -> Vec<String> {
    let (mut out, mut chars) = (Vec::new(), line.trim().chars().peekable());
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut word = String::new();
        if c == '"' || c == '\'' {
            chars.next();
            loop {
                match chars.next() {
                    None => panic!("offenes Anführungszeichen: {line}"),
                    Some('\\') if chars.peek().is_some_and(|n| *n == c || *n == '\\') => {
                        word.push(chars.next().unwrap());
                    }
                    Some(x) if x == c => break,
                    Some(x) => word.push(x),
                }
            }
        } else {
            while let Some(x) = chars.next_if(|x| !x.is_whitespace()) {
                word.push(x);
            }
        }
        out.push(word);
    }
    out
}

/// Verzeichnisse und Pfade ohne Dateiendung, zum Teil ineinander.
const NESTED: [(&str, &str); 8] = [
    ("/shop", "/laden/"),
    ("/shop/zelt", "/laden/zelte/"),
    ("/shop/zelt/", "/laden/zelte/alle"),
    ("/shop/zelt?farbe=rot", "/laden/zelte/rot"),
    ("/", "/start/"),
    ("/kontakt/", "/hilfe/"),
    ("/a.b/c+d/", "/zeichen/"),
    ("/gr%C3%B6%C3%9Fe%20m/", "/groesse/$1/"),
];
/// Adressen, die keine der Regeln aus [`NESTED`] treffen darf.
const NOT_NESTED: [&str; 11] = [
    "/shop/",
    "/shop/anderes",
    "/shops",
    "/shop/zelt/anderes.html",
    "/kontakt",
    "/kontakt/anfahrt/",
    "/x/kontakt/",
    "/aXb/c+d/",
    "/a.b/ccd/",
    "/gr%C3%B6%C3%9Fe%20m/tabelle",
    "/index.html",
];

fn matches(pattern: &str, text: &str) -> bool {
    fancy_regex::Regex::new(pattern)
        .unwrap_or_else(|e| panic!("{pattern}: {e}"))
        .is_match(text)
        .unwrap()
}

/// Ziele aller Regeln, die Apache auf die Anfrage anwenden würde (mod_rewrite in `.htaccess`, dann mod_alias).
fn apache_hits(out: &str, request: &str) -> Vec<String> {
    let (path, query) = request.split_once('?').unwrap_or((request, ""));
    let path = decoded(path);
    let (mut hits, mut condition) = (Vec::new(), true);
    for line in rules(out) {
        let w = apache_words(line);
        match w[0].as_str() {
            "RewriteCond" => {
                assert_eq!(w[1], "%{QUERY_STRING}", "{line}");
                condition &= matches(&w[2], query);
            }
            "RewriteRule" => {
                if std::mem::replace(&mut condition, true) && matches(&w[1], &path[1..]) {
                    hits.push(w[2].clone());
                }
            }
            "RedirectMatch" if matches(&w[2], &path) => hits.push(w[3].clone()),
            "Redirect" => {
                let rest = path.strip_prefix(w[2].as_str());
                if rest.is_some_and(|r| r.is_empty() || r.starts_with('/') || w[2].ends_with('/')) {
                    hits.push(w[3].clone());
                }
            }
            _ => {}
        }
    }
    hits
}

// spec: AI-084
// acceptance: independent
// Klarstellung 27.12.2026, wie `apache_keeps_directory_and_subpage_apart`, aber ohne httpd.
#[test]
fn htaccess_rule_applies_to_its_own_address_only() {
    let e: Vec<Entry> = NESTED.iter().map(|(s, t)| entry(s, t)).collect();
    for code in [301_u16, 308] {
        let o = ExportOptions {
            status_code: code,
            ..ExportOptions::default()
        };
        let out = text(&e, &o);
        for (request, target) in NESTED {
            let hits = apache_hits(&out, request);
            let start = target.split('$').next().unwrap();
            assert!(
                hits.first()
                    .is_some_and(|h| h.starts_with(&format!("{NEW}{start}"))),
                "{request}: {hits:?}\n{out}"
            );
        }
        for request in NOT_NESTED {
            assert_eq!(apache_hits(&out, request), [""; 0], "{request}\n{out}");
        }
        // Verzeichnisse und Pfade ohne Dateiendung stehen nie in `Redirect`.
        for line in rules(&out) {
            assert!(!line.starts_with("Redirect "), "{line}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// nginx

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    End,
    Open,
    Close,
}

/// Zerlegt eine nginx-Datei nach den Regeln von `ngx_conf_read_token`.
fn nginx_tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            '#' => while chars.next_if(|c| *c != '\n').is_some() {},
            ';' => out.push(Token::End),
            '{' => out.push(Token::Open),
            '}' => out.push(Token::Close),
            '"' | '\'' => {
                let mut word = String::new();
                loop {
                    match chars.next().expect("offenes Anführungszeichen") {
                        '\\' => unescape(&mut word, chars.next().expect("Zeichen nach \\")),
                        x if x == c => break,
                        x => word.push(x),
                    }
                }
                assert!(
                    chars
                        .peek()
                        .is_none_or(|c| c.is_whitespace() || matches!(c, ';' | '{' | ')')),
                    "nginx verlangt nach einem Anführungszeichen Leerraum, ; oder {{"
                );
                out.push(Token::Word(word));
            }
            c => {
                let mut word = String::new();
                if c == '\\' {
                    unescape(&mut word, chars.next().expect("Zeichen nach \\"));
                } else {
                    word.push(c);
                }
                while let Some(&c) = chars.peek() {
                    if c.is_whitespace() || c == ';' || (c == '{' && !word.ends_with('$')) {
                        break;
                    }
                    chars.next();
                    if c == '\\' {
                        unescape(&mut word, chars.next().expect("Zeichen nach \\"));
                    } else {
                        word.push(c);
                    }
                }
                out.push(Token::Word(word));
            }
        }
    }
    out
}

fn unescape(word: &mut String, c: char) {
    match c {
        '"' | '\'' | '\\' => word.push(c),
        't' => word.push('\t'),
        'r' => word.push('\r'),
        'n' => word.push('\n'),
        c => {
            word.push('\\');
            word.push(c);
        }
    }
}

/// Anweisungen mit Tiefe: (Tiefe, Wörter, öffnet Block).
fn directives(text: &str) -> Vec<(usize, Vec<String>, bool)> {
    let (mut out, mut words, mut depth) = (Vec::new(), Vec::new(), 0usize);
    for t in nginx_tokens(text) {
        match t {
            Token::Word(w) => words.push(w),
            Token::End => out.push((depth, std::mem::take(&mut words), false)),
            Token::Open => {
                out.push((depth, std::mem::take(&mut words), true));
                depth += 1;
            }
            Token::Close => {
                assert!(words.is_empty(), "Anweisung ohne ;: {words:?}\n{text}");
                depth = depth.checked_sub(1).expect("überzählige }");
            }
        }
    }
    assert_eq!((depth, words.len()), (0, 0), "{text}");
    out
}

/// Prozentkodierung auflösen, wie nginx es vor `location` tut.
fn decoded(path: &str) -> String {
    let raw = path.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < raw.len() {
        if raw[i] == b'%' {
            out.push(u8::from_str_radix(&path[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

/// `$name`/`${name}` wären in `return` und in Werten von `map` Variablen.
fn assert_no_foreign_variable(target: &str) {
    assert!(!target.contains('$'), "Variable im Ziel: {target}");
}

// spec: AI-084
// acceptance: independent
// Jede Quelle ohne Query hat genau eine `location =` mit dem dekodierten Pfad, wie nginx ihn vergleicht.
#[test]
fn nginx_location_matches_the_decoded_path() {
    let e = tricky_entries();
    let out = text(&e, &options(ExportFormat::Nginx));
    let d = directives(&out);
    for (_, request, target) in tricky() {
        if request.contains('?') {
            continue;
        }
        let path = decoded(request);
        let hits: Vec<usize> = (0..d.len())
            .filter(|i| d[*i].1 == ["location", "=", &path])
            .collect();
        assert_eq!(hits.len(), 1, "{path}\n{out}");
        let (_, ret, _) = d[hits[0] + 1..]
            .iter()
            .find(|(_, w, _)| w.first().is_some_and(|w| w == "return"))
            .unwrap_or_else(|| panic!("return fehlt: {path}\n{out}"));
        assert_eq!(ret[1], "301");
        assert_no_foreign_variable(&ret[2]);
        let want = format!("{NEW}{}", target.replace('$', "%24"));
        let got = ret[2].replace("%7B", "{").replace("%7D", "}");
        assert_eq!(got, want, "{path}\n{out}");
    }
}

// spec: AI-084
// acceptance: independent
#[test]
fn nginx_targets_never_contain_variables() {
    let out = text(&tricky_entries(), &options(ExportFormat::Nginx));
    for (_, words, _) in directives(&out) {
        for w in words.iter().filter(|w| w.contains("neu.example")) {
            assert_no_foreign_variable(w);
        }
    }
}

// spec: AI-084
// acceptance: independent
#[test]
fn nginx_cannot_be_injected_through_addresses() {
    for e in attacks() {
        let out = render(std::slice::from_ref(&e), &options(ExportFormat::Nginx), []);
        for (_, words, _) in directives(&out.text) {
            assert!(
                ["location", "return", "if", "set", "map", "default", "rewrite"]
                    .contains(&words[0].as_str()),
                "{words:?}\n{}",
                out.text
            );
            assert_ne!(
                words[..],
                ["location".to_string(), "/".to_string()],
                "{}",
                out.text
            );
            if words[0] == "return" {
                assert_eq!(words.len(), 3, "{}", out.text);
                assert!(
                    words[2].starts_with(NEW) || words[2].starts_with('$'),
                    "{}",
                    out.text
                );
            }
        }
    }
}

fn many(n: usize, stem: &str) -> Vec<Entry> {
    (0..n)
        .map(|i| entry(&format!("/{stem}{i}"), &format!("/neu/{i}")))
        .collect()
}

// spec: AI-084
// acceptance: independent
#[test]
fn nginx_uses_a_map_block_from_500_entries() {
    let o = options(ExportFormat::Nginx);
    let has_map = |out: &str| {
        directives(out)
            .iter()
            .any(|(_, w, block)| *block && w[0] == "map")
    };
    let out = text(&many(499, "a"), &o);
    assert!(!has_map(&out));
    assert_eq!(out.matches("location = ").count(), 499);
    let out = text(&many(500, "a"), &o);
    assert!(has_map(&out));
    assert!(!out.contains("location = "));
    let targets = directives(&out)
        .iter()
        .filter(|(_, w, _)| w.last().is_some_and(|t| t.starts_with(NEW)))
        .count();
    assert_eq!(targets, 500);
}

// spec: AI-084
// acceptance: independent
// `nginx -t` scheitert, sobald ein Schlüssel nicht in `map_hash_bucket_size` passt (Standard 64 auf üblichen CPUs).
#[test]
fn nginx_map_with_long_addresses_sets_the_bucket_size() {
    let out = text(
        &many(500, &"sehr-lange-adresse-".repeat(12)),
        &options(ExportFormat::Nginx),
    );
    let d = directives(&out);
    let size: usize = d
        .iter()
        .find(|(_, w, _)| w[0] == "map_hash_bucket_size")
        .unwrap_or_else(|| panic!("map_hash_bucket_size fehlt: {}", &out[..600]))
        .1[1]
        .parse()
        .unwrap();
    // Schlüssel, Länge und Wertzeiger, Endezeiger.
    assert!(size >= 12 * 19 + 24, "{size}");
}

// spec: AI-084
// acceptance: independent
// nginx vergleicht Zeichenketten in `map` ohne Groß- und Kleinschreibung: Zwei Schlüssel, die sich nur darin unterscheiden,
// brechen `nginx -t` mit „conflicting parameter“ ab.
#[test]
fn nginx_map_has_no_keys_that_differ_only_in_case() {
    let out = text(
        &filled(&[
            ("/Preise", "/kosten"),
            ("/preise", "/tarife"),
            ("/PREISE?a=B", "/x"),
            ("/preise?a=b", "/y"),
        ]),
        &options(ExportFormat::Nginx),
    );
    let mut seen = std::collections::BTreeSet::new();
    for (depth, words, block) in directives(&out) {
        if block {
            seen.clear();
        } else if depth == 1 && words.len() == 2 && !words[0].starts_with('~') {
            assert!(
                seen.insert(words[0].to_ascii_lowercase()),
                "{words:?} doppelt"
            );
        }
    }
    for (request, target) in [
        ("/Preise", Some("/kosten")),
        ("/preise", Some("/tarife")),
        ("/PREISE", None),
        ("/PREISE?a=B", Some("/x")),
        ("/preise?a=b", Some("/y")),
    ] {
        assert_eq!(nginx_answer(&out, request), target.map(new), "{request}");
    }
}

/// So viele weitere Einträge, dass ein `map`-Block entsteht.
fn filled(cases: &[(&str, &str)]) -> Vec<Entry> {
    let mut e: Vec<Entry> = cases.iter().map(|(s, t)| entry(s, t)).collect();
    e.extend(many(500, "a"));
    e
}

fn new(path: &str) -> String {
    format!("{NEW}{path}")
}

type Directive = (usize, Vec<String>, bool);

/// Wert einer Variablen für eine Anfrage; `map`-Variablen nach den Regeln von nginx: erst Zeichenketten ohne Groß- und
/// Kleinschreibung, dann reguläre Ausdrücke in ihrer Reihenfolge, dann `default`.
fn nginx_value(d: &[Directive], name: &str, request: &str) -> String {
    let (path, args) = request.split_once('?').unwrap_or((request, ""));
    match name {
        "request_uri" => return request.into(),
        "uri" | "document_uri" => return decoded(path),
        "args" | "query_string" => return args.into(),
        "is_args" => return if args.is_empty() { "" } else { "?" }.into(),
        _ => {}
    }
    let at = d
        .iter()
        .position(|(_, w, block)| *block && w[0] == "map" && w[2] == format!("${name}"))
        .unwrap_or_else(|| panic!("unbekannte Variable ${name}"));
    let source = nginx_text(d, &d[at].1[1], request);
    let entries: Vec<&Vec<String>> = d[at + 1..]
        .iter()
        .take_while(|(depth, _, _)| *depth > d[at].0)
        .map(|(_, w, _)| w)
        .filter(|w| w.len() == 2)
        .collect();
    let plain = entries.iter().find(|w| {
        w[0] != "default"
            && !w[0].starts_with('~')
            && w[0]
                .strip_prefix('\\')
                .unwrap_or(&w[0])
                .eq_ignore_ascii_case(&source)
    });
    let pattern = || {
        entries.iter().find(|w| match w[0].strip_prefix('~') {
            Some(p) => match p.strip_prefix('*') {
                Some(p) => matches(&format!("(?i){p}"), &source),
                None => matches(p, &source),
            },
            None => false,
        })
    };
    plain
        .or_else(pattern)
        .or_else(|| entries.iter().find(|w| w[0] == "default"))
        .map(|w| nginx_text(d, &w[1], request))
        .unwrap_or_default()
}

/// Setzt `$name` und `${name}` ein.
fn nginx_text(d: &[Directive], text: &str, request: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let tail = rest[i + 1..].trim_start_matches('{');
        let end = tail
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(tail.len());
        out.push_str(&nginx_value(d, &tail[..end], request));
        rest = tail[end..].strip_prefix('}').unwrap_or(&tail[end..]);
    }
    out + rest
}

/// Weiterleitungsziel einer Anfrage nach der Datei: erst die `if` des `server`-Blocks (auch die Zeile, die laut Kommentar dort
/// einzufügen ist), dann `location`.
fn nginx_answer(out: &str, request: &str) -> Option<String> {
    let commented: String = out
        .lines()
        .filter_map(|l| l.trim().strip_prefix('#'))
        .filter(|l| l.contains("return"))
        .map(|l| format!("{}\n", l.trim_start_matches('#')))
        .collect();
    let mut d = directives(out);
    d.extend(directives(&commented));
    let answer = |i: usize| {
        let (_, w, _) = &d[i + 1];
        assert_eq!(w[0], "return", "{w:?}");
        nginx_text(&d, &w[2], request)
    };
    for (i, (_, w, _)) in d.iter().enumerate().filter(|(_, (_, w, _))| w[0] == "if") {
        let variable = w[1].trim_matches(|c| "($)".contains(c));
        let value = nginx_value(&d, variable, request);
        let holds = match w.get(2).map(String::as_str) {
            None | Some(")") => !value.is_empty() && value != "0",
            Some("~") => matches(&w[3], &value),
            Some("~*") => matches(&format!("(?i){}", w[3]), &value),
            Some("=") => value == w[3],
            other => panic!("unbekannte Bedingung {other:?}"),
        };
        if holds {
            return Some(answer(i));
        }
    }
    let uri = nginx_value(&d, "uri", request);
    let at = d.iter().position(|(_, w, _)| {
        w[0] == "location"
            && match w[1].as_str() {
                "=" => w[2] == uri,
                "~" => matches(&w[2], &uri),
                other => panic!("unbekannte location {other}"),
            }
    })?;
    Some(answer(at))
}

// spec: AI-084
// acceptance: independent
// Klarstellung 27.12.2026: Der `map`-Block verhält sich wie `location = …`. Ohne Query-String in der alten Adresse zählt nur
// der Pfad; eine alte Adresse mit Query-String gilt nur für genau diesen und hat Vorrang, gleich in welcher Reihenfolge.
#[test]
fn nginx_treats_query_strings_alike_with_and_without_map() {
    let cases = [
        ("/suche", "/alle/"),
        ("/suche?q=schuhe", "/schuhe/"),
        ("/alt.html", "/neu/"),
        ("/nur?id=5", "/fuenf/"),
        ("/gr%C3%B6%C3%9Fe", "/groesse/"),
        ("/f?id=1", "/eins/"),
        ("/f", "/f-neu/"),
    ];
    let small: Vec<Entry> = cases.iter().map(|(s, t)| entry(s, t)).collect();
    for e in [small, filled(&cases)] {
        let out = text(&e, &options(ExportFormat::Nginx));
        let short = &out[..out.len().min(1500)];
        for (request, target) in [
            ("/alt.html", Some("/neu/")),
            ("/alt.html?utm_source=x", Some("/neu/")),
            ("/alt.html?utm_source=x&b=%20?", Some("/neu/")),
            ("/alt.html?", Some("/neu/")),
            ("/alt.htmlx", None),
            ("/alt.html/tiefer", None),
            ("/x/alt.html", None),
            ("/altXhtml", None),
            ("/suche", Some("/alle/")),
            ("/suche?q=schuhe", Some("/schuhe/")),
            ("/suche?q=hut", Some("/alle/")),
            ("/suche?q=schuhe&utm_source=x", Some("/alle/")),
            ("/suche?x=1&q=schuhe", Some("/alle/")),
            ("/f?id=1", Some("/eins/")),
            ("/f?id=12", Some("/f-neu/")),
            ("/nur?id=5", Some("/fuenf/")),
            ("/nur?id=6", None),
            ("/nur", None),
            ("/gr%C3%B6%C3%9Fe?a=1", Some("/groesse/")),
            // `location` vergleicht den dekodierten Pfad; die Schreibweise der Kodierung spielt keine Rolle.
            ("/gr%c3%b6%c3%9fe", Some("/groesse/")),
        ] {
            assert_eq!(
                nginx_answer(&out, request),
                target.map(new),
                "{request}\n{short}"
            );
        }
    }
}

// spec: AI-084
// acceptance: independent
// Klarstellung 27.12.2026: Die Seite mit `Still Live` unterscheidet sich nur in der Schreibweise von der alten Adresse. Nur die
// alte Schreibweise wird umgeleitet, sonst entstünde bei gleichem Ziel sogar eine Schleife.
#[test]
fn nginx_redirects_only_the_meant_spelling() {
    let cases = [
        ("/Kontakt.html", "/kontakt.html"),
        ("/Team", "/menschen/"),
        ("/Suche?Q=a", "/treffer/"),
    ];
    let small: Vec<Entry> = cases.iter().map(|(s, t)| entry(s, t)).collect();
    let live = [new("/kontakt.html"), new("/team"), new("/suche?q=a")];
    for e in [small, filled(&cases)] {
        let out = render(&e, &options(ExportFormat::Nginx), live.iter().map(|a| &**a)).text;
        let short = &out[..out.len().min(1500)];
        for (request, target) in [
            ("/Kontakt.html", Some("/kontakt.html")),
            ("/Kontakt.html?utm_source=x", Some("/kontakt.html")),
            ("/kontakt.html", None),
            ("/kontakt.html?utm_source=x", None),
            ("/Team", Some("/menschen/")),
            ("/team", None),
            ("/Suche?Q=a", Some("/treffer/")),
            ("/suche?q=a", None),
        ] {
            assert_eq!(
                nginx_answer(&out, request),
                target.map(new),
                "{request}\n{short}"
            );
        }
    }
}

// spec: AI-084
// acceptance: independent
#[test]
fn nginx_map_redirects_every_tricky_address() {
    let mut e = tricky_entries();
    e.extend(many(500, "a"));
    let out = text(&e, &options(ExportFormat::Nginx));
    for (_, request, target) in tricky() {
        let got = nginx_answer(&out, request).unwrap_or_else(|| panic!("{request}\n{out}"));
        assert_eq!(loose(&got), loose(&new(target)), "{request}");
    }
}

// spec: AI-084
// acceptance: independent
#[test]
fn nginx_map_keeps_tricky_addresses_apart_from_syntax() {
    let mut e = tricky_entries();
    e.extend(many(500, "a"));
    let out = text(&e, &options(ExportFormat::Nginx));
    let d = directives(&out);
    for (_, words, _) in &d {
        for w in words.iter().filter(|w| w.contains("neu.example")) {
            assert_no_foreign_variable(w);
        }
    }
    let mut a = attacks();
    a.extend(many(500, "a"));
    let out = render(&a, &options(ExportFormat::Nginx), []);
    for (depth, words, _) in directives(&out.text) {
        if words.last().is_some_and(|w| w.contains("boese.example")) {
            assert!(words.last().unwrap().starts_with(NEW), "{words:?}");
        }
        assert!(depth > 0 || words[0] != "include", "{words:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Echtes Apache

struct Httpd {
    child: std::process::Child,
    port: u16,
    _dir: tempfile_dir::Dir,
}

impl Drop for Httpd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

mod tempfile_dir {
    use std::path::PathBuf;
    pub struct Dir(pub PathBuf);
    impl Dir {
        pub fn new() -> Self {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("os-r01-acc-{}-{n}", std::process::id()));
            std::fs::create_dir_all(p.join("root")).unwrap();
            Self(p.canonicalize().unwrap())
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn httpd(htaccess: &str) -> Httpd {
    let program = std::env::var_os("OPENSPIDER_ACCEPT_HTTPD").expect("OPENSPIDER_ACCEPT_HTTPD");
    let modules = std::env::var_os("OPENSPIDER_ACCEPT_HTTPD_MODULES")
        .expect("OPENSPIDER_ACCEPT_HTTPD_MODULES");
    let dir = tempfile_dir::Dir::new();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let load: String = [
        ("mpm_prefork", true),
        ("unixd", false),
        ("authz_core", true),
        ("alias", true),
        ("rewrite", true),
    ]
    .iter()
    .filter_map(|(name, required)| {
        let file: PathBuf = Path::new(&modules).join(format!("mod_{name}.so"));
        assert!(file.exists() || !required, "{}", file.display());
        file.exists()
            .then(|| format!("LoadModule {name}_module \"{}\"\n", file.display()))
    })
    .collect();
    let base = dir.0.display();
    std::fs::write(dir.0.join("root").join(".htaccess"), htaccess).unwrap();
    std::fs::write(
        dir.0.join("httpd.conf"),
        format!(
            "ServerRoot \"{base}\"\nListen 127.0.0.1:{port}\nServerName localhost\nPidFile \"{base}/pid\"\n{load}\
             DefaultRuntimeDir \"{base}\"\nErrorLog \"{base}/error.log\"\nDocumentRoot \"{base}/root\"\n\
             <Directory \"{base}/root\">\nAllowOverride All\nOptions FollowSymLinks\nRequire all granted\n</Directory>\n"
        ),
    )
    .unwrap();
    let child = std::process::Command::new(program)
        .args(["-X", "-f"])
        .arg(dir.0.join("httpd.conf"))
        .spawn()
        .unwrap();
    let out = Httpd {
        child,
        port,
        _dir: dir,
    };
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "httpd startet nicht"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    out
}

/// Status und `Location` einer Anfrage, unverändert über TCP.
fn get(h: &Httpd, target: &str) -> (u16, Option<String>) {
    let mut s = TcpStream::connect(("127.0.0.1", h.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "GET {target} HTTP/1.1\r\nHost: www.alt.example\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text.split(' ').nth(1).unwrap().parse().unwrap();
    let location = text
        .lines()
        .take_while(|l| !l.is_empty())
        .find_map(|l| l.strip_prefix("Location: ").map(str::to_string));
    (status, location)
}

/// Vergleichsform: `$`, Klammern, `'`, `;` dürfen kodiert oder roh stehen.
fn loose(url: &str) -> String {
    let mut out = url.to_string();
    for (coded, raw) in [
        ("%24", "$"),
        ("%7B", "{"),
        ("%7D", "}"),
        ("%27", "'"),
        ("%3B", ";"),
    ] {
        out = out.replace(coded, raw);
    }
    out
}

// spec: AI-084
// acceptance: independent
#[test]
#[ignore = "Manuell: AI-084 – Protokoll M4-Q02 (braucht httpd: OPENSPIDER_ACCEPT_HTTPD, OPENSPIDER_ACCEPT_HTTPD_MODULES)"]
fn apache_serves_every_redirect() {
    for code in [301_u16, 308] {
        let o = ExportOptions {
            status_code: code,
            ..ExportOptions::default()
        };
        let out = text(&tricky_entries(), &o);
        let h = httpd(&out);
        let mut wrong = Vec::new();
        for (_, request, target) in tricky() {
            let got = get(&h, request);
            let want = format!("{NEW}{target}");
            if got.0 != code || got.1.as_deref().map(loose) != Some(loose(&want)) {
                wrong.push(format!("{request} → {got:?}, erwartet {code} {want}"));
            }
        }
        assert!(wrong.is_empty(), "{}\n\n{out}", wrong.join("\n"));
        // Andere Adressen bleiben, wie sie sind.
        for request in [
            "/axb+c(d)",
            "/suche",
            "/suche?q=schuhe2",
            "/suche?xq=schuhe",
            "/s?q=aXbc&x=1",
            "/unbekannt",
        ] {
            let got = get(&h, request);
            assert_eq!(got.0, 404, "{request}: {got:?}\n{out}");
        }
    }
}

// spec: AI-084
// acceptance: independent
// Klarstellung 27.12.2026: Jede Regel gilt nur für ihre alte Adresse, ohne dass der Export die übrigen Adressen kennt.
#[test]
#[ignore = "Manuell: AI-084 – Protokoll M4-Q02 (braucht httpd: OPENSPIDER_ACCEPT_HTTPD, OPENSPIDER_ACCEPT_HTTPD_MODULES)"]
fn apache_keeps_directory_and_subpage_apart() {
    let e: Vec<Entry> = NESTED.iter().map(|(s, t)| entry(s, t)).collect();
    let out = text(&e, &ExportOptions::default());
    let h = httpd(&out);
    for (request, target) in NESTED {
        let (status, location) = get(&h, request);
        let want = (301, Some(loose(&new(target))));
        let got = (status, location.as_deref().map(loose));
        assert_eq!(got, want, "{request}\n{out}");
    }
    for request in NOT_NESTED {
        assert_eq!(get(&h, request).0, 404, "{request}\n{out}");
    }
}

// spec: AI-084
// acceptance: independent
// Liegt das Ziel unter der Quelle, darf die Regel das Ziel nicht wieder treffen, auch wenn es kein bekanntes Ziel ist.
#[test]
#[ignore = "Manuell: AI-084 – Protokoll M4-Q02 (braucht httpd: OPENSPIDER_ACCEPT_HTTPD, OPENSPIDER_ACCEPT_HTTPD_MODULES)"]
fn apache_does_not_loop_when_the_target_lies_below_the_source() {
    let cases = [
        ("/shop", "/shop/neu/"),
        ("/hilfe/", "/hilfe/kontakt.html"),
        ("/de/", "/de/start/?a=1"),
    ];
    let e: Vec<Entry> = cases.iter().map(|(s, t)| entry(s, t)).collect();
    let out = render(&e, &ExportOptions::default(), []).text;
    let h = httpd(&out);
    for (source, target) in cases {
        assert_eq!(get(&h, source).1, Some(format!("{NEW}{target}")), "{out}");
        assert_eq!(get(&h, target).0, 404, "{target}\n{out}");
    }
}

// spec: AI-084
// acceptance: independent
#[test]
#[ignore = "Manuell: AI-084 – Protokoll M4-Q02 (braucht httpd: OPENSPIDER_ACCEPT_HTTPD, OPENSPIDER_ACCEPT_HTTPD_MODULES)"]
fn apache_loads_attack_files_and_never_leaves_the_new_site() {
    for e in attacks() {
        let out = render(std::slice::from_ref(&e), &ExportOptions::default(), []);
        let h = httpd(&out.text);
        for request in ["/", "/unbekannt", "/x"] {
            let got = get(&h, request);
            assert_eq!(got.0, 404, "{e:?} {got:?}\n{}", out.text);
        }
    }
}

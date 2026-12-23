//! Musterschlüssel (CRAWL-152): fasst URLs derselben Bauart zusammen.
//!
//! Reine Funktionen ohne Zustand, gerechnet wird auf der normalisierten, kodierten URL (CRAWL-003):
//!
//! 1. Vorrangregeln (`limits.pattern_rules`): Das erste Muster, das die ganze URL trifft, ist selbst der Schlüssel.
//! 2. Sonst Host (mit abweichendem Port, ohne Schema), Pfadstamm und die Namen der Query-Parameter, z. B.
//!    `site.test/produkte/{n}/bilder?farbe&groesse`.
//!
//! Die Platzhalter `{n}` und `{id}` sind im Schlüssel eindeutig: Geschweifte Klammern stehen im Pfad einer
//! normalisierten URL nur kodiert.

use std::fmt::Write as _;

use url::Url;

use crate::rules::{RuleError, RuleSet, RuleWarning};

/// Platzhalter eines Segments nur aus Ziffern.
pub const NUMBER: &str = "{n}";
/// Platzhalter eines Segments, das als Kennung gilt.
pub const IDENTIFIER: &str = "{id}";

/// Musterschlüssel einer URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternKey {
    /// Der Schlüssel; bei einer Vorrangregel deren Regex.
    pub text: String,
    /// Der Schlüssel stammt aus einer Vorrangregel.
    pub by_rule: bool,
    /// Das Muster wird gezählt und gedeckelt: Es hat einen Platzhalter, einen Parameter oder eine Vorrangregel.
    pub tracked: bool,
}

impl PatternKey {
    /// Pfad des Schlüssels; bei einer Vorrangregel leer.
    fn path(&self) -> &str {
        if self.by_rule {
            return "";
        }
        let stem = self.text.split('?').next().unwrap_or_default();
        stem.split_once('/').map_or("", |(_, path)| path)
    }

    /// Zwei `{n}`-Segmente unmittelbar hintereinander (Jahr und Monat eines Archivs).
    pub fn numeric_pair(&self) -> bool {
        let segments: Vec<&str> = self.path().split('/').collect();
        segments
            .windows(2)
            .any(|w| w[0] == NUMBER && w[1] == NUMBER)
    }

    /// Erster Parametername in der Reihenfolge der URL `url`, der in `names` steht (ohne Groß-/Kleinschreibung), in ihrer
    /// Schreibweise. `None` bei einer Vorrangregel.
    pub fn counter_name<'u>(&self, url: &'u Url, names: &[String]) -> Option<&'u str> {
        if self.by_rule {
            return None;
        }
        raw_names(url).find(|param| {
            let decoded = percent_encoding::percent_decode_str(param)
                .decode_utf8_lossy()
                .to_lowercase();
            names.iter().any(|n| n.to_lowercase() == decoded)
        })
    }
}

/// Bildet Musterschlüssel nach der Konfiguration (`limits.pattern_rules`, `limits.pattern_id_min_length`).
#[derive(Debug)]
pub struct PatternKeyer {
    rules: RuleSet,
    id_min_length: usize,
}

impl PatternKeyer {
    /// Übersetzt die Vorrangregeln (Vollübereinstimmung, Dialekt wie Include/Exclude).
    pub fn new(rules: &[String], id_min_length: u32) -> Result<Self, RuleError> {
        Ok(PatternKeyer {
            rules: RuleSet::compile(rules, &[], false)?,
            id_min_length: id_min_length as usize,
        })
    }

    /// Schlüssel einer normalisierten URL; `encoded` ist ihre kodierte Form.
    pub fn key(&self, url: &Url, encoded: &str) -> PatternKey {
        if let Some(rule) = self.rules.first_include(encoded) {
            return PatternKey {
                text: rule.to_string(),
                by_rule: true,
                tracked: true,
            };
        }
        let (mut text, placeholder) = pattern_stem(url, self.id_min_length);
        let names = param_names(url);
        if !names.is_empty() {
            text.push('?');
            text.push_str(&names.join("&"));
        }
        PatternKey {
            text,
            by_rule: false,
            tracked: placeholder || !names.is_empty(),
        }
    }

    /// Pfadstamm: der Schlüssel ohne Parameter, auch wenn eine Vorrangregel trifft (CRAWL-153, Signal `params`).
    pub fn stem(&self, url: &Url) -> String {
        pattern_stem(url, self.id_min_length).0
    }

    /// Vorrangregeln, deren Abgleich zu aufwendig war (siehe [`RuleSet::take_warnings`]).
    pub fn take_warnings(&self) -> Vec<RuleWarning> {
        self.rules.take_warnings()
    }
}

/// Host (mit abweichendem Port) in der Schreibweise des Schlüssels.
pub fn pattern_host(url: &Url) -> String {
    let mut out = url.host_str().unwrap_or_default().to_ascii_lowercase();
    if let Some(port) = url.port() {
        let _ = write!(out, ":{port}");
    }
    out
}

/// Pfadsegmente ohne führenden und ohne abschließenden Schrägstrich, unverändert; leer für die Wurzel.
pub fn path_segments(url: &Url) -> Vec<&str> {
    let path = url.path();
    let path = path.strip_prefix('/').unwrap_or(path);
    let path = path.strip_suffix('/').unwrap_or(path);
    if path.is_empty() {
        Vec::new()
    } else {
        path.split('/').collect()
    }
}

/// Namen der Query-Parameter in kodierter Schreibweise, sortiert und ohne Doppelte.
pub fn param_names(url: &Url) -> Vec<&str> {
    let mut names: Vec<&str> = raw_names(url).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// Namen der Query-Parameter in der Reihenfolge der URL, auch doppelte.
fn raw_names(url: &Url) -> impl Iterator<Item = &str> {
    let pairs = url.query().unwrap_or_default().split('&');
    pairs
        .filter(|p| !p.is_empty())
        .map(|p| p.split_once('=').map_or(p, |(name, _)| name))
}

/// Host und Pfad mit Platzhaltern; der zweite Wert sagt, ob ein Platzhalter vorkommt.
fn pattern_stem(url: &Url, id_min_length: usize) -> (String, bool) {
    let mut out = pattern_host(url);
    let segments = path_segments(url);
    if segments.is_empty() {
        out.push('/');
    }
    let mut placeholder = false;
    for segment in segments {
        out.push('/');
        let replaced = placeholder_of(segment, id_min_length);
        placeholder |= replaced.is_some();
        out.push_str(replaced.unwrap_or(segment));
    }
    (out, placeholder)
}

fn placeholder_of(segment: &str, id_min_length: usize) -> Option<&'static str> {
    let bytes = segment.as_bytes();
    if !bytes.is_empty() && bytes.iter().all(u8::is_ascii_digit) {
        Some(NUMBER)
    } else if bytes.len() >= id_min_length
        && bytes.iter().all(|b| b.is_ascii_hexdigit() || *b == b'-')
        && bytes.iter().any(u8::is_ascii_hexdigit)
    {
        Some(IDENTIFIER)
    } else {
        None
    }
}

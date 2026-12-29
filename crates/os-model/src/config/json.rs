//! Konfigurationsprofile als JSON (OUT-288).
//!
//! Beide Formate teilen sich den Lese- und den Schreibweg von [`super::io`]:
//!
//! * **Lesen:** [`parse_document`] liest JSON in denselben Baum mit Textbereichen, den der TOML-Parser liefert. Alles
//!   danach (Standardwerte, unbekannte Schlüssel, Typfehler mit Zeile/Spalte, Versionen) ist derselbe Code. `null` gilt
//!   als fehlendes Feld, `$schema` auf oberster Ebene wird übergangen.
//! * **Schreiben:** [`from_toml`] formt den fertigen TOML-Text um, statt die Konfiguration ein zweites Mal zu
//!   serialisieren. Reihenfolge und Werte sind dadurch immer dieselben, `null` kommt nicht vor.
//!
//! Der Inhalt entscheidet über das Format ([`is_json`]), nicht die Dateiendung.

use std::borrow::Cow;
use std::path::Path;

use serde_json::Value;
use toml::de::{DeArray, DeTable, DeValue};
use toml::Spanned;

use super::io::{line_col, syntax_error, ConfigLoadError};

/// Dateiendung eines JSON-Profils (ohne führenden Punkt).
pub const JSON_PROFILE_EXTENSION: &str = "osconfig.json";

/// Verweis auf das JSON-Schema für Editoren (`$schema`); beim Laden ohne Bedeutung.
pub const JSON_SCHEMA_URL: &str =
    "https://raw.githubusercontent.com/wojcikdominik/openspider/main/docs/spec/schemas/osconfig.schema.json";

/// Tiefste erlaubte Verschachtelung (die Konfiguration selbst braucht weniger als zehn Ebenen).
const MAX_DEPTH: usize = 80;

/// Format eines Konfigurationsprofils.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileFormat {
    /// `.osconfig`, das Standardformat.
    Toml,
    /// `.osconfig.json`.
    Json,
}

impl ProfileFormat {
    /// Format einer zu schreibenden Datei nach ihrer Endung: `.json` → JSON, sonst TOML.
    pub fn for_output(path: &Path) -> Self {
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            ProfileFormat::Json
        } else {
            ProfileFormat::Toml
        }
    }

    /// Format eines gelesenen Textes nach seinem Inhalt.
    pub fn of_text(src: &str) -> Self {
        if is_json(src) {
            ProfileFormat::Json
        } else {
            ProfileFormat::Toml
        }
    }
}

/// Ob `name` wie eine Profildatei aussieht (`….osconfig` oder `….osconfig.json`) und nicht wie ein Profilname.
pub fn is_profile_file_name(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "osconfig") || json_stem(path).is_some()
}

/// Profilname einer Datei: der Dateiname ohne `.osconfig`, `.osconfig.json` oder eine andere letzte Endung.
pub fn profile_file_stem(path: &Path) -> Option<&str> {
    json_stem(path).or_else(|| path.file_stem().and_then(|n| n.to_str()))
}

fn json_stem(path: &Path) -> Option<&str> {
    let name = path.file_name()?.to_str()?;
    let at = name.len().checked_sub(JSON_PROFILE_EXTENSION.len() + 1)?;
    let (stem, ending) = (name.get(..at)?, name.get(at..)?);
    (!stem.is_empty()
        && ending
            .strip_prefix('.')
            .is_some_and(|e| e.eq_ignore_ascii_case(JSON_PROFILE_EXTENSION)))
    .then_some(stem)
}

fn without_bom(src: &str) -> &str {
    src.strip_prefix('\u{feff}').unwrap_or(src)
}

/// JSON beginnt nach optionalem BOM und Leerraum mit `{`; eine TOML-Datei kann so nicht beginnen.
pub(super) fn is_json(src: &str) -> bool {
    without_bom(src)
        .trim_start_matches([' ', '\t', '\r', '\n'])
        .starts_with('{')
}

/// Liest ein Profil (ohne BOM) in den gemeinsamen Baum, je nach Inhalt als JSON oder TOML.
pub(super) fn parse_document(src: &str) -> Result<Spanned<DeTable<'_>>, ConfigLoadError> {
    if !is_json(src) {
        return DeTable::parse(src).map_err(|e| syntax_error(src, &e));
    }
    let mut p = Parser { src, pos: 0 };
    p.space();
    let start = p.pos;
    let mut root = p.object(0)?;
    let span = start..p.pos;
    p.space();
    if p.pos < src.len() {
        return Err(p.error(p.pos, "nach dem Ende des Objekts steht noch Text"));
    }
    root.remove("$schema");
    Ok(Spanned::new(span, root))
}

/// Ein kleiner JSON-Leser (RFC 8259) mit Textbereichen; `serde_json` kennt die Positionen der Schlüssel nicht. Meldungen
/// geben nie Inhalte der Datei wieder.
struct Parser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn error(&self, at: usize, message: &str) -> ConfigLoadError {
        let (line, column) = line_col(self.src, at);
        ConfigLoadError {
            file: None,
            line: Some(line),
            column: Some(column),
            field: None,
            message: format!("kein gültiges JSON: {message}"),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.pos += usize::from(found);
        found
    }

    /// Nach einem Element: `true` = es folgt ein weiteres, `false` = `close` erreicht.
    fn next_item(&mut self, close: u8) -> Result<bool, ConfigLoadError> {
        self.space();
        if self.eat(b',') {
            self.space();
            return Ok(true);
        }
        if self.eat(close) {
            return Ok(false);
        }
        Err(self.error(
            self.pos,
            &format!("',' oder '{}' erwartet", char::from(close)),
        ))
    }

    fn object(&mut self, depth: usize) -> Result<DeTable<'a>, ConfigLoadError> {
        if depth > MAX_DEPTH {
            return Err(self.error(self.pos, "zu tief verschachtelt"));
        }
        self.pos += 1; // `{`
        let mut table = DeTable::new();
        // Auch ein Schlüssel mit `null` zählt für die Prüfung auf Doppelte.
        let mut seen = std::collections::BTreeSet::new();
        self.space();
        if self.eat(b'}') {
            return Ok(table);
        }
        loop {
            let start = self.pos;
            if self.peek() != Some(b'"') {
                return Err(self.error(start, "Schlüssel in Anführungszeichen erwartet"));
            }
            let key = self.string()?;
            let span = start..self.pos;
            if !seen.insert(key.clone()) {
                return Err(self.error(start, "doppelter Schlüssel"));
            }
            self.space();
            if !self.eat(b':') {
                return Err(self.error(self.pos, "':' erwartet"));
            }
            self.space();
            if let Some(value) = self.value(depth)? {
                table.insert(Spanned::new(span, Cow::Owned(key)), value);
            }
            if !self.next_item(b'}')? {
                return Ok(table);
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<DeArray<'a>, ConfigLoadError> {
        if depth > MAX_DEPTH {
            return Err(self.error(self.pos, "zu tief verschachtelt"));
        }
        self.pos += 1; // `[`
        let mut array = DeArray::new();
        self.space();
        if self.eat(b']') {
            return Ok(array);
        }
        loop {
            let start = self.pos;
            match self.value(depth)? {
                Some(value) => array.push(value),
                None => return Err(self.error(start, "null ist in einer Liste nicht erlaubt")),
            }
            if !self.next_item(b']')? {
                return Ok(array);
            }
        }
    }

    /// Ein Wert; `None` für `null`.
    fn value(&mut self, depth: usize) -> Result<Option<Spanned<DeValue<'a>>>, ConfigLoadError> {
        let start = self.pos;
        let value = match self.peek() {
            Some(b'{') => DeValue::Table(self.object(depth + 1)?),
            Some(b'[') => DeValue::Array(self.array(depth + 1)?),
            Some(b'"') => DeValue::String(Cow::Owned(self.string()?)),
            Some(b'-' | b'0'..=b'9') => self.number()?,
            Some(b't') if self.word("true") => DeValue::Boolean(true),
            Some(b'f') if self.word("false") => DeValue::Boolean(false),
            Some(b'n') if self.word("null") => return Ok(None),
            _ => return Err(self.error(start, "Wert erwartet")),
        };
        Ok(Some(Spanned::new(start..self.pos, value)))
    }

    fn word(&mut self, word: &str) -> bool {
        let found = self.src[self.pos..].starts_with(word);
        if found {
            self.pos += word.len();
        }
        found
    }

    fn string(&mut self) -> Result<String, ConfigLoadError> {
        let start = self.pos;
        let mut at = start + 1;
        let bytes = self.src.as_bytes();
        loop {
            match bytes.get(at) {
                None => return Err(self.error(start, "Zeichenkette ohne Ende")),
                Some(b'"') => break,
                Some(b'\\') => at += 2,
                Some(0..=0x1f) => return Err(self.error(at, "Steuerzeichen in einer Zeichenkette")),
                Some(_) => at += 1,
            }
        }
        self.pos = at + 1;
        serde_json::from_str(&self.src[start..self.pos])
            .map_err(|_| self.error(start, "ungültige Maskierung in einer Zeichenkette"))
    }

    fn number(&mut self) -> Result<DeValue<'a>, ConfigLoadError> {
        let start = self.pos;
        while matches!(
            self.peek(),
            Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
        ) {
            self.pos += 1;
        }
        let text = &self.src[start..self.pos];
        let bad = || self.error(start, "ungültige Zahl");
        // Schreibweise nach JSON prüfen, dann vom TOML-Parser lesen lassen: So gelten dieselben Zahlenregeln. `serde_json`
        // eignet sich dafür nicht, es hält den ausgeschriebenen größten Wert (309 Stellen) für unendlich.
        if !is_json_number(text) || !text.parse::<f64>().is_ok_and(f64::is_finite) {
            return Err(bad());
        }
        DeValue::parse(text)
            .map(Spanned::into_inner)
            .map_err(|_| bad())
    }
}

/// Zahl nach RFC 8259: `-`? Ganzzahl ohne führende Null, dann Nachkommastellen und Exponent, beide optional.
fn is_json_number(text: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (text, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let whole = whole.strip_prefix('-').unwrap_or(whole);
    digits(whole)
        && (whole == "0" || !whole.starts_with('0'))
        && fraction.is_none_or(digits)
        && exponent.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)))
}

/// Formt den TOML-Text eines geschriebenen Profils in JSON um: gleiche Reihenfolge, zwei Leerzeichen Einrückung, LF.
pub(super) fn from_toml(text: &str) -> Result<String, String> {
    let doc = DeTable::parse(text).map_err(|e| e.message().to_string())?;
    let mut out = String::with_capacity(text.len() * 2);
    write_table(doc.get_ref(), 0, Some(JSON_SCHEMA_URL), &mut out)?;
    out.push('\n');
    Ok(out)
}

fn indent(level: usize, out: &mut String) {
    out.push('\n');
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn quote(text: &str, out: &mut String) {
    out.push_str(&Value::from(text).to_string());
}

fn write_table(
    table: &DeTable<'_>,
    level: usize,
    schema: Option<&str>,
    out: &mut String,
) -> Result<(), String> {
    // Die Tabelle ist nach Namen sortiert; die Textbereiche stellen die Reihenfolge der TOML-Datei wieder her.
    let mut entries: Vec<_> = table.iter().collect();
    entries.sort_by_key(|(key, _)| key.span().start);
    if entries.is_empty() && schema.is_none() {
        out.push_str("{}");
        return Ok(());
    }
    out.push('{');
    let mut first = true;
    if let Some(url) = schema {
        indent(level + 1, out);
        out.push_str("\"$schema\": ");
        quote(url, out);
        first = false;
    }
    for (key, value) in entries {
        if !first {
            out.push(',');
        }
        first = false;
        indent(level + 1, out);
        quote(key.get_ref(), out);
        out.push_str(": ");
        write_value(value.get_ref(), level + 1, out)?;
    }
    indent(level, out);
    out.push('}');
    Ok(())
}

fn write_value(value: &DeValue<'_>, level: usize, out: &mut String) -> Result<(), String> {
    match value {
        DeValue::String(s) => quote(s, out),
        DeValue::Integer(i) => out.push_str(i.as_str()),
        DeValue::Float(f) => {
            let text = f.as_str();
            if !text.parse::<f64>().is_ok_and(f64::is_finite) {
                return Err("JSON kennt keine unendlichen Zahlen".to_string());
            }
            out.push_str(text);
            if !text.contains('.') && !text.contains(['e', 'E']) {
                out.push_str(".0");
            }
        }
        DeValue::Boolean(b) => out.push_str(if *b { "true" } else { "false" }),
        DeValue::Datetime(d) => quote(&d.to_string(), out),
        DeValue::Table(t) => write_table(t, level, None, out)?,
        DeValue::Array(a) if a.is_empty() => out.push_str("[]"),
        DeValue::Array(a) => {
            out.push('[');
            for (i, item) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                indent(level + 1, out);
                write_value(item.get_ref(), level + 1, out)?;
            }
            indent(level, out);
            out.push(']');
        }
    }
    Ok(())
}

/// Ob ein TOML-Text Kommentare enthält (sie gehen beim Umwandeln verloren). `false` für JSON und unlesbaren Text.
pub fn has_comments(src: &str) -> bool {
    let src = without_bom(src);
    if is_json(src) || !src.contains('#') {
        return false;
    }
    let Ok(doc) = DeTable::parse(src) else {
        return false;
    };
    // Ein `#` außerhalb aller Schlüssel und Zeichenketten leitet einen Kommentar ein.
    let mut texts = Vec::new();
    text_spans(doc.get_ref(), &mut texts);
    src.match_indices('#')
        .any(|(at, _)| !texts.iter().any(|t| t.contains(&at)))
}

fn text_spans(table: &DeTable<'_>, out: &mut Vec<std::ops::Range<usize>>) {
    for (key, value) in table.iter() {
        out.push(key.span());
        value_spans(value, out);
    }
}

fn value_spans(value: &Spanned<DeValue<'_>>, out: &mut Vec<std::ops::Range<usize>>) {
    match value.get_ref() {
        DeValue::String(_) => out.push(value.span()),
        DeValue::Table(t) => text_spans(t, out),
        DeValue::Array(a) => a.iter().for_each(|item| value_spans(item, out)),
        _ => {}
    }
}

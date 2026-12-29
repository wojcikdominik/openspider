//! Laden und Speichern von `.osconfig`-Dateien (TOML und JSON) sowie das Standard-Profil (CRAWL-132, OUT-220, OUT-221,
//! OUT-288; die Eigenheiten des JSON-Formats stehen in [`super::json`]).
//!
//! * Laden: fehlende Schlüssel = Standardwert, Kommentare sind erlaubt, unbekannte Schlüssel erzeugen eine
//!   Warnung mit Feldpfad (Laden geht weiter), Typfehler sind Fehler mit Zeile/Spalte, eine neuere
//!   `schema_version` lädt mit Warnung.
//! * Schreiben: alle Werte, in Felddeklarationsreihenfolge (stabil), `generator`-Zeile; Schreiben →
//!   Laden → Schreiben ist byte-identisch.
//! * Passwörter stehen nie im Profil: `auth.basic` kennt nur `secret_ref`. Ein trotzdem vorhandenes Feld
//!   wie `password` wird als unbekannt gemeldet und nie übernommen.
//! * Standard-Profil: `<settings>/default.osconfig`; das Einstellungsverzeichnis kommt als Parameter, damit
//!   `os-model` keine Benutzerpfade (`dirs`) kennen muss.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;
use toml::de::{DeTable, DeValue};

use crate::config::json::{self, ProfileFormat};
use crate::config::schema::{array_items, deref, json_schema, object_properties};
use crate::config::set::{expectation, is_choice, is_unknown_choice};
use crate::config::validate::{ConfigIssue, ConfigIssueKind, ValidationReport};
use crate::config::{CrawlConfig, CONFIG_SCHEMA_VERSION};
use crate::error::ModelError;

/// Dateiname des Standard-Profils im Einstellungsordner (OUT-220/OUT-227).
pub const DEFAULT_PROFILE_FILE: &str = "default.osconfig";

/// Eine geladene Konfiguration samt Warnungen.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedConfig {
    /// Die Konfiguration (fehlende Schlüssel mit Standardwerten).
    pub config: CrawlConfig,
    /// Warnungen: unbekannte Schlüssel (mit Feldpfad und Zeile), neuere `schema_version`.
    pub warnings: Vec<ConfigIssue>,
    /// Version der Datei, wenn sie älter war als [`CONFIG_SCHEMA_VERSION`] (OUT-226): die Konfiguration im Speicher
    /// trägt dann bereits die aktuelle Version, neue Abschnitte haben ihre Standardwerte. Die Datei selbst bleibt
    /// unverändert, bis [`CrawlConfig::migrate_file`] sie umschreibt.
    pub migrated_from: Option<u32>,
    locations: BTreeMap<String, (u32, u32)>,
}

impl LoadedConfig {
    /// Eine Konfiguration, die nicht aus einer Datei stammt (keine Warnungen, keine Positionen).
    pub fn from_config(config: CrawlConfig) -> Self {
        LoadedConfig {
            config,
            warnings: Vec::new(),
            migrated_from: None,
            locations: BTreeMap::new(),
        }
    }

    /// Zeile und Spalte (1-basiert) des Schlüssels `path` in der Quelldatei.
    pub fn location(&self, path: &str) -> Option<(u32, u32)> {
        self.locations.get(path).copied()
    }

    /// Wie [`CrawlConfig::validate`], aber mit Zeile/Spalte der betroffenen Schlüssel in den Meldungen.
    pub fn validate(&self) -> ValidationReport {
        let mut rep = self.config.validate();
        rep.locate(&self.locations);
        rep
    }
}

/// Fehler beim Laden einer Konfiguration: Syntaxfehler, Typfehler oder nicht lesbare Datei.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigLoadError {
    /// Datei, falls aus einer Datei geladen.
    pub file: Option<PathBuf>,
    /// Zeile (1-basiert).
    pub line: Option<u32>,
    /// Spalte (1-basiert).
    pub column: Option<u32>,
    /// Feldpfad des fehlerhaften Wertes, z. B. `limits.max_depth`.
    pub field: Option<String>,
    /// Fehlerbeschreibung.
    pub message: String,
}

impl fmt::Display for ConfigLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(file) = &self.file {
            write!(f, "{}: ", file.display())?;
        }
        if let (Some(l), Some(c)) = (self.line, self.column) {
            write!(f, "Zeile {l}, Spalte {c}: ")?;
        }
        if let Some(field) = &self.field {
            write!(f, "{field}: ")?;
        }
        f.write_str(&self.message)
    }
}

impl std::error::Error for ConfigLoadError {}

impl From<ConfigLoadError> for ModelError {
    fn from(e: ConfigLoadError) -> Self {
        ModelError::Config(e.to_string())
    }
}

impl CrawlConfig {
    /// Lädt ein Profil aus Text: TOML (Kommentare erlaubt) oder JSON, erkannt am Inhalt. Siehe Moduldokumentation.
    pub fn load_str(src: &str) -> Result<LoadedConfig, ConfigLoadError> {
        let src = src.strip_prefix('\u{feff}').unwrap_or(src);
        let (doc, mut config) = parse(src)?;

        let mut warnings = Vec::new();
        let file_version = file_version(&doc);
        if let Some(v) = newer(file_version) {
            warnings.push(ConfigIssue::new(
                ConfigIssueKind::NewerSchemaVersion,
                "schema_version",
                format!(
                    "Datei hat schema_version {v}, unterstützt wird {CONFIG_SCHEMA_VERSION}; \
                     unbekannte Schlüssel werden ignoriert"
                ),
            ));
        }

        let mut walk = Walk {
            src,
            root: json_schema(),
            unknown: Vec::new(),
            locations: BTreeMap::new(),
        };
        walk.table(doc.get_ref(), Some(walk.root), "");
        if let Some(v) = warnings.first_mut() {
            v.line = walk.locations.get("schema_version").map(|l| l.0);
            v.column = walk.locations.get("schema_version").map(|l| l.1);
        }
        walk.unknown.sort_by_key(|w| (w.line, w.column));
        warnings.append(&mut walk.unknown);

        let migrated_from = file_version
            .filter(|v| (1..i64::from(CONFIG_SCHEMA_VERSION)).contains(v))
            .and_then(|v| u32::try_from(v).ok());
        if migrated_from.is_some() {
            config.schema_version = CONFIG_SCHEMA_VERSION;
        }

        Ok(LoadedConfig {
            config,
            warnings,
            migrated_from,
            locations: walk.locations,
        })
    }

    /// Lädt eine `.osconfig`-Datei; Fehler tragen den Dateipfad.
    pub fn load_file(path: &Path) -> Result<LoadedConfig, ConfigLoadError> {
        let bytes = fs::read(path).map_err(|e| ConfigLoadError {
            file: Some(path.to_path_buf()),
            line: None,
            column: None,
            field: None,
            message: format!("Datei nicht lesbar: {e}"),
        })?;
        let text = String::from_utf8(bytes).map_err(|e| ConfigLoadError {
            file: Some(path.to_path_buf()),
            line: None,
            column: None,
            field: None,
            message: format!("keine gültige UTF-8-Datei: {e}"),
        })?;
        Self::load_str(&text).map_err(|mut e| {
            e.file = Some(path.to_path_buf());
            e
        })
    }

    /// Serialisiert die Konfiguration als `.osconfig`: alle Werte, stabile Reihenfolge, `schema_version`
    /// und `generator` des schreibenden Programms. Dadurch ist Schreiben → Laden → Schreiben byte-identisch.
    pub fn to_osconfig_string(&self) -> Result<String, ModelError> {
        let mut stamped = self.clone();
        stamped.schema_version = CONFIG_SCHEMA_VERSION;
        stamped.generator = CrawlConfig::default().generator;
        stamped.to_toml_string()
    }

    /// Wie [`to_osconfig_string`](Self::to_osconfig_string) im gewünschten Format (OUT-288).
    pub fn to_profile_string(&self, format: ProfileFormat) -> Result<String, ModelError> {
        let text = self.to_osconfig_string()?;
        match format {
            ProfileFormat::Toml => Ok(text),
            ProfileFormat::Json => json::from_toml(&text).map_err(ModelError::Config),
        }
    }

    /// Schreibt die Konfiguration atomar (temporäre Datei, dann Umbenennen); fehlende Ordner werden angelegt. Endet der
    /// Name auf `.json`, entsteht JSON, sonst TOML (OUT-288).
    pub fn save_file(&self, path: &Path) -> Result<(), ModelError> {
        let text = self.to_profile_string(ProfileFormat::for_output(path))?;
        write_atomic(path, text.as_bytes())
    }

    /// Pfad des Standard-Profils im Einstellungsordner.
    pub fn default_profile_path(settings_dir: &Path) -> PathBuf {
        settings_dir.join(DEFAULT_PROFILE_FILE)
    }

    /// Lädt das Standard-Profil; ohne Datei die Werkseinstellungen (OUT-220).
    pub fn load_default(settings_dir: &Path) -> Result<LoadedConfig, ConfigLoadError> {
        let path = Self::default_profile_path(settings_dir);
        if path.exists() {
            Self::load_file(&path)
        } else {
            Ok(LoadedConfig::from_config(CrawlConfig::default()))
        }
    }

    /// „Als Standard speichern“: schreibt `<settings>/default.osconfig`.
    pub fn save_default(&self, settings_dir: &Path) -> Result<(), ModelError> {
        self.save_file(&Self::default_profile_path(settings_dir))
    }

    /// „Standard zurücksetzen“: löscht `<settings>/default.osconfig`. `Ok(true)`, wenn es existierte.
    /// Die Bestätigungsabfrage ist Sache der Oberfläche.
    pub fn reset_default(settings_dir: &Path) -> Result<bool, ModelError> {
        let path = Self::default_profile_path(settings_dir);
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(ModelError::Config(format!(
                "{}: Standard-Profil nicht löschbar: {e}",
                path.display()
            ))),
        }
    }
}

type Document<'a> = toml::Spanned<DeTable<'a>>;

/// Liest den Text (ohne BOM) in Baum und Konfiguration; Schlüssel ohne Entsprechung bleiben hier unbeachtet.
pub(super) fn parse(src: &str) -> Result<(Document<'_>, CrawlConfig), ConfigLoadError> {
    let doc = json::parse_document(src)?;
    match CrawlConfig::deserialize(toml::de::Deserializer::from(doc.clone())) {
        Ok(mut config) => {
            let free = config.ai.questions.iter_mut();
            free.chain(&mut config.ai.prompts).for_each(dates_to_text);
            Ok((doc, config))
        }
        Err(e) => {
            let mut err = type_error(src, &doc, &e);
            if let Some(v) = newer(file_version(&doc)) {
                err.message.push_str(&format!(
                    " (die Datei hat schema_version {v}, unterstützt wird {CONFIG_SCHEMA_VERSION})"
                ));
            }
            Err(err)
        }
    }
}

/// Datumswerte in freien Dokumenten sind Text (OUT-288). `toml` übergibt sie an `serde_json` sonst als Objekt mit einem
/// internen Schlüssel, und der stünde danach in jeder geschriebenen Datei.
fn dates_to_text(value: &mut Value) {
    const DATE: &str = "$__toml_private_datetime";
    match value {
        Value::Array(items) => items.iter_mut().for_each(dates_to_text),
        Value::Object(map) if map.len() == 1 && map.get(DATE).is_some_and(Value::is_string) => {
            *value = map.remove(DATE).unwrap_or_default();
        }
        Value::Object(map) => map.values_mut().for_each(dates_to_text),
        _ => {}
    }
}

fn file_version(doc: &Document<'_>) -> Option<i64> {
    let value = doc.get_ref().get("schema_version")?;
    value.get_ref().as_integer()?.as_str().parse().ok()
}

fn newer(version: Option<i64>) -> Option<i64> {
    version.filter(|v| *v > i64::from(CONFIG_SCHEMA_VERSION))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ModelError> {
    let fail = |what: &str, e: std::io::Error| {
        ModelError::Config(format!("{}: {what}: {e}", path.display()))
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| fail("Ordner nicht anlegbar", e))?;
    }
    let mut tmp_name = path.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(format!(".tmp{}", std::process::id()));
    let tmp = path.with_file_name(tmp_name);
    fs::write(&tmp, bytes).map_err(|e| fail("nicht schreibbar", e))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        fail("nicht ersetzbar", e)
    })
}

/// Zeile und Spalte (1-basiert, Spalte in Zeichen) eines Byte-Offsets.
pub(super) fn line_col(src: &str, offset: usize) -> (u32, u32) {
    let offset = offset.min(src.len());
    let before = src.get(..offset).unwrap_or_default();
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line as u32, col as u32)
}

/// Syntaxfehler; die Texte des TOML-Parsers geben nie Inhalte der Datei wieder.
pub(super) fn syntax_error(src: &str, e: &toml::de::Error) -> ConfigLoadError {
    let at = e.span().map(|span| line_col(src, span.start));
    ConfigLoadError {
        file: None,
        line: at.map(|a| a.0),
        column: at.map(|a| a.1),
        field: None,
        message: e.message().to_string(),
    }
}

/// Typfehler. Die Meldung von `serde` zitiert den Wert, und der kann ein Geheimnis am falschen Ort sein (OUT-225).
/// Deshalb entsteht sie neu aus Dokument und Schema: gefundener und erwarteter Typ; den Wert nennt nur
/// [`Place::may_quote`].
fn type_error(src: &str, doc: &Document<'_>, e: &toml::de::Error) -> ConfigLoadError {
    let place = e
        .span()
        .and_then(|span| locate(doc.get_ref(), &span, Some(json_schema()), ""))
        .map(Place::unknown_entry);
    let message = match &place {
        Some(place) => place.describe(),
        None => "ungültiger Wert".to_string(),
    };
    ConfigLoadError {
        field: place.map(|p| p.path),
        message,
        ..syntax_error(src, e)
    }
}

/// Fundstelle eines Fehlers: Feldpfad, Wert und Schemaknoten (ohne Knoten: unbekanntes Feld).
struct Place<'d, 'i> {
    path: String,
    value: &'d DeValue<'i>,
    schema: Option<&'static Value>,
}

impl Place<'_, '_> {
    /// Bei einem falschen Namen in einer Liste nennt der Parser nur die Liste; gemeint ist ihr erster unbekannter Eintrag.
    fn unknown_entry(self) -> Self {
        let DeValue::Array(entries) = self.value else {
            return self;
        };
        let Some(node) = self
            .schema
            .and_then(|node| array_items(json_schema(), node))
        else {
            return self;
        };
        let unknown = entries.iter().enumerate().find_map(|(i, entry)| {
            let path = format!("{}[{i}]", self.path);
            let value = entry.get_ref();
            let text = match value {
                DeValue::String(s) => Some(s.as_ref()),
                _ => None,
            };
            is_unknown_choice(&path, node, text).then_some((path, value))
        });
        match unknown {
            Some((path, value)) => Place {
                path,
                value,
                schema: Some(node),
            },
            None => self,
        }
    }

    fn describe(&self) -> String {
        let root = json_schema();
        if let (DeValue::Table(table), Some(node)) = (self.value, self.schema) {
            let required = deref(root, node)
                .0
                .get("required")
                .and_then(Value::as_array);
            let missing: Vec<&str> = required
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|key| table.get(*key).is_none())
                .collect();
            if !missing.is_empty() {
                return format!("Pflichtfeld fehlt: {}", missing.join(", "));
            }
        }
        let found = match self.value {
            DeValue::String(s) if self.may_quote(s) => format!("\"{s}\""),
            DeValue::String(_) => "Text".to_string(),
            DeValue::Integer(_) => "Ganzzahl".to_string(),
            DeValue::Float(_) => "Dezimalzahl".to_string(),
            DeValue::Boolean(_) => "Wahrheitswert".to_string(),
            DeValue::Datetime(_) => "Datum".to_string(),
            DeValue::Array(_) => "Liste".to_string(),
            DeValue::Table(_) => "Abschnitt".to_string(),
        };
        match self.schema.and_then(|node| expectation(&self.path, node)) {
            Some(expected) => format!("{found} gefunden, erwartet: {expected}"),
            None => format!("ungültiger Wert ({found})"),
        }
    }

    /// Bei Auswahlfeldern hilft der getippte Name („turbo“). Genannt wird er nur, wenn er wie ein Name aussieht, und nie
    /// dort, wo Zugangsdaten stehen; freie Dokumente haben keinen Schemaknoten.
    fn may_quote(&self, text: &str) -> bool {
        const LONGEST_NAME: usize = 24;
        let private = ["auth", "http.headers"].iter().any(|section| {
            let rest = self.path.strip_prefix(section);
            rest.is_some_and(|r| r.is_empty() || r.starts_with(['.', '[']))
        });
        !private
            && (1..=LONGEST_NAME).contains(&text.len())
            && text.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_')
            && self.schema.is_some_and(|node| is_choice(&self.path, node))
    }
}

fn contains(outer: &Range<usize>, inner: &Range<usize>) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

/// Tiefster Schlüssel oder Wert, dessen Textbereich `span` enthält. Der Bereich einer Tabelle umfasst nur ihre
/// Kopfzeile; deshalb wird immer erst in die Inhalte abgestiegen.
fn locate<'d, 'i>(
    table: &'d DeTable<'i>,
    span: &Range<usize>,
    schema: Option<&'static Value>,
    prefix: &str,
) -> Option<Place<'d, 'i>> {
    let root = json_schema();
    for (k, v) in table.iter() {
        let path = join(prefix, k.get_ref());
        let schema = schema.and_then(|node| child(root, node, k.get_ref()));
        match v.get_ref() {
            DeValue::Table(t) => {
                if let Some(p) = locate(t, span, schema, &path) {
                    return Some(p);
                }
            }
            DeValue::Array(a) => {
                let schema = schema.and_then(|node| array_items(root, node));
                for (i, item) in a.iter().enumerate() {
                    let path = format!("{path}[{i}]");
                    if let DeValue::Table(t) = item.get_ref() {
                        if let Some(p) = locate(t, span, schema, &path) {
                            return Some(p);
                        }
                    }
                    if contains(&item.span(), span) {
                        return Some(Place {
                            path,
                            value: item.get_ref(),
                            schema,
                        });
                    }
                }
            }
            _ => {}
        }
        if contains(&v.span(), span) || contains(&k.span(), span) {
            return Some(Place {
                path,
                value: v.get_ref(),
                schema,
            });
        }
    }
    None
}

/// Schemaknoten des Schlüssels `key`: benanntes Feld oder Eintrag einer Tabelle mit freien Schlüsseln.
fn child(root: &'static Value, node: &'static Value, key: &str) -> Option<&'static Value> {
    match object_properties(root, node) {
        Some(props) => props.get(key),
        None => deref(root, node)
            .0
            .get("additionalProperties")
            .filter(|n| n.is_object()),
    }
}

fn join(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_string()
    } else {
        format!("{prefix}.{key}")
    }
}

/// Läuft parallel durch Dokument und Schema: sammelt unbekannte Schlüssel und alle Schlüsselpositionen.
struct Walk<'a> {
    src: &'a str,
    root: &'a Value,
    unknown: Vec<ConfigIssue>,
    locations: BTreeMap<String, (u32, u32)>,
}

impl<'a> Walk<'a> {
    fn table(&mut self, table: &DeTable<'_>, schema: Option<&'a Value>, prefix: &str) {
        let props = schema.and_then(|s| object_properties(self.root, s));
        for (k, v) in table.iter() {
            let key = k.get_ref();
            let path = join(prefix, key);
            let (line, column) = line_col(self.src, k.span().start);
            self.locations.insert(path.clone(), (line, column));

            let Some(props) = props else { continue };
            let Some(child) = props.get(key.as_ref()) else {
                let mut issue = ConfigIssue::new(
                    ConfigIssueKind::UnknownField,
                    path.clone(),
                    unknown_message(&path, v.get_ref()),
                );
                issue.line = Some(line);
                issue.column = Some(column);
                self.unknown.push(issue);
                continue;
            };
            match v.get_ref() {
                DeValue::Table(t) => self.table(t, Some(child), &path),
                DeValue::Array(a) => {
                    let items = array_items(self.root, child);
                    for (i, item) in a.iter().enumerate() {
                        if let DeValue::Table(t) = item.get_ref() {
                            let item_path = format!("{path}[{i}]");
                            let (l, c) = line_col(self.src, item.span().start);
                            self.locations.insert(item_path.clone(), (l, c));
                            self.table(t, items, &item_path);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn unknown_message(path: &str, value: &DeValue<'_>) -> String {
    const SECRET_WORDS: [&str; 6] = ["password", "passwort", "pass", "secret", "token", "api_key"];
    let last = path.rsplit('.').next().unwrap_or(path).to_lowercase();
    if path.starts_with("auth") && SECRET_WORDS.contains(&last.as_str()) {
        return "Passwörter gehören nicht ins Profil (nur secret_ref, OUT-225); \
                der Wert wird ignoriert und nie gespeichert"
            .to_string();
    }
    let what = if matches!(value, DeValue::Table(_)) {
        "unbekannter Abschnitt"
    } else {
        "unbekannter Schlüssel"
    };
    format!("{what}, wird ignoriert")
}

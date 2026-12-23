//! Schlüsselverwaltung der KI-Anbieter (AI-009, Ablageschema INTEG-002, Entscheidung K4-12).
//!
//! - Ablage nur über [`SecretStoreMut`] (Regel C13): Dienst `OpenSpider` (der Dienstname des
//!   [`os_fetch::secrets::KeyringSecretStore`]), Konto `ai.<anbieter>` (`ai.anthropic`, `ai.openai`, `ai.openrouter`,
//!   `ai.gemini`), Wert = der Schlüssel als Klartext-Zeichenkette (kein JSON). 04 und 08 teilen sich denselben Eintrag.
//! - Umgebungsvariablen `OPENSPIDER_AI_KEY_<ANBIETER>` haben Vorrang, wenn gesetzt, und werden nie in den Schlüsselbund
//!   geschrieben (Headless-Läufe; unter Linux/Docker der einzige Weg, E-7 a).
//! - „Schlüssel merken“ aus bzw. gesperrter Schlüsselbund: Schlüssel nur für die laufende Sitzung im Speicher
//!   (INTEG-002).
//! - Kein Typ dieses Moduls zeigt einen Schlüssel in `Debug`, `Display` oder Fehlertexten; es gibt keine
//!   Längenannahme (Schlüssel über 128 Zeichen sind üblich, Live-Probe Q00).
pub mod custom;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use os_fetch::secrets::{KeyringSecretStore, SecretStoreMut};
use os_model::ai::AiStatus;

/// Dienstname im Schlüsselbund (INTEG-002).
pub const KEYCHAIN_SERVICE: &str = KeyringSecretStore::DEFAULT_SERVICE;

/// KI-Anbieter mit eigenem Schlüssel (AI-009). Ollama braucht keinen Schlüssel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AiKeyProvider {
    Anthropic,
    OpenAi,
    OpenRouter,
    Gemini,
}

impl AiKeyProvider {
    /// Alle Anbieter in Anzeigereihenfolge.
    pub const ALL: [AiKeyProvider; 4] = [
        Self::Anthropic,
        Self::OpenAi,
        Self::OpenRouter,
        Self::Gemini,
    ];

    /// Anbieterkennung wie in `provider::Model::provider` (`anthropic`, `openai`, `openrouter`, `gemini`).
    pub fn id(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::OpenRouter => "openrouter",
            Self::Gemini => "gemini",
        }
    }

    /// Anbieter zur Kennung; `None` für Anbieter ohne Schlüssel (z. B. `ollama`).
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    /// Konto des Schlüsselbund-Eintrags (`ai.<anbieter>`, INTEG-002).
    pub fn account(self) -> &'static str {
        match self {
            Self::Anthropic => "ai.anthropic",
            Self::OpenAi => "ai.openai",
            Self::OpenRouter => "ai.openrouter",
            Self::Gemini => "ai.gemini",
        }
    }

    /// Umgebungsvariable mit Vorrang vor dem Schlüsselbund (AI-009).
    pub fn env_var(self) -> &'static str {
        match self {
            Self::Anthropic => "OPENSPIDER_AI_KEY_ANTHROPIC",
            Self::OpenAi => "OPENSPIDER_AI_KEY_OPENAI",
            Self::OpenRouter => "OPENSPIDER_AI_KEY_OPENROUTER",
            Self::Gemini => "OPENSPIDER_AI_KEY_GEMINI",
        }
    }
}

/// Ein API-Schlüssel. `Debug` zeigt den Wert nie; Zugriff nur über [`ApiKeySecret::expose`].
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKeySecret(String);

impl ApiKeySecret {
    /// Schlüssel ohne führenden und abschließenden Leerraum; leer → `None`. Keine Längenbegrenzung.
    pub fn new(value: &str) -> Option<Self> {
        let value = value.trim();
        (!value.is_empty()).then(|| Self(value.to_string()))
    }

    /// Der Klartext – nur für den Authorization-Header des Adapters.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Maskierte Anzeige nach INTEG-002: acht Punkte und die letzten vier Zeichen (`••••••••abcd`); Schlüssel mit
    /// höchstens vier Zeichen werden vollständig maskiert.
    pub fn masked(&self) -> String {
        let chars: Vec<char> = self.0.chars().collect();
        let mask = "\u{2022}".repeat(8);
        if chars.len() <= 4 {
            return mask;
        }
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{mask}{tail}")
    }
}

/// Mindestlänge eines Teilstücks eines Schlüssels, das [`redact_key`] in Anbietertexten maskiert (länger als die vier
/// sichtbaren Zeichen der Maske nach INTEG-002, kürzer als jede übliche Schlüssellänge; K4-102).
pub const REDACT_MIN_RUN: usize = 8;

/// Entfernt einen Schlüssel aus einem Text des Anbieters (K4-102; AI-009, INTEG-002: der Schlüssel erscheint nie in
/// Crawl-Datei, Protokoll, Logs oder Anzeige). Ersetzt wird jede Stelle, die mit dem Schlüssel oder seiner URL-kodierten
/// Form (RFC 3986, alles außer `A-Z a-z 0-9 - . _ ~` als `%XX`) in mindestens [`REDACT_MIN_RUN`] aufeinanderfolgenden
/// Zeichen übereinstimmt – also der ganze Schlüssel (auch mit Leerraum davor/danach oder nach `Bearer `), seine
/// URL-kodierte Form und jedes Teilstück ab acht Zeichen. Zusammenhängende Treffer werden durch **eine** Maske
/// `••••••••abcd` ([`ApiKeySecret::masked`]) ersetzt. Ein Schlüssel unter acht Zeichen wird nur ganz ersetzt. Ein leerer
/// bzw. nur aus Leerraum bestehender Schlüssel ersetzt nichts. Arbeitet auf Unicode-Zeichen (kein Byte-Index, kein
/// Panik-Pfad an UTF-8-Grenzen).
pub fn redact_key(text: &str, key: &str) -> String {
    let Some(secret) = ApiKeySecret::new(key) else {
        return text.to_string();
    };
    if text.is_empty() {
        return String::new();
    }
    let plain: Vec<char> = secret.expose().chars().collect();
    let encoded: Vec<char> = percent_encode(secret.expose()).chars().collect();
    let t: Vec<char> = text.chars().collect();
    // covered[i]: Zeichen i gehört zu einem Treffer.
    let mut covered = vec![false; t.len()];
    for form in [&plain, &encoded] {
        let min = if form.len() < REDACT_MIN_RUN {
            form.len()
        } else {
            REDACT_MIN_RUN
        };
        // Längste gemeinsame Endung je (Textstelle, Schlüsselstelle), zeilenweise (O(|t|·|k|), ohne Rekursion).
        let mut prev = vec![0usize; form.len() + 1];
        let mut cur = vec![0usize; form.len() + 1];
        for (i, tc) in t.iter().enumerate() {
            let mut best = 0;
            for (j, kc) in form.iter().enumerate() {
                cur[j + 1] = if tc == kc { prev[j] + 1 } else { 0 };
                best = best.max(cur[j + 1]);
            }
            // Ein kurzer Schlüssel zählt nur ganz (Treffer = ganze Form).
            if best >= min && (form.len() >= REDACT_MIN_RUN || best == form.len()) {
                covered[i + 1 - best..=i].iter_mut().for_each(|c| *c = true);
            }
            std::mem::swap(&mut prev, &mut cur);
        }
    }
    let mask = secret.masked();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < t.len() {
        if covered[i] {
            out.push_str(&mask);
            while i < t.len() && covered[i] {
                i += 1;
            }
        } else {
            out.push(t[i]);
            i += 1;
        }
    }
    out
}

/// Entfernt einen Schlüssel aus dem **Inhalt** einer Antwort (INTEG-161 (16)): nur ganze Vorkommen, im Klartext und
/// URL-kodiert. [`redact_key`] maskiert auch Teilstücke und träfe hier gewöhnliche Wörter eines Vorschlags. Ein Schlüssel
/// unter [`REDACT_MIN_RUN`] Zeichen (Platzhalter wie `x`) bleibt im Inhalt stehen; er würde sonst Antwortwerte zerstören.
pub(crate) fn redact_content(text: &str, key: &str) -> String {
    let Some(secret) = ApiKeySecret::new(key) else {
        return text.to_string();
    };
    if secret.expose().chars().count() < REDACT_MIN_RUN {
        return text.to_string();
    }
    let mask = secret.masked();
    text.replace(secret.expose(), &mask)
        .replace(&percent_encode(secret.expose()), &mask)
}

/// [`redact_content`] für alle Zeichenketten und Objektschlüssel eines JSON-Werts.
pub(crate) fn redact_json(value: serde_json::Value, key: &str) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::String(s) => Value::String(redact_content(&s, key)),
        Value::Array(items) => {
            Value::Array(items.into_iter().map(|v| redact_json(v, key)).collect())
        }
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (redact_content(&k, key), redact_json(v, key)))
                .collect(),
        ),
        other => other,
    }
}

/// Prozentkodierung aller Bytes außer `A-Z a-z 0-9 - . _ ~` (RFC 3986, „unreserved“).
pub(crate) fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl std::fmt::Debug for ApiKeySecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKeySecret([REDACTED])")
    }
}

/// Herkunft eines verwendeten Schlüssels (Anzeige „aus Umgebungsvariable“, AI-009).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    /// `OPENSPIDER_AI_KEY_<ANBIETER>`.
    Environment,
    /// Schlüsselbund, Dienst `OpenSpider`, Konto `ai.<anbieter>`.
    Keychain,
    /// Nur im Speicher der laufenden Sitzung („merken“ aus oder Schlüsselbund nicht verfügbar).
    Session,
}

/// Ein aufgelöster Schlüssel mit Herkunft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedKey {
    pub source: KeySource,
    pub secret: ApiKeySecret,
}

/// Fehler der Schlüsselverwaltung. Meldungen nennen nie den Schlüssel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// Leerer Schlüssel beim Speichern.
    Empty,
    /// Schlüsselbund gesperrt oder nicht verfügbar (Meldung der Ablage, ohne Wert).
    KeychainUnavailable(String),
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("Kein API-Schlüssel eingegeben"),
            Self::KeychainUnavailable(m) => write!(f, "Schlüsselbund nicht verfügbar: {m}"),
        }
    }
}

impl std::error::Error for KeyError {}

/// Ergebnis von [`AiKeyStore::save`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    /// Im Schlüsselbund abgelegt.
    Keychain,
    /// Nur für die Sitzung gemerkt („merken“ aus).
    SessionOnly,
    /// Schlüsselbund nicht beschreibbar: für die Sitzung im Speicher, mit verständlicher Meldung (INTEG-002).
    SessionFallback { message: String },
}

/// Zustand eines Anbieters ohne Schlüsselwert (für Statusanzeige und Modellwahl).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyStatus {
    Present {
        source: KeySource,
        masked: String,
    },
    Missing,
    /// Schlüsselbund nicht lesbar und kein Sitzungsschlüssel.
    KeychainUnavailable {
        message: String,
    },
}

impl KeyStatus {
    /// Ob ein Schlüssel nutzbar ist.
    pub fn is_present(&self) -> bool {
        matches!(self, Self::Present { .. })
    }

    /// Statuswert für Einträge einer Aufgabe ohne nutzbaren Schlüssel (AI-009, AI-020).
    pub fn missing_status(&self) -> Option<AiStatus> {
        (!self.is_present()).then_some(AiStatus::MissingApiKey)
    }
}

/// Quelle der Umgebungsvariablen (injizierbar, damit Tests die Prozessumgebung nicht verändern).
pub type EnvLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Zugriff auf die Schlüssel der KI-Anbieter.
pub struct AiKeyStore {
    store: Arc<dyn SecretStoreMut>,
    env: EnvLookup,
    session: Mutex<BTreeMap<AiKeyProvider, ApiKeySecret>>,
    /// Sitzungsschlüssel eigener Endpunkte (Kennung → Eintrag).
    custom_session: Mutex<BTreeMap<String, custom::StoredCustomKey>>,
}

impl std::fmt::Debug for AiKeyStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        f.debug_struct("AiKeyStore")
            .field("backend", &self.store.backend())
            .field("session_keys", &session.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl AiKeyStore {
    /// Store mit der Prozessumgebung als Quelle der Umgebungsvariablen.
    pub fn new(store: Arc<dyn SecretStoreMut>) -> Self {
        Self::with_env(store, Arc::new(|name: &str| std::env::var(name).ok()))
    }

    /// Store mit eigener Quelle der Umgebungsvariablen (Tests, CLI-Läufe).
    pub fn with_env(store: Arc<dyn SecretStoreMut>, env: EnvLookup) -> Self {
        Self {
            store,
            env,
            session: Mutex::new(BTreeMap::new()),
            custom_session: Mutex::new(BTreeMap::new()),
        }
    }

    fn session(&self) -> std::sync::MutexGuard<'_, BTreeMap<AiKeyProvider, ApiKeySecret>> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn env_key(&self, provider: AiKeyProvider) -> Option<ApiKeySecret> {
        (self.env)(provider.env_var()).and_then(|v| ApiKeySecret::new(&v))
    }

    /// Verwendeter Schlüssel: Umgebungsvariable vor Sitzung vor Schlüsselbund. Liest nur, schreibt nie.
    /// `Err` nur, wenn der Schlüsselbund nicht lesbar ist und weder Umgebung noch Sitzung einen Schlüssel liefern.
    pub fn resolve(&self, provider: AiKeyProvider) -> Result<Option<ResolvedKey>, KeyError> {
        if let Some(secret) = self.env_key(provider) {
            return Ok(Some(ResolvedKey {
                source: KeySource::Environment,
                secret,
            }));
        }
        if let Some(secret) = self.session().get(&provider).cloned() {
            return Ok(Some(ResolvedKey {
                source: KeySource::Session,
                secret,
            }));
        }
        match self.store.try_get(provider.account()) {
            Ok(value) => {
                Ok(value
                    .as_deref()
                    .and_then(ApiKeySecret::new)
                    .map(|secret| ResolvedKey {
                        source: KeySource::Keychain,
                        secret,
                    }))
            }
            Err(e) => Err(KeyError::KeychainUnavailable(e.message().to_string())),
        }
    }

    /// Zustand ohne Schlüsselwert.
    pub fn status(&self, provider: AiKeyProvider) -> KeyStatus {
        match self.resolve(provider) {
            Ok(Some(key)) => KeyStatus::Present {
                source: key.source,
                masked: key.secret.masked(),
            },
            Ok(None) => KeyStatus::Missing,
            Err(KeyError::KeychainUnavailable(message)) => {
                KeyStatus::KeychainUnavailable { message }
            }
            Err(KeyError::Empty) => KeyStatus::Missing,
        }
    }

    /// Ob für den Anbieter ein Schlüssel nutzbar ist (Eingang der Modellwahl, AI-011).
    pub fn has_key(&self, provider: AiKeyProvider) -> bool {
        self.status(provider).is_present()
    }

    /// Hinterlegt einen eingegebenen Schlüssel. `remember` = „Schlüssel merken“ (Standard an, INTEG-002): an → Eintrag
    /// `ai.<anbieter>` im Schlüsselbund (ersetzt einen bestehenden); aus → nur Sitzung, ein gespeicherter Eintrag wird
    /// entfernt, damit nach dem Neustart kein Schlüssel mehr vorhanden ist. Ist der Schlüsselbund nicht beschreibbar,
    /// gilt der Schlüssel für die Sitzung ([`SaveOutcome::SessionFallback`]).
    pub fn save(
        &self,
        provider: AiKeyProvider,
        key: &str,
        remember: bool,
    ) -> Result<SaveOutcome, KeyError> {
        let secret = ApiKeySecret::new(key).ok_or(KeyError::Empty)?;
        if !remember {
            self.session().insert(provider, secret);
            return match self.store.delete(provider.account()) {
                Ok(()) => Ok(SaveOutcome::SessionOnly),
                Err(e) => Ok(SaveOutcome::SessionFallback {
                    message: e.message().to_string(),
                }),
            };
        }
        match self.store.set(provider.account(), secret.expose()) {
            Ok(()) => {
                self.session().remove(&provider);
                Ok(SaveOutcome::Keychain)
            }
            Err(e) => {
                self.session().insert(provider, secret);
                Ok(SaveOutcome::SessionFallback {
                    message: e.message().to_string(),
                })
            }
        }
    }

    /// Entfernt den Schlüssel aus Sitzung und Schlüsselbund (eine Umgebungsvariable bleibt unberührt).
    pub fn remove(&self, provider: AiKeyProvider) -> Result<(), KeyError> {
        self.session().remove(&provider);
        self.store
            .delete(provider.account())
            .map_err(|e| KeyError::KeychainUnavailable(e.message().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: INTEG-002
    #[test]
    fn mask_shows_last_four_characters_only() {
        let key = ApiKeySecret::new("sk-TEST-INTEG-002-abcd").unwrap();
        assert_eq!(
            key.masked(),
            "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}abcd"
        );
        assert_eq!(
            ApiKeySecret::new("abc").unwrap().masked().chars().count(),
            8
        );
        assert!(ApiKeySecret::new("   ").is_none());
    }

    const KEY: &str = "sk-TEST-K4102-abcdefghijklmnop";

    fn mask(key: &str) -> String {
        ApiKeySecret::new(key).unwrap().masked()
    }

    fn assert_no_run(out: &str, key: &str) {
        let k: Vec<char> = key.chars().collect();
        for w in k.windows(REDACT_MIN_RUN) {
            let piece: String = w.iter().collect();
            assert!(!out.contains(&piece), "{piece:?} in {out:?}");
        }
    }

    // spec: AI-009 [M4]
    // K4-102: ganze Form, mit Leerraum, nach `Bearer `, URL-kodiert und als Teilstück → je eine Maske nach INTEG-002.
    #[test]
    fn redact_key_masks_every_form() {
        let m = mask(KEY);
        assert_eq!(redact_key(KEY, KEY), m);
        assert_eq!(redact_key(&format!("  {KEY}\t"), KEY), format!("  {m}\t"));
        assert_eq!(
            redact_key(&format!("Authorization: Bearer {KEY}"), KEY),
            format!("Authorization: Bearer {m}")
        );
        let tail12: String = KEY.chars().skip(KEY.chars().count() - 12).collect();
        assert_eq!(
            redact_key(&format!("key …{tail12} invalid"), KEY),
            format!("key …{m} invalid")
        );
        let head9: String = KEY.chars().take(9).collect();
        assert_eq!(redact_key(&format!("{head9}***"), KEY), format!("{m}***"));
        for out in [
            redact_key(&format!("x {KEY} y"), KEY),
            redact_key(&format!("x={tail12}"), KEY),
        ] {
            assert_no_run(&out, KEY);
        }
    }

    // spec: AI-009 [M4]
    // K4-102: Teilstücke an der 8-Zeichen-Grenze: 7 Zeichen bleiben, 8 Zeichen werden maskiert.
    #[test]
    fn redact_key_boundary_is_eight_characters() {
        let c: Vec<char> = KEY.chars().collect();
        let seven: String = c[10..17].iter().collect();
        let eight: String = c[10..18].iter().collect();
        assert_eq!(redact_key(&format!("<{seven}>"), KEY), format!("<{seven}>"));
        assert_eq!(
            redact_key(&format!("<{eight}>"), KEY),
            format!("<{}>", mask(KEY))
        );
    }

    // spec: AI-009 [M4]
    // K4-102: mehrere Vorkommen, jedes einzeln maskiert; der übrige Text bleibt unverändert.
    #[test]
    fn redact_key_masks_all_occurrences() {
        let m = mask(KEY);
        let text = format!("a {KEY} b {KEY} c {KEY}");
        assert_eq!(redact_key(&text, KEY), format!("a {m} b {m} c {m}"));
        assert_eq!(redact_key("nichts zu tun", KEY), "nichts zu tun");
        // Idempotent: Die Maske enthält kein Teilstück ab acht Zeichen.
        let once = redact_key(&text, KEY);
        assert_eq!(redact_key(&once, KEY), once);
    }

    // spec: AI-009 [M4]
    // K4-102: Schlüssel mit Sonderzeichen – Klartext und URL-kodierte Form (`%2B`, `%2F`, `%3D`) werden maskiert.
    #[test]
    fn redact_key_handles_special_characters_and_url_encoding() {
        let key = "sk-TEST-K4102+/=abcDEF123456789xyz";
        let encoded = "sk-TEST-K4102%2B%2F%3DabcDEF123456789xyz";
        let m = mask(key);
        assert_eq!(redact_key(&format!("[{key}]"), key), format!("[{m}]"));
        assert_eq!(redact_key(&format!("[{encoded}]"), key), format!("[{m}]"));
        assert_eq!(
            redact_key("q=%2B%2F%3Dab", key),
            format!("q={m}"),
            "Teilstück der URL-kodierten Form"
        );
        let out = redact_key(&format!("{key} {encoded}"), key);
        assert_no_run(&out, key);
        assert_no_run(&out, encoded);
    }

    // spec: AI-009 [M4]
    // K4-102: leerer bzw. nur aus Leerraum bestehender Schlüssel ersetzt nichts; ein kurzer Schlüssel nur ganz.
    #[test]
    fn redact_key_empty_and_short_keys() {
        assert_eq!(redact_key("abc sk-TEST", ""), "abc sk-TEST");
        assert_eq!(redact_key("abc sk-TEST", "   "), "abc sk-TEST");
        assert_eq!(redact_key("", KEY), "");
        let short = "sk-T1";
        assert_eq!(
            redact_key("x sk-T1 sk-T y", short),
            format!("x {} sk-T y", mask(short))
        );
        // Leerraum am Rand des Schlüssels gilt nicht als Teil des Schlüssels (AI-009, Nachtrag 25.11.2026).
        assert_eq!(redact_key(KEY, &format!(" {KEY} ")), mask(KEY));
    }

    // spec: AI-009 [M4]
    // K4-102: Mehrbyte-Zeichen in Text und Schlüssel – kein Panik-Pfad an UTF-8-Grenzen, Teilstücke nach Zeichen.
    #[test]
    fn redact_key_is_safe_at_utf8_boundaries() {
        let key = "sk-TEST-ä€😀-K4102-ßßßß";
        let m = mask(key);
        let text = format!(
            "é{key}€ 😀{}…",
            &key[..key.char_indices().nth(12).unwrap().0]
        );
        let out = redact_key(&text, key);
        assert_eq!(out, format!("é{m}€ 😀{m}…"));
        // Text nur aus Mehrbyte-Zeichen, Teiltreffer kürzer als acht Zeichen.
        assert_eq!(redact_key("€€€😀😀ßß", key), "€€€😀😀ßß");
        let lossy = String::from_utf8_lossy(&[0xF0, 0x9F, b's', b'k', 0xFF]).to_string();
        assert_eq!(redact_key(&lossy, key), lossy);
    }
}

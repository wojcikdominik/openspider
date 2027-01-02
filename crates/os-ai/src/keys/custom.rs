//! Schlüssel und geheime Header eigener Endpunkte (04 INTEG-161 (6)–(8)).
//!
//! Ein Eintrag je Endpunkt im Schlüsselbund, Konto `ai.custom.<kennung>`, als JSON `{"origin", "key", "headers"}`. Der
//! Ursprung ist der bei der Eingabe eingestellte; weicht er von der aktuellen Basis-URL ab, wird nichts gesendet
//! ([`CustomSecrets::OriginChanged`]). Ohne Oberfläche: `OPENSPIDER_AI_KEY_CUSTOM_<KENNUNG>` nur zusammen mit
//! `OPENSPIDER_AI_ORIGIN_CUSTOM_<KENNUNG>`.
use std::collections::BTreeMap;

use os_model::config::CustomEndpoint;
use serde::{Deserialize, Serialize};

use super::{AiKeyStore, ApiKeySecret, KeyError, KeySource, SaveOutcome};
use crate::custom::{origin_of, EndpointExt};

/// Inhalt des Schlüsselbund-Eintrags. `Debug` zeigt keine Werte.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCustomKey {
    pub origin: String,
    #[serde(default)]
    pub key: Option<String>,
    /// Name in Kleinschreibung → Wert.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

impl std::fmt::Debug for StoredCustomKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredCustomKey")
            .field("origin", &self.origin)
            .field("key", &self.key.as_ref().map(|_| "[REDACTED]"))
            .field("headers", &self.headers.keys().collect::<Vec<_>>())
            .finish()
    }
}

/// Aufgelöste Geheimnisse eines Endpunkts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomSecrets {
    Ready {
        /// `None` = Anfragen ohne Schlüssel.
        key: Option<ApiKeySecret>,
        /// Name in Kleinschreibung → Wert.
        headers: BTreeMap<String, ApiKeySecret>,
        source: Option<KeySource>,
    },
    /// Schlüssel bzw. Wert eines geheimen Headers fehlt.
    Missing,
    /// Adresse geändert: Der Schlüssel gehört zu einem anderen Ursprung.
    OriginChanged,
    KeychainUnavailable(String),
}

impl CustomSecrets {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    /// Alle geheimen Werte (für die Bereinigung von Anbietertexten, K4-102).
    pub fn values(&self) -> Vec<String> {
        match self {
            Self::Ready { key, headers, .. } => key
                .iter()
                .chain(headers.values())
                .map(|s| s.expose().to_string())
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// Konto im Schlüsselbund.
pub fn account(id: &str) -> String {
    format!("ai.custom.{id}")
}

fn env_suffix(id: &str) -> String {
    id.to_ascii_uppercase().replace('-', "_")
}

/// Umgebungsvariable des Schlüssels.
pub fn env_key_var(id: &str) -> String {
    format!("OPENSPIDER_AI_KEY_CUSTOM_{}", env_suffix(id))
}

/// Umgebungsvariable des Ursprungs, für den der Schlüssel gilt.
pub fn env_origin_var(id: &str) -> String {
    format!("OPENSPIDER_AI_ORIGIN_CUSTOM_{}", env_suffix(id))
}

impl AiKeyStore {
    fn custom_env(&self, e: &CustomEndpoint) -> Option<ApiKeySecret> {
        let key = (self.env)(&env_key_var(&e.id)).and_then(|v| ApiKeySecret::new(&v))?;
        let origin = (self.env)(&env_origin_var(&e.id))?;
        let expected = e.origin();
        (!expected.is_empty() && origin_of(&origin) == expected).then_some(key)
    }

    fn custom_stored(&self, id: &str) -> Result<Option<(StoredCustomKey, KeySource)>, KeyError> {
        let session = self
            .custom_session
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .cloned();
        if let Some(entry) = session {
            return Ok(Some((entry, KeySource::Session)));
        }
        let text = self
            .store
            .try_get(&account(id))
            .map_err(|e| KeyError::KeychainUnavailable(e.message().to_string()))?;
        Ok(text
            .and_then(|t| serde_json::from_str(&t).ok())
            .map(|entry| (entry, KeySource::Keychain)))
    }

    /// Schlüssel und geheime Header für die **aktuelle** Adresse des Endpunkts. Liest nur. Ohne Schlüssel und ohne
    /// geheime Header wird der Schlüsselbund nicht gefragt.
    pub fn resolve_custom(&self, e: &CustomEndpoint) -> CustomSecrets {
        let env = self.custom_env(e);
        let secret_headers: Vec<String> = e
            .headers
            .iter()
            .filter(|h| h.secret)
            .map(|h| h.name.trim().to_ascii_lowercase())
            .collect();
        let wants_key = e.uses_key && env.is_none();
        let stored = if wants_key || !secret_headers.is_empty() {
            match self.custom_stored(&e.id) {
                Ok(Some(entry)) => Some(entry),
                Ok(None) => return CustomSecrets::Missing,
                Err(KeyError::KeychainUnavailable(m)) => {
                    return CustomSecrets::KeychainUnavailable(m)
                }
                Err(KeyError::Empty) => return CustomSecrets::Missing,
            }
        } else {
            None
        };
        if let Some((entry, _)) = &stored {
            if entry.origin.is_empty() || entry.origin != e.origin() {
                return CustomSecrets::OriginChanged;
            }
        }
        let mut source = env.is_some().then_some(KeySource::Environment);
        let mut key = env;
        let mut headers = BTreeMap::new();
        if let Some((entry, from)) = stored {
            if wants_key {
                key = entry.key.as_deref().and_then(ApiKeySecret::new);
                if key.is_none() {
                    return CustomSecrets::Missing;
                }
            }
            for name in secret_headers {
                match entry.headers.get(&name).and_then(|v| ApiKeySecret::new(v)) {
                    Some(value) => {
                        headers.insert(name, value);
                    }
                    None => return CustomSecrets::Missing,
                }
            }
            source = source.or(Some(from));
        }
        CustomSecrets::Ready {
            key,
            headers,
            source,
        }
    }

    /// Hinterlegt eingegebene Werte für die aktuelle Adresse. Nicht eingegebene Werte (`None`, fehlender Header) bleiben
    /// nur erhalten, wenn der gespeicherte Eintrag denselben Ursprung hat; sonst verfallen sie. `remember` wie bei
    /// [`AiKeyStore::save`].
    pub fn save_custom(
        &self,
        e: &CustomEndpoint,
        key: Option<&str>,
        headers: &BTreeMap<String, String>,
        remember: bool,
    ) -> Result<SaveOutcome, KeyError> {
        let origin = e.origin();
        let previous = match self.custom_stored(&e.id) {
            Ok(entry) => entry.map(|(s, _)| s),
            Err(error) if remember => return Err(error),
            Err(_) => None,
        }
        .filter(|s| s.origin == origin)
        .unwrap_or_default();
        let mut entry = StoredCustomKey {
            origin,
            ..StoredCustomKey::default()
        };
        if e.uses_key {
            entry.key = key
                .and_then(ApiKeySecret::new)
                .map(|k| k.expose().to_string())
                .or(previous.key);
        }
        for h in e.headers.iter().filter(|h| h.secret) {
            let name = h.name.trim().to_ascii_lowercase();
            let entered = headers
                .iter()
                .find(|(n, _)| n.trim().eq_ignore_ascii_case(&name))
                .and_then(|(_, v)| ApiKeySecret::new(v))
                .map(|v| v.expose().to_string());
            if let Some(value) = entered.or_else(|| previous.headers.get(&name).cloned()) {
                entry.headers.insert(name, value);
            }
        }
        if entry.key.is_none() && entry.headers.is_empty() {
            self.remove_custom(&e.id)?;
            return Ok(SaveOutcome::Keychain);
        }
        let mut session = self
            .custom_session
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if !remember {
            session.insert(e.id.clone(), entry);
            return Ok(match self.store.delete(&account(&e.id)) {
                Ok(()) => SaveOutcome::SessionOnly,
                Err(error) => SaveOutcome::SessionFallback {
                    message: error.message().to_string(),
                },
            });
        }
        let text = serde_json::to_string(&entry).expect("Eintrag ist serialisierbar");
        match self.store.set(&account(&e.id), &text) {
            Ok(()) => {
                session.remove(&e.id);
                Ok(SaveOutcome::Keychain)
            }
            Err(error) => {
                session.insert(e.id.clone(), entry);
                Ok(SaveOutcome::SessionFallback {
                    message: error.message().to_string(),
                })
            }
        }
    }

    /// Entfernt den Eintrag aus Sitzung und Schlüsselbund.
    pub fn remove_custom(&self, id: &str) -> Result<(), KeyError> {
        self.custom_session
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(id);
        self.store
            .delete(&account(id))
            .map_err(|e| KeyError::KeychainUnavailable(e.message().to_string()))
    }
}

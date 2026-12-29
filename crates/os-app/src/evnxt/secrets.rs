//! Bekannte Geheimnisse, nach denen die Kopie durchsucht wird (CLOUD-011). Der Schlüsselbund ist nicht aufzählbar; deshalb trägt
//! die App hier alle eingerichteten Integrationen zusammen. Ist ein Eintrag nicht lesbar, wird nicht gesendet, und der Fehler
//! nennt die Integration.
use std::path::Path;
use std::sync::Arc;

use os_ai::keys::{AiKeyProvider, AiKeyStore};
use os_fetch::SecretStore;
use os_integrations::credentials::Credentials;
use os_integrations::evnxt::SendError;
use os_model::settings::NetworkSettings;
use os_model::{ApiKind, CrawlConfig};
use os_render::login::CapturedSession;
use os_sched::mail::AccountStore;
use os_store::auth_profiles;
use os_store::share::KnownSecret;

/// Woher die Geheimnisse kommen.
pub(super) struct Sources {
    pub store: Arc<dyn SecretStore>,
    pub api: Arc<Credentials>,
    pub ai: Arc<AiKeyStore>,
    pub network: NetworkSettings,
    pub settings_dir: std::path::PathBuf,
}

fn api_name(kind: ApiKind) -> &'static str {
    match kind {
        ApiKind::Ga4 => "Google Analytics 4",
        ApiKind::Gsc => "Search Console",
        ApiKind::Psi => "PageSpeed Insights",
        ApiKind::Majestic => "Majestic",
        ApiKind::Ahrefs => "Ahrefs",
        ApiKind::Moz => "Moz",
        ApiKind::Drive => "Google Drive",
    }
}

fn ai_name(provider: AiKeyProvider) -> &'static str {
    match provider {
        AiKeyProvider::Anthropic => "Anthropic",
        AiKeyProvider::OpenAi => "OpenAI",
        AiKeyProvider::OpenRouter => "OpenRouter",
        AiKeyProvider::Gemini => "Gemini",
    }
}

impl Sources {
    /// Blockiert (Schlüsselbund, Dateien). `config` ist die eingebettete Konfiguration des Crawls.
    pub fn collect(&self, config: &CrawlConfig) -> Result<Vec<KnownSecret>, SendError> {
        let mut found = Vec::new();
        self.integrations(&mut found)?;
        self.crawl(config, &mut found)?;
        Ok(found)
    }

    fn integrations(&self, found: &mut Vec<KnownSecret>) -> Result<(), SendError> {
        for kind in ApiKind::ALL {
            let label = api_name(*kind);
            let accounts = self
                .api
                .list(*kind)
                .map_err(|_| SendError::SecretUnreadable(label.into()))?;
            for account in accounts {
                let values = [
                    account.api_key,
                    account.access_token,
                    account.refresh_token,
                    account.client_secret,
                ];
                found.extend(
                    values
                        .into_iter()
                        .flatten()
                        .map(|v| KnownSecret::new(label, v)),
                );
            }
        }
        for provider in AiKeyProvider::ALL {
            let label = ai_name(provider);
            // Umgebung und Sitzung verdecken einen gemerkten Schlüssel; gesucht wird nach beiden.
            if let Some(key) = self
                .ai
                .resolve(provider)
                .map_err(|_| SendError::SecretUnreadable(label.into()))?
            {
                found.push(KnownSecret::new(label, key.secret.expose()));
            }
            found.extend(self.read(label, provider.account())?);
        }
        let mail = AccountStore::new(&self.settings_dir)
            .list()
            .map_err(|_| SendError::SecretUnreadable("SMTP".into()))?;
        for account in mail {
            let label = format!("SMTP {}", account.label);
            if let Some(password) = self.value(&label, &format!("mail/{}", account.id))? {
                found.push(KnownSecret::basic(label, account.username, password));
            }
        }
        if let Some(password) = self.value("Proxy", os_fetch::net::PROXY_PASSWORD)? {
            found.push(match &self.network.proxy.username {
                Some(user) => KnownSecret::basic("Proxy", user, password),
                None => KnownSecret::new("Proxy", password),
            });
        }
        Ok(())
    }

    /// Basic-Kennwörter und Auth-Profile dieses Crawls; seine eigenen Request-Header liest `os_store::share` selbst.
    fn crawl(&self, config: &CrawlConfig, found: &mut Vec<KnownSecret>) -> Result<(), SendError> {
        for basic in &config.auth.basic {
            if let Some(password) = self.value(&basic.secret_ref, &basic.secret_ref)? {
                found.push(KnownSecret::basic(
                    &basic.secret_ref,
                    &basic.username,
                    password,
                ));
            }
        }
        let mut profiles: Vec<&str> = config
            .auth
            .basic
            .iter()
            .map(|b| b.secret_ref.as_str())
            .chain(config.auth.form.iter().filter_map(|f| f.profile.as_deref()))
            .chain(config.auth.profile_refs.iter().map(String::as_str))
            .collect();
        profiles.sort_unstable();
        profiles.dedup();
        for name in profiles {
            self.profile(name, found)?;
        }
        Ok(())
    }

    fn profile(&self, name: &str, found: &mut Vec<KnownSecret>) -> Result<(), SendError> {
        let unreadable = || SendError::SecretUnreadable(name.into());
        let encoded: String = name.bytes().map(|b| format!("{b:02x}")).collect();
        let path = self
            .settings_dir
            .join("auth")
            .join(format!("{encoded}.osauth"));
        let path = if path.is_file() {
            path
        } else if Path::new(name).is_absolute() {
            name.into()
        } else {
            path
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            // Gelöschtes Profil: Es gibt nichts mehr, wonach sich suchen ließe.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(unreadable()),
        };
        let value = auth_profiles::open(&bytes, None, |id| self.store.try_get(id).ok().flatten())
            .map_err(|_| unreadable())?;
        let profile = &value["profile"];
        let Some(secret) = profile["secret"].as_str() else {
            return Ok(());
        };
        if let Ok(session) = serde_json::from_str::<CapturedSession>(secret) {
            let cookies = session.cookies.into_iter().map(|c| c.value);
            let storage = session.storage.into_iter().flat_map(|s| {
                s.local_storage
                    .into_values()
                    .chain(s.session_storage.into_values())
            });
            found.extend(cookies.chain(storage).map(|v| KnownSecret::new(name, v)));
        } else {
            found.push(match profile["username"].as_str() {
                Some(user) => KnownSecret::basic(name, user, secret),
                None => KnownSecret::new(name, secret),
            });
        }
        Ok(())
    }

    fn value(&self, label: &str, id: &str) -> Result<Option<String>, SendError> {
        self.store
            .try_get(id)
            .map_err(|_| SendError::SecretUnreadable(label.into()))
    }

    fn read(&self, label: &str, id: &str) -> Result<Option<KnownSecret>, SendError> {
        Ok(self.value(label, id)?.map(|v| KnownSecret::new(label, v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_fetch::{MemorySecretStore, SecretError, SecretStoreMut};
    use os_integrations::credentials::Credential;
    use os_model::settings::ProxySettings;

    fn sources(store: Arc<dyn SecretStoreMut>, dir: &Path) -> Sources {
        Sources {
            api: Arc::new(Credentials::new(store.clone())),
            ai: Arc::new(AiKeyStore::with_env(store.clone(), Arc::new(|_| None))),
            store,
            network: NetworkSettings {
                proxy: ProxySettings {
                    username: Some("nutzer".into()),
                    ..ProxySettings::default()
                },
                ..NetworkSettings::default()
            },
            settings_dir: dir.into(),
        }
    }

    fn labels(found: &[KnownSecret]) -> Vec<&str> {
        found.iter().map(KnownSecret::label).collect()
    }

    // spec: CLOUD-011
    #[test]
    fn every_configured_integration_contributes_its_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemorySecretStore::new());
        store.set("ai.openai", "ki-schluessel-123");
        store.set(os_fetch::net::PROXY_PASSWORD, "proxy-kennwort");
        store.set("mail/konto-1", "mail-kennwort");
        store.set("basic-1", "basic-kennwort");
        std::fs::create_dir_all(dir.path().join("mail")).unwrap();
        std::fs::write(
            dir.path().join("mail").join("konto-1.json"),
            r#"{"id":"konto-1","label":"Berichte","host":"smtp.example.org","port":587,"tls":"starttls",
                "username":"a","from":"a@example.org"}"#,
        )
        .unwrap();
        let sources = sources(store, dir.path());
        let credential = Credential {
            account_id: "default".into(),
            label: "Moz".into(),
            api_key: Some("moz-schluessel".into()),
            access_token: None,
            refresh_token: Some("moz-refresh-1".into()),
            expires_at: None,
            client_secret: None,
            scopes: vec![],
        };
        // Nur für die Sitzung gemerkt: steht nicht im Schlüsselbund, wird aber gesucht.
        sources.api.put(ApiKind::Moz, credential, false).unwrap();
        let mut config = CrawlConfig::default();
        config.auth.basic.push(os_model::BasicAuth {
            prefix: "https://example.org/".into(),
            username: "u".into(),
            secret_ref: "basic-1".into(),
        });
        let found = sources.collect(&config).unwrap();
        let mut labels = labels(&found);
        labels.dedup();
        assert_eq!(
            labels,
            ["Moz", "OpenAI", "SMTP Berichte", "Proxy", "basic-1"]
        );
        assert!(!format!("{found:?}").contains("kennwort"));
    }

    // spec: CLOUD-011
    #[test]
    fn an_auth_profile_of_the_crawl_is_searched_and_must_be_readable() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(MemorySecretStore::new());
        let key = auth_profiles::new_key();
        let session = serde_json::json!({
            "finalUrl": "https://example.org/",
            "cookies": [{"name": "sid", "value": "cookie-wert-123", "domain": "example.org", "path": "/",
                         "secure": true, "httpOnly": true, "expires": null}],
            "storage": [{"origin": "https://example.org", "localStorage": {"t": "speicher-wert-1"}, "sessionStorage": {}}]
        });
        let bytes = auth_profiles::seal(
            &serde_json::json!({"profile": {"name": "login", "kind": "form", "host": "example.org",
                                            "username": null, "secret": session.to_string()}}),
            auth_profiles::Protection::Machine {
                key_ref: "auth/login",
                key: &key,
            },
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("auth")).unwrap();
        std::fs::write(dir.path().join("auth").join("6c6f67696e.osauth"), bytes).unwrap();
        let sources = sources(store.clone(), dir.path());
        let mut config = CrawlConfig::default();
        assert!(sources.collect(&config).unwrap().is_empty());
        config.auth.profile_refs = vec!["login".into(), "geloescht".into()];
        let error = sources.collect(&config).unwrap_err();
        assert!(matches!(error, SendError::SecretUnreadable(name) if name == "login"));
        store.set("auth/login", &key);
        assert_eq!(
            labels(&sources.collect(&config).unwrap()),
            ["login", "login"]
        );
    }

    // spec: CLOUD-011
    #[test]
    fn a_locked_keychain_names_the_integration() {
        struct Locked(MemorySecretStore);
        impl SecretStore for Locked {
            fn get(&self, id: &str) -> Option<String> {
                self.try_get(id).ok().flatten()
            }
            fn try_get(&self, id: &str) -> Result<Option<String>, SecretError> {
                match id {
                    "ai.gemini" => Err(SecretError::new("gesperrt")),
                    _ => self.0.try_get(id),
                }
            }
        }
        impl SecretStoreMut for Locked {
            fn set(&self, _: &str, _: &str) -> Result<(), SecretError> {
                Err(SecretError::new("gesperrt"))
            }
            fn delete(&self, _: &str) -> Result<(), SecretError> {
                Err(SecretError::new("gesperrt"))
            }
            fn backend(&self) -> os_fetch::SecretBackend {
                os_fetch::SecretBackend::Memory
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let sources = sources(Arc::new(Locked(MemorySecretStore::new())), dir.path());
        let error = sources.collect(&CrawlConfig::default()).unwrap_err();
        assert!(matches!(error, SendError::SecretUnreadable(name) if name == "Gemini"));
    }
}

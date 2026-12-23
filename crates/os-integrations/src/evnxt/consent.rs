//! Einwilligung in den Datenfluss (CLOUD-017): je Installation, Konto und Version der Inhaltsliste. CLI und Aufgaben lesen
//! dieselbe Ablage.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use os_model::Timestamp;
use os_store::share::RULES_VERSION;
use serde::{Deserialize, Serialize};

/// Version der Inhaltsliste. Sie folgt den Bereinigungsregeln: Jede Änderung der Positivliste fragt erneut.
pub const CONTENT_VERSION: u32 = RULES_VERSION;

/// Datenart, die gesendet wird; die Übersicht nennt jede.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DataKind {
    /// Seitendaten (Adressen, Status, Titel, Beschreibungen, Überschriften, Kennzahlen).
    Pages,
    /// Links samt Ankertexten.
    Links,
    /// Canonicals.
    Canonicals,
    /// Sitemap-Dateien und ihre Einträge.
    Sitemaps,
    /// robots.txt der Website.
    RobotsFiles,
    /// Quelltext der Seiten.
    PageSource,
    /// Ausgewählte Antwort-Header.
    ResponseHeaders,
    /// Teile der Konfiguration.
    Configuration,
    /// Angaben zum Crawl (Start-URL, Zeiten, Umfang, Zustand).
    CrawlFacts,
}

/// Datenart je Tabelle der Positivliste (CLOUD-011).
pub const SHARED_DATA: &[(DataKind, &[&str])] = &[
    (
        DataKind::Pages,
        // Die Belege des Fallenwächters sind Muster und Kennzahlen von Adressen.
        &["urls", "url_counters", "trap_evidence", "url_flags"],
    ),
    (DataKind::Links, &["links"]),
    (DataKind::Canonicals, &["canonicals"]),
    (DataKind::Sitemaps, &["sitemaps", "sitemap_entries"]),
    (DataKind::RobotsFiles, &["robots_files"]),
    (DataKind::PageSource, &["page_html"]),
    (DataKind::ResponseHeaders, &["http_headers"]),
    (DataKind::Configuration, &["crawl_config"]),
    (DataKind::CrawlFacts, &["crawl_meta"]),
];

/// Woher die Einwilligung für einen Vorgang kommt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConsentSource {
    /// Aus der Ablage. Wird sie zurückgenommen, bricht der Vorgang ab, auch in einem anderen Prozess.
    #[default]
    Stored,
    /// Nur für diesen Aufruf (`--evnxt-consent`); nichts wird gespeichert.
    ThisCall,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    accounts: BTreeMap<String, Entry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    version: u32,
    granted_at: Timestamp,
}

/// Ablage der Einwilligungen. Eine fehlende oder unlesbare Datei heißt: keine Einwilligung.
#[derive(Debug, Clone)]
pub struct ConsentStore {
    path: PathBuf,
}

impl ConsentStore {
    pub(super) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Ob für das Konto eine Einwilligung zur aktuellen Inhaltsliste vorliegt.
    pub fn is_granted(&self, account_id: &str) -> bool {
        self.is_granted_for(account_id, CONTENT_VERSION)
    }

    fn is_granted_for(&self, account_id: &str, version: u32) -> bool {
        self.read()
            .accounts
            .get(account_id)
            .is_some_and(|e| e.version == version)
    }

    /// Hält die Zustimmung zur aktuellen Inhaltsliste fest.
    pub fn grant(&self, account_id: &str, now: Timestamp) -> std::io::Result<()> {
        let mut stored = self.read();
        stored.accounts.insert(
            account_id.into(),
            Entry {
                version: CONTENT_VERSION,
                granted_at: now,
            },
        );
        self.write(&stored)
    }

    /// Nimmt die Einwilligung zurück. Eine laufende Übertragung mit [`ConsentSource::Stored`] bricht vor der nächsten Anfrage
    /// ab; sofort endet sie mit `Control::cancel`.
    pub fn withdraw(&self, account_id: &str) -> std::io::Result<()> {
        let mut stored = self.read();
        if stored.accounts.remove(account_id).is_none() {
            return Ok(());
        }
        self.write(&stored)
    }

    fn read(&self) -> Stored {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write(&self, stored: &Stored) -> std::io::Result<()> {
        std::fs::create_dir_all(self.path.parent().unwrap_or(Path::new(".")))?;
        let draft = self.path.with_extension("json.neu");
        std::fs::write(
            &draft,
            serde_json::to_vec(stored).map_err(std::io::Error::other)?,
        )?;
        std::fs::rename(&draft, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    // spec: CLOUD-017
    #[test]
    fn consent_is_bound_to_account_and_content_version_and_can_be_withdrawn() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("neu").join("consent.json");
        let store = ConsentStore::new(path.clone());
        assert!(!store.is_granted("a"));
        store.grant("a", Timestamp::now_utc()).unwrap();
        let reopened = ConsentStore::new(path.clone());
        assert!(reopened.is_granted("a"));
        assert!(!reopened.is_granted("b"), "anderes Konto");
        assert!(
            !reopened.is_granted_for("a", CONTENT_VERSION + 1),
            "neue Inhaltsliste"
        );
        reopened.withdraw("a").unwrap();
        assert!(!store.is_granted("a"));
        std::fs::write(&path, "kaputt").unwrap();
        assert!(!store.is_granted("a"));
    }

    // spec: CLOUD-017
    #[test]
    fn the_overview_covers_exactly_the_shared_tables() {
        let named: Vec<&str> = SHARED_DATA
            .iter()
            .flat_map(|(_, t)| t.iter().copied())
            .collect();
        let unique: BTreeSet<&str> = named.iter().copied().collect();
        assert_eq!(unique.len(), named.len(), "Tabelle doppelt");
        assert_eq!(
            unique,
            os_store::share::SHARED_TABLES.iter().copied().collect()
        );
    }
}

//! Anpassungen von Issues je Profil (UI-151, `issues.overrides`): Typ, Priorität und „abgeschaltet“.
//!
//! [`super::Issues`] wendet sie an; hier stehen nur die Regeln. Unbekannte Kennungen werden übergangen und gemeldet
//! ([`warnings`]). Steht eine Kennung mehrfach in der Liste, gilt der letzte Eintrag.
use std::collections::BTreeMap;

use os_model::{ConfigIssue, ConfigIssueKind, CrawlConfig, IssueOverride};

use super::CatalogEntry;

/// Kennzeichen der Warnung zu einer unbekannten Kennung.
pub const UNKNOWN_ISSUE: &str = "unknown-issue";

/// Auswahl „Anzeigen“ des Issues-Tabs (UI-151).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IssueShow {
    /// Eingeschaltete Issues mit mindestens einer URL.
    #[default]
    Found,
    /// Alle Issues mit erfüllter Voraussetzung, auch mit 0 URLs und abgeschaltete.
    All,
    /// Nur abgeschaltete.
    Disabled,
}

#[derive(Debug, Clone)]
struct Effective {
    /// Eintrag mit wirksamem Typ und wirksamer Priorität.
    entry: CatalogEntry,
    enabled: bool,
    customised: bool,
}

/// Wirksame Abweichungen je Kennung; Einträge ohne Unterschied zum Katalog fehlen.
#[derive(Debug, Clone, Default)]
pub(super) struct Overrides(BTreeMap<String, Effective>);

impl Overrides {
    pub(super) fn new(cfg: &CrawlConfig, user: &[CatalogEntry]) -> Self {
        let mut out = BTreeMap::new();
        for wanted in &cfg.issues.overrides {
            let Some(standard) = find(user, &wanted.id) else {
                continue;
            };
            // Der letzte Eintrag gilt auch dann, wenn er zum Standard zurückführt.
            out.remove(&wanted.id);
            let Some(change) = reduced(wanted, standard) else {
                continue;
            };
            let mut entry = standard.clone();
            entry.issue_type = change.issue_type.unwrap_or(entry.issue_type);
            entry.priority = change.priority.unwrap_or(entry.priority);
            out.insert(
                wanted.id.clone(),
                Effective {
                    enabled: change.enabled.unwrap_or(standard.default_enabled),
                    customised: change.enabled == Some(true)
                        || change.issue_type.is_some()
                        || change.priority.is_some(),
                    entry,
                },
            );
        }
        Self(out)
    }

    pub(super) fn effective<'a>(&'a self, standard: &'a CatalogEntry) -> &'a CatalogEntry {
        self.0.get(&standard.id).map_or(standard, |o| &o.entry)
    }

    pub(super) fn is_enabled(&self, entry: &CatalogEntry) -> bool {
        self.0
            .get(&entry.id)
            .map_or(entry.default_enabled, |o| o.enabled)
    }

    pub(super) fn is_customised(&self, id: &str) -> bool {
        self.0.get(id).is_some_and(|o| o.customised)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn find<'a>(user: &'a [CatalogEntry], id: &str) -> Option<&'a CatalogEntry> {
    super::catalog()
        .iter()
        .chain(super::conditional())
        .chain(user)
        .find(|e| e.id == id)
}

/// Nur die Werte, die vom Katalog abweichen; `None` ohne Abweichung.
fn reduced(wanted: &IssueOverride, standard: &CatalogEntry) -> Option<IssueOverride> {
    let out = IssueOverride {
        id: wanted.id.clone(),
        enabled: wanted.enabled.filter(|v| *v != standard.default_enabled),
        issue_type: wanted.issue_type.filter(|v| *v != standard.issue_type),
        priority: wanted.priority.filter(|v| *v != standard.priority),
    };
    (out.enabled.is_some() || out.issue_type.is_some() || out.priority.is_some()).then_some(out)
}

/// Entfernt vor dem Speichern, was dem Katalog entspricht. Unbekannte Kennungen bleiben stehen: Sie können aus einer
/// neueren Version stammen und gingen sonst beim Austausch des Profils verloren.
pub fn normalize(cfg: &mut CrawlConfig) {
    if cfg.issues.overrides.is_empty() {
        return;
    }
    let user = super::ai::user_entries(cfg);
    cfg.issues.overrides.retain_mut(|o| {
        let Some(standard) = find(&user, &o.id) else {
            return true;
        };
        match reduced(o, standard) {
            Some(change) => {
                *o = change;
                true
            }
            None => false,
        }
    });
}

/// Warnungen zu Kennungen, die weder der Katalog noch eine eigene Frage des Profils nennt.
pub fn warnings(cfg: &CrawlConfig) -> Vec<ConfigIssue> {
    if cfg.issues.overrides.is_empty() {
        return Vec::new();
    }
    // Regeln eigener Fragen gelten hier auch bei ausgeschalteter KI als bekannt.
    let mut with_ai = cfg.clone();
    with_ai.ai.enabled = true;
    let user = super::ai::user_entries(&with_ai);
    cfg.issues
        .overrides
        .iter()
        .enumerate()
        .filter(|(_, o)| find(&user, &o.id).is_none())
        .map(|(i, o)| ConfigIssue {
            code: UNKNOWN_ISSUE.into(),
            position: None,
            kind: ConfigIssueKind::Warning,
            path: format!("issues.overrides[{i}].id"),
            line: None,
            column: None,
            message: format!("unbekanntes Issue „{}“; der Eintrag wird übergangen", o.id),
        })
        .collect()
}

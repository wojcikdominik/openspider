//! Issues aus Antworten der Decision-Fragen (08 AI-041).
//!
//! Die Issues mitgelieferter Fragen stehen in `core/issues/prepared/ai.toml` mit `requires = ["ai-question:<id>"]`. Ohne
//! aktive Frage kennt das Register ihren Filter nicht; der feste Katalog ([`super::catalog`]) nennt sie deshalb nie.
//! Regeln eigener Fragen stehen im Profil (`ai.questions[].issues`) und kommen über [`Issues`] dazu. Jede Issue-Liste nimmt daher [`Issues::new`] mit der Konfiguration des Crawls.
use os_model::ai::issue_rules;
use os_model::{CrawlConfig, Value};
use serde_json::Value as Json;

use super::{render, CatalogEntry, IssueRow, IssueTexts, Lang};
use crate::views::FilterCount;

/// Präfix der Voraussetzung in `requires`.
pub const REQUIRES_PREFIX: &str = "ai-question:";
/// Wert der Spalte `Detection` für Issues aus KI-Antworten.
pub const DETECTION_AI: &str = "AI";
/// Kopf der Spalte in Issue-Exporten.
pub const DETECTION: &str = "Detection";

/// Fragen, die ein Eintrag voraussetzt; je Listenelement genügt eine der mit `|` getrennten Fragen.
pub(crate) fn required_questions(entry: &CatalogEntry) -> impl Iterator<Item = Vec<&str>> {
    entry
        .requires
        .iter()
        .filter_map(|r| r.strip_prefix(REQUIRES_PREFIX))
        .map(|r| r.split('|').collect())
}

/// Ist `text` eine zulässige Voraussetzung?
pub(super) fn valid_requirement(text: &str) -> bool {
    text.strip_prefix(REQUIRES_PREFIX)
        .is_some_and(|ids| ids.split('|').all(crate::tabs::ai_decisions::id_ok))
}

/// Eintrag je Issue-Regel der eigenen Fragen (Systemfragen gewinnen bei gleicher `id`, K4-63).
fn user_entries(cfg: &CrawlConfig) -> Vec<CatalogEntry> {
    if !cfg.ai.enabled {
        return Vec::new();
    }
    let system = crate::tabs::ai_decisions::bundled_ids();
    let mut out: Vec<CatalogEntry> = Vec::new();
    for def in &cfg.ai.questions {
        let get = |key: &str| def.get(key).and_then(Json::as_str);
        let (Some(id), Some(name)) = (get("id"), get("name")) else {
            continue;
        };
        if system.iter().any(|s| s == id) {
            continue;
        }
        let tab = if get("subject") == Some("image") {
            "Images"
        } else {
            crate::tabs::ai_decisions::ID
        };
        for (i, rule) in issue_rules::read(def.get("issues"))
            .0
            .into_iter()
            .enumerate()
        {
            let filter = format!("{name}: {}", rule.filter);
            if out
                .iter()
                .any(|e| e.tab == tab && e.filter.eq_ignore_ascii_case(&filter))
            {
                continue;
            }
            let key = format!("ai-question-{id}-{}", i + 1);
            out.push(CatalogEntry {
                doc_key: rule.doc_key.unwrap_or_else(|| key.clone()),
                id: key,
                tab: tab.to_string(),
                filter,
                issue_type: rule.issue_type,
                priority: rule.priority,
                type_rule: rule.type_rule,
                priority_rule: rule.priority_rule,
                override_reason: None,
                requires: vec![format!("{REQUIRES_PREFIX}{id}")],
                needs_crawl_analysis: false,
                text_params: Vec::new(),
                default_enabled: true,
            });
        }
    }
    out
}

/// Der Issue-Katalog für eine Konfiguration: die mitgelieferten Einträge, die Issues aktiver Systemfragen und die Regeln
/// eigener Fragen.
#[derive(Debug, Clone, Default)]
pub struct Issues {
    active: Vec<&'static CatalogEntry>,
    user: Vec<CatalogEntry>,
}

impl Issues {
    pub fn new(cfg: &CrawlConfig) -> Self {
        Self {
            active: super::conditional()
                .iter()
                .filter(|e| crate::tabs::ai_decisions::offers_issue_filter(cfg, &e.filter))
                .collect(),
            user: user_entries(cfg),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &CatalogEntry> {
        super::catalog()
            .iter()
            .chain(self.active.iter().copied())
            .chain(&self.user)
    }

    /// Eintrag zu einer Issue-Kennung. Kennt auch Issues abgewählter Systemfragen: Eine gespeicherte Segmentregel darauf
    /// bleibt gültig und „ausstehend“ (AI-040). Listen nehmen [`Self::iter`].
    pub fn by_id(&self, id: &str) -> Option<&CatalogEntry> {
        self.iter().chain(super::conditional()).find(|e| e.id == id)
    }

    /// Wie [`super::entry_for`], mit den Regeln eigener Fragen und ohne ab Werk ausgeschaltete Einträge (UI-151): Ein
    /// solcher Filter zeigt sich in keiner Issue-Ausgabe und trägt keine Issue-Kennzeichnung.
    pub fn entry_for(&self, tab: &str, filter: &str) -> Option<&CatalogEntry> {
        super::entry_for(tab, filter)
            .or_else(|| {
                self.active
                    .iter()
                    .copied()
                    .chain(&self.user)
                    .find(|e| e.tab == tab && e.filter.eq_ignore_ascii_case(filter))
            })
            .filter(|e| e.default_enabled)
    }

    /// Wie [`super::issues_from_counts`], mit den Regeln eigener Fragen.
    pub fn from_counts(&self, counts: &[FilterCount]) -> Vec<IssueRow> {
        super::rows_from_counts(counts, &|tab, filter| self.entry_for(tab, filter))
    }

    /// Texte eines Eintrags. Issues eigener Fragen haben keinen Katalogtext; dort stehen Frage und Antwort.
    pub fn texts(
        &self,
        entry: &CatalogEntry,
        lang: Lang,
        params: &[(&str, Value)],
    ) -> Option<IssueTexts> {
        if !self.user.iter().any(|e| e.id == entry.id) {
            return super::texts(&entry.doc_key, lang, params);
        }
        let filter = &entry.filter;
        Some(match lang {
            Lang::De => IssueTexts {
                what: format!("Die eigene KI-Frage liefert für diese URLs das Ergebnis „{filter}“."),
                why: "Die Issue-Regel der Frage stuft dieses Ergebnis als Befund ein.".into(),
                fix: "Prüfe die Antwort auf den betroffenen Seiten und passe Seite, Frage oder Schwellwert an.".into(),
            },
            Lang::En => IssueTexts {
                what: format!("The custom AI question returns “{filter}” for these URLs."),
                why: "The issue rule of the question classifies this result as a finding.".into(),
                fix: "Check the answer on the affected pages and adjust the page, the question or the threshold.".into(),
            },
        })
    }

    /// Filtername mit aufgelösten Schwellen; Namen eigener Fragen bleiben wörtlich.
    pub fn label(&self, entry: &CatalogEntry, params: &[(&str, Value)]) -> String {
        if self.user.iter().any(|e| e.id == entry.id) {
            entry.filter.clone()
        } else {
            render::filter_label(entry, params)
        }
    }

    /// Kennzeichen `Detection` einer Issue-Zeile: `AI` für Issues aus KI-Antworten.
    pub fn detection(&self, id: &str) -> Option<&'static str> {
        self.by_id(id).and_then(CatalogEntry::detection)
    }
}

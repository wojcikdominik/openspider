//! Bereich `trap_guard` der Konfiguration: Fallenwächter (CRAWL-153). Die Wertebereiche stehen in `validate::INT_RANGES`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::enums::TrapGuardSignal;

/// Fallenwächter (CRAWL-153).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct TrapGuardConfig {
    /// Fallenwächter einschalten.
    pub enabled: bool,
    /// Wirksame Signale.
    pub signals: Vec<TrapGuardSignal>,
    /// `repeat` und `depth`: so viele URLs je Muster werden noch aufgenommen (0 = ab der ersten abweisen).
    pub evidence_pages: u32,
    /// `depth`: Höchstzahl der Pfadsegmente ohne Signal.
    pub max_path_segments: u32,
    /// `params`: Zahl verschiedener Mengen von Parameternamen je Pfadstamm, ab der das Signal greift.
    pub param_sets: u32,
    /// `params`: so viele URLs des Pfadstamms werden ab der Schwelle noch aufgenommen.
    pub param_extra_urls: u32,
    /// `content`: Mindestzahl abgerufener Seiten eines Musters.
    pub content_min_pages: u32,
    /// `content`: Anteil gleicher Inhalte in Prozent.
    pub content_share: u32,
    /// `level`: Faktor gegenüber der vorigen Crawl-Tiefe (größer als 1).
    pub level_factor: f64,
    /// `level`: Mindestzahl abgerufener Seiten der Crawl-Tiefe.
    pub level_min_urls: u64,
    /// `level`: Anteil eines Musters an der Crawl-Tiefe in Prozent.
    pub level_share: u32,
}

impl Default for TrapGuardConfig {
    fn default() -> Self {
        TrapGuardConfig {
            enabled: false,
            signals: TrapGuardSignal::ALL.to_vec(),
            evidence_pages: 3,
            max_path_segments: 10,
            param_sets: 10,
            param_extra_urls: 50,
            content_min_pages: 20,
            content_share: 80,
            level_factor: 8.0,
            level_min_urls: 1_000,
            level_share: 80,
        }
    }
}

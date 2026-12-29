//! DTOs des KI-Command-Katalogs (Plan M4 3.3, M4-F02). Gerüst: Die Fachpakete füllen die Commands und dürfen die
//! Typen additiv erweitern; Geldbeträge in Mikro-USD wie im `BudgetLedger` (AI-013, 08 Konventionen).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Argumente eines KI-Laufs über bereits gecrawlte URLs (Aufgaben wie `--ai-tasks`, Stichprobe wie `--ai-sample`,
/// Budget wie `--ai-budget`; AI-022, AI-023, AI-013).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct AiRunArgs {
    /// Aufgaben bzw. Fragen-IDs; leer = die im Profil aktiven.
    #[serde(default)]
    pub tasks: Vec<String>,
    /// Stichprobengröße (AI-023); ohne = alle URLs des Geltungsbereichs.
    #[serde(default)]
    pub sample: Option<u32>,
    /// Budget dieses Laufs in Mikro-USD (AI-013); ohne = Crawl-Budget.
    #[serde(default)]
    pub budget_micro_usd: Option<u64>,
    /// Welche Einträge der Lauf sendet (M4-D02b); ohne = offene Einträge (`open`). Voranschlag und Lauf zählen
    /// dieselben Einträge (AI-012).
    #[serde(default)]
    pub selection: Option<AiRunSelection>,
    /// Modell der Decision-Fragen nur für diesen Lauf („Refusals mit anderem Modell erneut versuchen“, AI-038); ohne =
    /// Modellwahl des Profils (AI-011).
    #[serde(default)]
    pub model: Option<AiRunModel>,
}

/// Auswahl der Einträge eines KI-Laufs (M4-D02b; 08 AI-013, AI-015, AI-020, AI-038).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AiRunSelection {
    /// Offene Einträge und Einträge ohne Zeile („KI-Analyse starten“, „Neu analysieren“).
    #[default]
    Open,
    /// „Fehlgeschlagene erneut anfragen“: `Error: …`, `Quota exceeded`, `Budget exceeded`.
    Failed,
    /// „Budget erhöhen und fortsetzen“: nur `Budget exceeded`.
    BudgetExceeded,
    /// „Refusals erneut versuchen“ (umgeht den Cache nur für Refusals) bzw. mit anderem Modell: nur `Refusal`.
    Refusals,
}

/// Modell eines Laufs (Schreibweise wie `ai.tasks.<task>.model` im Profil).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AiRunModel {
    pub provider: String,
    pub model: String,
    /// Endpunkt (`messages`, `responses`, `decisions`, `chat-completions` …).
    pub endpoint: String,
}

/// Kostenstand des gemeinsamen `BudgetLedger` für das Statusleistenfeld `Kosten` (UI-013 [M4], AI-013); alle
/// Beträge in Mikro-USD. Das Anzeigeformat setzt die Oberfläche (M4-U01).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct AiCostSnapshot {
    /// Verbraucht insgesamt.
    pub spent_micro_usd: u64,
    /// Budget; ohne = unbegrenzt (AI-013).
    pub budget_micro_usd: Option<u64>,
    /// Davon KI.
    pub ai_micro_usd: u64,
    /// Davon DataForSEO (ab M5).
    pub data_for_seo_micro_usd: u64,
    /// Offene Reservierungen.
    pub reserved_micro_usd: u64,
    /// Warnschwelle erreicht (Verbrauch + offene Reservierungen ≥ `warning_percent` der Grenzen der Crawl-Datei,
    /// AI-013). Der Kern liefert es immer; optional nur für ältere Aufrufer (fehlt = nicht erreicht).
    #[serde(default)]
    #[ts(optional = nullable)]
    pub warning: bool,
    /// Gesperrt nach einer Ist-Antwort über ihrer Reservierung, bis eine Grenze angehoben wird (AI-013). Fehlt = nicht
    /// gesperrt.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub halted: bool,
    /// Die Crawl-Datei enthält Requests ohne bekannten Preis: Der Betrag trägt den Zusatz „+ unbekannt“ (AI-013, Nachtrag
    /// 22.12.2026). Fehlt = nein.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional = nullable)]
    pub price_unknown: bool,
}

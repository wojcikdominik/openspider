//! DTOs der Ansicht „KI-Protokoll“ (M4-U02; 08 AI-014 „Eingaben/Konfiguration“ und Nachtrag 28.11.2026, AI-015 Nachtrag
//! 28.11.2026). Die Commands tauschen JSON (`JsonValue` im Katalog); die Formen stehen hier und in
//! `apps/desktop/src/features/ai/log/api.ts`. Geldbeträge in Mikro-USD wie im `BudgetLedger` (AI-013).
use serde::{Deserialize, Serialize};

/// Argumente von `ai.costLog`: Filter der Ansicht (Aufgabe, Modell, Status, Zeitraum). Fehlend bzw. `null` = kein
/// Filter. Der Zeitraum ist ein Tag (`YYYY-MM-DD`) oder ein Zeitpunkt (ISO 8601, UTC) und gilt einschließlich.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CostLogArgs {
    pub task: Option<String>,
    pub model: Option<String>,
    pub status: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// Summen einer Gruppe (Summenzeile je Aufgabe und Modell, AI-014) bzw. aller gefilterten Zeilen (`task`/`model` leer).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostLogTotals {
    pub task: String,
    pub model: String,
    /// Anbieterkennung; gleiche Modellnamen verschiedener Anbieter haben eigene Summenzeilen (INTEG-161).
    pub provider: String,
    /// Zeilen ohne bekannten Preis; ab 1 trägt der Betrag „+ unbekannt“ (AI-013, Nachtrag 22.12.2026).
    pub price_unknown: u64,
    pub requests: u64,
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    /// Teilmenge von `output_tokens` (nicht zusätzlich berechnet, AI-014 Nachtrag 24.11.2026).
    pub reasoning_tokens: u64,
    pub images: u64,
    pub token_cost_micro_usd: u64,
    pub fixed_fees_micro_usd: u64,
    pub regional_uplift_micro_usd: u64,
    pub cost_micro_usd: u64,
    pub computed_cost_micro_usd: u64,
}

/// Mögliche Filterwerte (aus den Zeilen der Datei) und Zeitraum der Zeilen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostLogOptions {
    pub tasks: Vec<String>,
    pub models: Vec<String>,
    pub statuses: Vec<String>,
    pub first: Option<String>,
    pub last: Option<String>,
}

/// Einträge des Caches einer Frage-, Prompt- bzw. Aufgabenvorlagen-ID (Auswahl für „Cache für Aufgabe/Frage leeren“).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheDefinition {
    pub id: String,
    pub entries: u64,
}

/// Cache-Statistik im KI-Protokoll (AI-015: Treffer, Einträge, Größe).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    /// Protokollzeilen mit `Cache Hit = true`.
    pub hits: u64,
    pub entries: u64,
    /// Davon Refusals.
    pub refusals: u64,
    /// Summe der gespeicherten Bytes (ohne Index- und Seitenverwaltung von SQLite).
    pub size_bytes: u64,
    pub definitions: Vec<CacheDefinition>,
}

/// Ergebnis von `ai.costLog`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostLogView {
    /// Kanonische Spalten (`os_store::ai::requests::COLUMNS`, wie im Export `AI:Request Log`).
    pub columns: Vec<String>,
    /// Zellen je Zeile in der Reihenfolge von `columns`, als Text wie in der Exportdatei (Beträge USD mit Punkt und
    /// sechs Nachkommastellen, leere Werte leer); höchstens [`CostLogView::row_limit`] Zeilen.
    pub rows: Vec<Vec<String>>,
    /// Gefilterte Zeilen insgesamt (kann größer sein als `rows`).
    pub row_count: u64,
    pub row_limit: u64,
    /// Summenzeilen je Aufgabe und Modell unter dem Filter.
    pub totals: Vec<CostLogTotals>,
    /// Summe aller gefilterten Zeilen.
    pub total: CostLogTotals,
    pub options: CostLogOptions,
    pub cache: CacheStats,
    /// Die Crawl-Datei ist schreibbar geöffnet (sonst sind Übernehmen und Leeren nicht möglich).
    pub writable: bool,
}

/// Argumente von `ai.cacheImport`: Pfad der anderen Crawl-Datei (Dateiauswahl).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheImportArgs {
    pub path: String,
}

/// Ergebnis von `ai.cacheImport`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheImportResult {
    pub read: u64,
    pub imported: u64,
    pub kept_existing: u64,
}

/// Argumente von `ai.cacheClear`: Frage-, Prompt- bzw. Aufgabenvorlagen-ID (alle Versionen).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheClearArgs {
    pub definition_id: String,
}

/// Ergebnis von `ai.cacheClear`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheClearResult {
    pub removed: u64,
}

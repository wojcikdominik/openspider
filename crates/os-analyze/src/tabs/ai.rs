//! Tab „AI“ (04 INTEG-174): Ergebnisse der eigenen Prompts, je Prompt eine Ergebnis- und eine Statusspalte und ein Filter gleichen
//! Namens; dieselben Spalten stehen im Tab „Internal“.
//!
//! * **Zeilen:** die Seiten, für die Prompts laufen (INTEG-162), dazu interne Bild-URLs, sobald ein Prompt ein Bild als Eingabe
//!   hat, und externe Bilder, die ein Lauf aufgenommen hat (08 AI-026).
//! * **Stand:** Es gelten die Ergebnisse des aktuellen Stands eines Prompts (`os_store::ai::prompt_results::version_of`), wie bei den
//!   Statuszahlen der App. Nach einer Änderung an Text, Modell oder Eingabe sind die Zellen leer, bis der Prompt neu gelaufen ist.
//! * **Ausgeschaltete Prompts** behalten ihre Spalten; nicht lesbare Einträge und entfallene Kategorien (INTEG-166) haben keine.
use os_model::ai::prompts::{read_prompts, PromptCategory, PromptInput, MAX_PROMPTS};
use os_model::CrawlConfig;
use os_store::ai::prompt_results::version_of;

use crate::defs::{
    intern, ColumnDef, ColumnKind, ColumnSource, ColumnSql, FilterDef, FilterKind, SearchOps,
    TabDef,
};

/// Kennung des Tabs.
pub const ID: &str = "AI";

const PAGES: &str = "u.is_internal = 1 AND u.content_class = 'HTML' AND u.status_code = 200";
/// Externe Bilder nur mit eigenem Ergebnis: Ein Lauf nimmt sie mit „Externe Bilder einbeziehen“ auf (08 AI-026); ohne die
/// Option steht für sie höchstens `Skipped (scope)`.
const PAGES_AND_IMAGES: &str =
    "u.status_code = 200 AND ((u.is_internal = 1 AND u.content_class IN ('HTML', 'Images')) \
     OR EXISTS (SELECT 1 FROM ai_prompt_results x WHERE x.url_id = u.id AND x.status <> 'Skipped (scope)'))";

/// Quelle der Werte; daran erkennt [`super::ai_decisions::is_ai_column`] die Spalten.
pub(super) const SOURCE: &str = "FROM ai_prompt_results r WHERE";

const OK: &str = "r.status IN ('Success', 'Success (cached)')";
/// Der Prompt lief für die URL: Es ging eine Anfrage hinaus, oder ihr Ergebnis stand schon im Cache.
const EXECUTED: &str = "(r.status IN ('Success', 'Success (cached)', 'Refusal') \
     OR (r.status LIKE 'Error: %' AND r.status <> 'Error: Missing API key'))";
/// Statuswerte des Filters `Errors` (08 AI-020).
const ERRORS: &str =
    "(r.status LIKE 'Error: %' OR r.status IN ('Quota exceeded', 'Budget exceeded'))";

/// Ein Prompt mit Spalten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptColumns {
    pub id: String,
    /// Name der Ergebnisspalte und des Filters.
    pub name: &'static str,
    pub category: PromptCategory,
    takes_image: bool,
    version: String,
}

impl PromptColumns {
    fn row(&self) -> String {
        format!(
            "{SOURCE} r.url_id = u.id AND r.prompt_id = '{}' AND r.prompt_version = '{}'",
            self.id, self.version
        )
    }

    fn pick(&self, expr: &str) -> String {
        format!("(SELECT {expr} {})", self.row())
    }

    fn holds(&self, cond: &str) -> String {
        format!("EXISTS (SELECT 1 {} AND {cond})", self.row())
    }

    fn columns(&self) -> Vec<ColumnDef> {
        let value = |expr: &str| self.pick(&format!("CASE WHEN {OK} THEN {expr} END"));
        let text = |key: &str, sql: &str| ColumnDef::dynamic(key, sql, ColumnKind::Text, true);
        let mut out = match self.category {
            PromptCategory::Chat => vec![text(self.name, &value("json_extract(r.result_json, '$')"))],
            PromptCategory::Embeddings => vec![text(
                self.name,
                &value("'Vector (' || json_extract(r.result_json, '$.dimensions') || ')'"),
            )],
            PromptCategory::Moderation => vec![
                ColumnDef::dynamic(
                    self.name,
                    &value("json_extract(r.result_json, '$.flagged')"),
                    ColumnKind::Bool,
                    true,
                ),
                text(
                    &categories_name(self.name),
                    &value(
                        "(SELECT group_concat(c.value, ', ') FROM json_each(r.result_json, '$.categories') c)",
                    ),
                ),
            ],
        };
        out.push(ColumnDef {
            status_hints: if self.takes_image {
                super::ai_suggestions::AI_STATUS_HINTS
            } else {
                super::ai_suggestions::PROMPT_STATUS_HINTS
            },
            ..text(&status_name(self.name), &self.pick("r.status"))
        });
        out
    }

    fn filter(&self) -> FilterDef {
        filter(self.name, &self.holds(EXECUTED))
    }
}

fn status_name(name: &str) -> String {
    format!("{name} Status")
}

fn categories_name(name: &str) -> String {
    format!("{name} Categories")
}

fn filter(id: &'static str, predicate: &str) -> FilterDef {
    FilterDef {
        predicate: intern(predicate),
        ..FilterDef::placeholder(id, FilterKind::Live, &[])
    }
}

/// Prompts des Profils, die Spalten haben, in dessen Reihenfolge.
///
/// Spaltennamen sind im Tab „AI“ und in „Internal“ gleich und eindeutig: Trägt schon eine andere Spalte den Namen, erhält der spätere
/// Prompt eine Nummer (`Preis (2)`).
pub fn prompt_columns(cfg: &CrawlConfig) -> Vec<PromptColumns> {
    if cfg.ai.prompts.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<PromptColumns> = Vec::new();
    let mut taken = reserved(cfg);
    for entry in read_prompts(cfg, &cfg.ai.prompts).iter().take(MAX_PROMPTS) {
        let Some((def, category)) = entry.def.as_ref().and_then(|d| Some((d, d.category()?)))
        else {
            continue;
        };
        // Die Kennung steht als Text im SQL.
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if def.id.is_empty() || !def.id.bytes().all(plain) || out.iter().any(|p| p.id == def.id) {
            continue;
        }
        let wanted = entry.display_name.split_whitespace().collect::<Vec<_>>();
        let wanted = wanted.join(" ");
        let mut name = wanted.clone();
        let mut n = 2;
        while !is_free(&taken, &name) {
            name = format!("{wanted} ({n})");
            n += 1;
        }
        let prompt = PromptColumns {
            id: def.id.clone(),
            name: intern(&name),
            category,
            takes_image: def.input == PromptInput::Image,
            version: version_of(def),
        };
        taken.columns.extend(prompt.columns());
        out.push(prompt);
    }
    out
}

/// Alle Spalten, neben denen die der Prompts stehen.
fn reserved(cfg: &CrawlConfig) -> TabDef {
    let mut others = cfg.clone();
    others.ai.prompts.clear();
    let mut out = super::internal::tab();
    out.columns.extend(tab().columns);
    out.columns
        .extend(super::dynamic_columns("Internal", &others));
    out.columns.extend(crate::segments::columns(cfg));
    out
}

fn is_free(taken: &TabDef, name: &str) -> bool {
    let is_filter = |f: &FilterDef| f.id.eq_ignore_ascii_case(name);
    let mut columns = [name.to_string(), status_name(name), categories_name(name)].into_iter();
    !tab().filters.iter().any(is_filter)
        && !columns.any(|c| crate::views::column_name_resolves(taken, &c))
}

/// Zeilen des Tabs für diese Konfiguration.
pub fn population(cfg: &CrawlConfig) -> &'static str {
    let image = |v: &serde_json::Value| {
        serde_json::from_value(v["input"].clone())
            .is_ok_and(|i: PromptInput| i == PromptInput::Image)
    };
    if cfg.ai.prompts.iter().any(image) {
        PAGES_AND_IMAGES
    } else {
        PAGES
    }
}

/// Definition des Tabs; Spalten und Filter der Prompts ergänzt [`column_source`].
pub fn tab() -> TabDef {
    let mut tab = super::stub_tab(ID);
    tab.population = PAGES;
    // Schmale Basisspalten, damit die Antworten ohne langes Rollen sichtbar sind.
    let text = |key, sql, default_width| ColumnDef {
        default_width,
        search_ops: SearchOps::TEXT,
        ..ColumnDef::new(key, sql, ColumnKind::Text, true)
    };
    tab.columns.extend([
        text("Content Type", "u.content_type", 140),
        ColumnDef::new("Status Code", "u.status_code", ColumnKind::Int, true),
        text("Status", "u.status", 80),
        text("Indexability", "u.indexability", 100),
        text("Indexability Status", "u.indexability_status", 120),
    ]);
    tab.filters = vec![
        FilterDef::placeholder("All", FilterKind::Live, &[]),
        errors(&[]),
    ];
    tab
}

/// Filter „Errors“ über die Prompts des Profils, ohne Prompts über alle gespeicherten Ergebnisse.
fn errors(prompts: &[PromptColumns]) -> FilterDef {
    let any: Vec<String> = prompts.iter().map(|p| p.holds(ERRORS)).collect();
    if any.is_empty() {
        let stored = format!("EXISTS (SELECT 1 {SOURCE} r.url_id = u.id AND {ERRORS})");
        filter("Errors", &stored)
    } else {
        filter("Errors", &any.join(" OR "))
    }
}

struct Source {
    internal: bool,
}

impl ColumnSource for Source {
    fn columns(&self, cfg: &CrawlConfig) -> Vec<ColumnDef> {
        prompt_columns(cfg)
            .iter()
            .flat_map(PromptColumns::columns)
            .collect()
    }
    fn filters(&self, cfg: &CrawlConfig) -> Vec<FilterDef> {
        if self.internal {
            return Vec::new();
        }
        let prompts = prompt_columns(cfg);
        std::iter::once(errors(&prompts))
            .chain(prompts.iter().map(PromptColumns::filter))
            .collect()
    }
}

pub fn column_source() -> Option<Box<dyn ColumnSource>> {
    Some(Box::new(Source { internal: false }))
}

/// Dieselben Spalten in „Internal“.
pub fn internal_column_source() -> Option<Box<dyn ColumnSource>> {
    Some(Box::new(Source { internal: true }))
}

/// Ist `c` eine Spalte eigener Prompts?
pub fn is_prompt_column(c: &ColumnDef) -> bool {
    matches!(c.sql, ColumnSql::Expr(sql) if sql.contains(SOURCE))
}

#[cfg(test)]
mod tests {
    // spec: AI-020
    #[test]
    fn filter_fixture_matches_registered_empty_tabs() {
        let fixture: toml::Value =
            toml::from_str(include_str!("../../../../docs/plan/M4-filters.toml")).unwrap();
        // Registrierte Definitionen einschließlich der in 1.1 nicht angebotenen Platzhalter (K4-106).
        let tabs = super::super::all_registered();
        for entry in fixture["tab"].as_array().unwrap() {
            let id = entry["id"].as_str().unwrap();
            // Das Paket `social` ergänzt Tabs außerhalb der KI; geprüft in `tests/filters_registry.rs`.
            if !id.starts_with("AI") {
                continue;
            }
            let tab = tabs.iter().find(|t| t.id == id).unwrap();
            // Von Fachpaketen umgesetzte KI-Tabs sind keine Stubs mehr (M4-V01: AI Suggestions; M4-S02b: AI Search,
            // dort nur die vier llms.txt-Filter, die übrigen bleiben Platzhalter; M4-D02a: AI Decisions, E20; M4-P02: AI).
            let implemented = ["AI", "AI Suggestions", "AI Search", "AI Decisions"].contains(&id);
            if !implemented {
                assert_eq!(tab.population, "0");
            }
            let expected: Vec<_> = entry["filters"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["id"].as_str().unwrap())
                .collect();
            assert_eq!(
                tab.filters.iter().map(|f| f.id).collect::<Vec<_>>(),
                expected
            );
            assert!(implemented || tab.filters.iter().all(|f| f.id == "All" || f.is_stub()));
        }
    }
}

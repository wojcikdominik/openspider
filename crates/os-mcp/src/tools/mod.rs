//! Werkzeuge des MCP-Servers (AGENT-004, AGENT-010 … AGENT-013): `list_crawls`, `crawl_overview`,
//! `query_urls`, `url_details`, `list_issues`. Alle seitenstämmigen Felder (Titel, Texte, Ankertexte, Alt-Texte,
//! Header, Adressen …) stehen ausschließlich in `ToolOutput.untrusted`; die Zusammenfassung enthält nur
//! Zähler, Zustände und Katalogdaten.
//!
//! Die Werkzeuge öffnen die Crawl-Datei je Aufruf nur lesend und rechnen über dieselben Funktionen wie
//! Oberfläche und Export (`os_analyze::views`, `os_analyze::issues`, `os_export::reports`): keine zweite
//! Zählung, keine eigene Sortierung.

mod ai_common;
pub mod ai_decisions;
pub mod ai_links;
pub mod ai_redirects;
pub mod ai_suggestions;
pub mod common;
pub mod compare_crawls;
pub mod crawl;
pub mod crawl_overview;
pub mod export;
pub mod link_metrics;
pub mod list_catalog;
pub mod list_crawls;
pub mod list_issues;
pub mod query_urls;
pub mod sql_query;
pub mod url_content;
pub mod url_details;
pub mod url_screenshot;

use crate::tool::Tool;

/// KI-Werkzeuge der Klasse `cost` (AGENT-030). `suggest_metadata` ist noch ein Platzhalter und wird nicht angeboten.
pub const AI_TOOLS: [&str; 4] = [
    "run_decisions",
    "suggest_metadata",
    "redirect_mapping",
    "internal_link_suggestions",
];

/// Die Werkzeuge, die ein Server anbietet: nur verfügbare ([`Tool::available`], PLUGIN-N1: keine Platzhalter in
/// keiner Schalterstellung); ohne Schalter „KI (Vorschau)“ (Plan M4 E1, E-2 b) zusätzlich ohne die KI-Werkzeuge.
pub fn offered(preview: os_ai::PreviewSwitch) -> Vec<Box<dyn Tool>> {
    all()
        .into_iter()
        .filter(|t| t.available())
        .filter(|t| preview.is_on() || !AI_TOOLS.contains(&t.name()))
        .map(|t| -> Box<dyn Tool> {
            // M4-V01: der Katalog ohne Schalter ohne KI-Tabs und ihre Exporte/Reports.
            if !preview.is_on() && t.name() == "list_catalog" {
                Box::new(list_catalog::ListCatalogWithoutAi)
            } else {
                t
            }
        })
        .collect()
}

/// Die Werkzeuge eines ausgelieferten Servers mit Schalterquelle ([`crate::ToolContext::ai_preview`]): alle verfügbaren
/// (PLUGIN-N1, K4-104); die KI-Werkzeuge blendet [`crate::server::McpServer`] ohne Schalter aus. Ob KI-Tabs, -Spalten, -Exporte und -Issues erscheinen,
/// entscheidet jedes Werkzeug bei jedem Aufruf aus dem aktuellen Schalterstand (05 UI-004, K4-89 „zum Zeitpunkt der
/// Ausgabe“; SCHALTER-N3) – anders als [`offered`], das `list_catalog` beim Start auf den Startzustand festlegt.
pub fn offered_live() -> Vec<Box<dyn Tool>> {
    all().into_iter().filter(|t| t.available()).collect()
}

/// Alle Werkzeuge (nach Freigabe gefiltert durch `permissions`), in der Reihenfolge von `tools/list`.
pub fn all() -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(ai_decisions::AiTool),
        Box::new(ai_suggestions::AiTool),
        Box::new(ai_redirects::AiTool),
        Box::new(ai_links::AiTool),
        Box::new(link_metrics::FetchLinkMetrics),
        Box::new(compare_crawls::CompareCrawls),
        Box::new(list_crawls::ListCrawls),
        Box::new(crawl_overview::CrawlOverview),
        Box::new(query_urls::QueryUrls),
        Box::new(url_details::UrlDetails),
        Box::new(list_issues::ListIssues),
        Box::new(sql_query::SqlQuery),
        Box::new(crawl::CrawlTool("start_crawl")),
        Box::new(crawl::CrawlTool("crawl_status")),
        Box::new(crawl::CrawlTool("pause_crawl")),
        Box::new(crawl::CrawlTool("stop_crawl")),
        Box::new(crawl::CrawlTool("resume_crawl")),
        Box::new(export::Export),
        Box::new(list_catalog::ListCatalog),
        Box::new(url_content::UrlContent),
        Box::new(url_screenshot::UrlScreenshot),
    ]
}

/// MCP-Annotationen eines Werkzeugs (AGENT-042, Nachtrag 24.11.2026): englischer Anzeigename, nur lesend,
/// zerstörerisch, wirkt nach außen (`openWorldHint` des MCP-Protokolls). Je Werkzeug ausdrücklich festgelegt,
/// unabhängig von der Freigabeklasse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolHints {
    pub title: &'static str,
    pub read_only: bool,
    pub destructive: bool,
    /// Das Werkzeug kann Anfragen an fremde Server senden (Crawl, Anbieter-API); lesende Werkzeuge arbeiten nur auf
    /// gespeicherten Crawl-Dateien.
    pub open_world: bool,
}

const fn hints(
    title: &'static str,
    read_only: bool,
    destructive: bool,
    open_world: bool,
) -> ToolHints {
    ToolHints {
        title,
        read_only,
        destructive,
        open_world,
    }
}

/// Annotationen aller Werkzeuge aus [`all`] (auch der KI-Werkzeuge hinter dem Schalter „KI (Vorschau)“).
/// `destructive` nur, wenn das Werkzeug etwas unwiderruflich beendet, löscht oder überschreibt: `stop_crawl`
/// beendet endgültig; `export` legt bei vorhandener Zieldatei einen neuen Namen an und überschreibt nie.
/// `open_world` für Werkzeuge, die fremde Server erreichen können: `start_crawl`/`resume_crawl` (Anfragen an die
/// gecrawlten Websites), `fetch_link_metrics` (Linkmetrik-Anbieter) und die KI-Werkzeuge (KI-Anbieter).
pub const HINTS: [(&str, ToolHints); 21] = [
    (
        "run_decisions",
        hints("Run AI decision questions", false, false, true),
    ),
    (
        "suggest_metadata",
        hints("Suggest metadata (AI)", false, false, true),
    ),
    (
        "redirect_mapping",
        hints("Map redirects (AI)", false, false, true),
    ),
    (
        "internal_link_suggestions",
        hints("Suggest internal links (AI)", false, false, true),
    ),
    (
        "fetch_link_metrics",
        hints("Fetch link metrics", false, false, true),
    ),
    (
        "compare_crawls",
        hints("Compare crawls", true, false, false),
    ),
    ("list_crawls", hints("List crawls", true, false, false)),
    (
        "crawl_overview",
        hints("Crawl overview", true, false, false),
    ),
    ("query_urls", hints("Query URLs", true, false, false)),
    ("url_details", hints("URL details", true, false, false)),
    ("list_issues", hints("List issues", true, false, false)),
    (
        "sql_query",
        hints("Run read-only SQL query", true, false, false),
    ),
    ("start_crawl", hints("Start crawl", false, false, true)),
    ("crawl_status", hints("Crawl status", true, false, false)),
    ("pause_crawl", hints("Pause crawl", false, false, false)),
    ("stop_crawl", hints("Stop crawl", false, true, false)),
    ("resume_crawl", hints("Resume crawl", false, false, true)),
    ("export", hints("Export to file", false, false, false)),
    (
        "list_catalog",
        hints("List catalog names", true, false, false),
    ),
    ("url_content", hints("URL content", true, false, false)),
    (
        "url_screenshot",
        hints("URL screenshot", true, false, false),
    ),
];

/// Annotationen eines Werkzeugs nach [`HINTS`]; `None` für fremde Werkzeuge (z. B. Testattrappen).
pub fn hints_for(name: &str) -> Option<ToolHints> {
    HINTS.iter().find(|(n, _)| *n == name).map(|(_, h)| *h)
}

#[cfg(test)]
mod tests {
    use crate::tool::ToolClass;

    // spec: AGENT-042
    #[test]
    fn every_registered_tool_has_explicit_hints_and_no_stale_entries() {
        let names: Vec<&str> = super::all().iter().map(|t| t.name()).collect();
        for name in &names {
            assert!(super::hints_for(name).is_some(), "{name}");
        }
        for (name, hints) in super::HINTS {
            assert!(names.contains(&name), "{name}");
            assert!(!hints.title.is_empty() && hints.title.is_ascii(), "{name}");
            assert!(!(hints.read_only && hints.destructive), "{name}");
        }
    }

    // spec: AGENT-010, AGENT-011, AGENT-012, AGENT-013
    // spec: AGENT-020, AGENT-003
    #[test]
    fn m2_tools_are_registered_with_their_permission_classes() {
        let tools = super::all();
        let names: Vec<&str> = tools.iter().map(|t| t.name()).collect();
        assert_eq!(
            names,
            [
                "run_decisions",
                "suggest_metadata",
                "redirect_mapping",
                "internal_link_suggestions",
                "fetch_link_metrics",
                "compare_crawls",
                "list_crawls",
                "crawl_overview",
                "query_urls",
                "url_details",
                "list_issues",
                "sql_query",
                "start_crawl",
                "crawl_status",
                "pause_crawl",
                "stop_crawl",
                "resume_crawl",
                "export",
                "list_catalog",
                "url_content",
                "url_screenshot"
            ]
        );
        assert_eq!(
            tools
                .iter()
                .filter(|t| t.class() == ToolClass::Read)
                .count(),
            10
        );
        for t in &tools {
            assert_eq!(t.input_schema()["type"], "object", "{}", t.name());
            assert!(!t.description().is_empty());
        }
    }
}

#[cfg(test)]
mod m4_tests {
    use crate::{ToolClass, ToolContext, ToolError};
    use os_ai::PreviewSwitch;
    use serde_json::json;
    // spec: AGENT-030
    // spec: AGENT-042
    // spec: UI-004 [M4]
    // PLUGIN-N1: Die vier KI-Werkzeuge sind Platzhalter (`available() == false`) und werden in keiner
    // Schalterstellung angeboten; die Werkzeugliste ist in beiden Stellungen dieselbe (17 Werkzeuge wie 1.0.4).
    // Ohne Schalter fehlen KI-Werkzeuge auch dann, wenn sie verfügbar werden (Plan M4 E1, E-2 b).
    #[test]
    fn placeholder_ai_tools_are_offered_in_neither_switch_position() {
        let names = |preview| {
            super::offered(preview)
                .iter()
                .map(|t| t.name().to_string())
                .collect::<Vec<_>>()
        };
        let off = names(PreviewSwitch::OFF);
        let on = names(PreviewSwitch::ON);
        assert_eq!(on, off);
        assert_eq!(on.len(), 17);
        for ai in super::AI_TOOLS {
            let tool = super::all().into_iter().find(|t| t.name() == ai).unwrap();
            assert!(!tool.available(), "{ai}");
            assert!(!on.iter().any(|n| n == ai), "{ai}");
        }
        for tool in super::all() {
            if tool.available() {
                assert!(on.iter().any(|n| n == tool.name()), "{}", tool.name());
            }
        }
        // Die Standardstellung des Schalters prüft `os-model` (`config::ai`); sie ändert sich mit K4-19 (an) und ist
        // für die Werkzeugliste nach PLUGIN-N1 ohne Belang.
    }
    // spec: AI-001
    // spec: AGENT-030
    #[test]
    fn cost_stub_fixture_never_executes_even_with_confirmation() {
        let ctx = ToolContext::new(std::path::PathBuf::from("unused-ai-stub-fixture"));
        let names = [
            "run_decisions",
            "suggest_metadata",
            "redirect_mapping",
            "internal_link_suggestions",
        ];
        for name in names {
            let tool = super::all().into_iter().find(|t| t.name() == name).unwrap();
            assert_eq!(tool.class(), ToolClass::Cost);
            for confirm in [false, true] {
                let result = tool.call(&ctx, json!({"crawl_id":"fixture","confirm":confirm}));
                assert!(
                    matches!(result, Err(ToolError::InvalidArguments(message)) if message.contains("STUB(M4-C02)"))
                );
            }
        }
    }

    /// Ob ein Aufruf nur den Platzhalter-Fehler liefert (`STUB(…)`, Muster der nicht gebauten Werkzeuge).
    fn placeholder_answer(tool: &dyn crate::Tool, ctx: &ToolContext) -> bool {
        let args = json!({"crawl_id": "00000000-0000-0000-0000-000000000000", "confirm": false});
        matches!(tool.call(ctx, args), Err(e) if e.to_string().contains("STUB("))
    }

    // spec: AGENT-042
    // spec: UI-004 [M4]
    // PLUGIN-N1: Kein angebotenes Werkzeug ist ein Platzhalter. Wird ein Werkzeug angeboten, dessen Aufruf nur den
    // Platzhalter-Fehler liefert, wird dieser Test rot; umgekehrt muss jedes als nicht verfügbar markierte Werkzeug
    // wirklich ein Platzhalter sein (sonst gehört `available` eingeschaltet).
    #[test]
    fn no_offered_tool_answers_with_the_placeholder_error() {
        let dir = std::env::temp_dir().join("openspider-plugin-n1-no-crawls");
        let ctx = ToolContext::new(dir);
        for preview in [PreviewSwitch::OFF, PreviewSwitch::ON] {
            for tool in super::offered(preview) {
                if matches!(tool.name(), "start_crawl" | "resume_crawl") {
                    // Nie einen Crawl auslösen; beide sind über ihre eigenen Prozesstests abgedeckt.
                    continue;
                }
                assert!(
                    !placeholder_answer(tool.as_ref(), &ctx),
                    "{} wird angeboten, liefert aber nur den Platzhalter-Fehler",
                    tool.name()
                );
            }
        }
        for tool in super::all().into_iter().filter(|t| !t.available()) {
            assert!(placeholder_answer(tool.as_ref(), &ctx), "{}", tool.name());
        }
    }

    // spec: AI-070 [M4]
    // spec: AI-076 [M4]
    // Plan M4 E1 (E-2 b, M4-V01): Schalter aus → `list_catalog` ohne KI-Tabs/-Exporte/-Reports; Schalter an → vorhanden.
    #[test]
    fn catalog_lists_ai_tabs_and_exports_only_with_the_preview_switch_on() {
        let ctx = ToolContext::new(std::path::PathBuf::from("unused-catalog-fixture"));
        let list = |preview, kind: &str| -> Vec<String> {
            let tool = super::offered(preview)
                .into_iter()
                .find(|t| t.name() == "list_catalog")
                .unwrap();
            let out = tool.call(&ctx, json!({"kind":kind,"limit":500})).unwrap();
            assert!(out.next_cursor.is_none());
            out.untrusted.as_ref().unwrap()["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i.get("name").unwrap_or(i).as_str().unwrap().to_string())
                .collect()
        };
        let ai = |names: &[String]| {
            names
                .iter()
                .filter(|n| {
                    let tab = n.split_once(':').map_or(n.as_str(), |(t, _)| t);
                    os_analyze::compare::is_ai_task_tab(tab)
                })
                .count()
        };
        for kind in ["tabs", "bulk_exports", "reports"] {
            let (off, on) = (
                list(PreviewSwitch::OFF, kind),
                list(PreviewSwitch::ON, kind),
            );
            assert_eq!(ai(&off), 0, "{kind}: {off:?}");
            assert!(ai(&on) > 0, "{kind}");
            assert_eq!(off.len(), on.len() - ai(&on), "{kind}");
        }
        let tabs = list(PreviewSwitch::ON, "tabs");
        assert!(tabs.iter().any(|t| t == "AI Suggestions"));
        assert!(list(PreviewSwitch::ON, "bulk_exports")
            .iter()
            .any(|n| n == "AI Suggestions:Accepted Suggestions"));
    }
}

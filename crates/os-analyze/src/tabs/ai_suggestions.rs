//! Tab „AI Suggestions“ (08 AI-070 … AI-076; M4-V01): eine Zeile je URL mit Vorschlägen, Spalten je Element mit
//! Präfix (`Title Suggestion …`, AI-071; `Meta Description Suggestion …`, AI-072; `H1 Suggestion …`, AI-074;
//! `Alt Text Suggestion …`, AI-073), Filter je Element und je Prüfstatus. Zeilen mit Alt-Text-Vorschlägen sind Bilder;
//! dieselben Spalten und den Filter `AI Alt Text Suggestions` trägt auch der Tab „Images“ ([`image_columns`]).
//!
//! Die Daten stehen in `ai_suggestions` (Zeilenaufbau siehe `os_store::ai::suggestions`): `candidate = 0` ist der
//! Elementeintrag, `candidate ≥ 1` die Kandidaten in Antwortreihenfolge; `Suggestion 1` ist der gewählte bzw. sichtbare
//! Kandidat (`display_order[0]` im Elementeintrag), danach folgen die übrigen in Antwortreihenfolge. Der Tab ist nur mit
//! eingeschaltetem Schalter „KI (Vorschau)“ sichtbar (os-app `commands::ai_preview`).
use std::sync::OnceLock;

use crate::defs::{ColumnDef, ColumnKind, FilterDef, FilterKind, TabDef};

/// Hinweise an den Statuszellen der KI-Tabs (08 AI-020, Nachtrag 28.11.2026, K4-38): Statuswert → Hinweis-ID, keine
/// Texte. Dieselbe Zuordnung gilt für alle Statusspalten des Bereichs (auch „AI Decisions“, M4-D02), außer denen der eigenen
/// Prompts über Seiten ([`PROMPT_STATUS_HINTS`]); die Texte (de, en) stehen in den Katalogen der kanonischen Namen der Oberfläche.
pub const AI_STATUS_HINTS: &[(&str, &str)] = &[
    (
        "Error: Output limit reached",
        "status-hint-output-limit-reached",
    ),
    (
        "Skipped (input unavailable)",
        "status-hint-input-unavailable",
    ),
    (
        "Skipped (image unavailable)",
        "status-hint-image-unavailable",
    ),
];

/// Hinweise der eigenen Prompts über Seiten: Ihnen fehlt immer gespeichertes HTML, denn die gespeicherten KI-Eingaben lesen sie
/// nicht (08 AI-020, Nachtrag 23.12.2026).
pub const PROMPT_STATUS_HINTS: &[(&str, &str)] = &[
    (
        "Error: Output limit reached",
        "status-hint-output-limit-reached",
    ),
    (
        "Skipped (input unavailable)",
        "status-hint-stored-html-missing",
    ),
];

/// Kandidatenspalten je Element (Bereich der Kandidatenzahl 1–5, AI-070).
pub const MAX_CANDIDATES: usize = 5;

/// Element-Kennung in `ai_suggestions.element`, Präfix der Spalten, Basisspalten.
struct ElementColumns {
    id: &'static str,
    /// `Title` bzw. `Meta Description`.
    prefix: &'static str,
    /// Basisspalte mit dem aktuellen Wert.
    base_key: &'static str,
    base: &'static str,
    /// Pixelbreite des aktuellen Werts; `None` ohne Pixelregel (H1, Alt-Text).
    base_px: Option<&'static str>,
    review: &'static str,
    accepted: &'static str,
}

const TITLE: ElementColumns = ElementColumns {
    id: "title",
    prefix: "Title",
    base_key: "Title 1",
    base: "u.title_1",
    base_px: Some("COALESCE(u.title_1_px, 0)"),
    // AI-071 nennt die Spalte `Review Status` ohne Präfix.
    review: "Review Status",
    accepted: "Accepted Title",
};

const META: ElementColumns = ElementColumns {
    id: "meta_description",
    prefix: "Meta Description",
    base_key: "Meta Description 1",
    base: "u.meta_desc_1",
    base_px: Some("COALESCE(u.meta_desc_1_px, 0)"),
    review: "Meta Description Review Status",
    accepted: "Accepted Meta Description",
};

const H1: ElementColumns = ElementColumns {
    id: "h1",
    prefix: "H1",
    base_key: "H1-1",
    base: "u.h1_1",
    base_px: None,
    review: "H1 Review Status",
    accepted: "Accepted H1",
};

const ALT: ElementColumns = ElementColumns {
    id: "alt",
    prefix: "Alt Text",
    base_key: "Alt Text",
    base: "",
    base_px: None,
    review: "Alt Text Review Status",
    accepted: "Accepted Alt Text",
};

/// Filter des Tabs „Images“ (AI-073).
pub const IMAGE_FILTER: &str = "AI Alt Text Suggestions";

/// Alt-Text der maßgeblichen Einbindung mit „(+n)“ bei weiteren betroffenen Texten (`AltSubject` in os-store).
const ALT_SHOWN: &str = "CASE WHEN json_extract(r.value, '$.more') > 0 \
    THEN trim(COALESCE(json_extract(r.value, '$.alt'), '') || ' (+' || json_extract(r.value, '$.more') || ')') \
    ELSE json_extract(r.value, '$.alt') END";

fn record(element: &str, expr: &str) -> String {
    format!(
        "(SELECT {expr} FROM ai_suggestions r WHERE r.url_id = u.id AND r.element = '{element}' AND r.candidate = 0)"
    )
}

/// SQL der Anzeigeposition `slot` (1 …): Position 1 ist `$.order[0]`, danach die übrigen in Antwortreihenfolge.
fn candidate(element: &str, slot: usize, expr: &str) -> String {
    let first = format!(
        "(SELECT json_extract(r.display_order, '$[0]') FROM ai_suggestions r \
         WHERE r.url_id = u.id AND r.element = '{element}' AND r.candidate = 0)"
    );
    if slot == 1 {
        format!(
            "(SELECT {expr} FROM ai_suggestions c WHERE c.url_id = u.id AND c.element = '{element}' \
             AND c.candidate > 0 AND c.candidate = {first})"
        )
    } else {
        format!(
            "(SELECT {expr} FROM ai_suggestions c WHERE c.url_id = u.id AND c.element = '{element}' \
             AND c.candidate > 0 AND c.candidate IS NOT {first} ORDER BY c.candidate LIMIT 1 OFFSET {})",
            slot - 2
        )
    }
}

fn element_columns(e: &ElementColumns, visible: bool) -> Vec<ColumnDef> {
    let p = e.prefix;
    let alt = e.id == ALT.id;
    let base = if alt {
        record(e.id, ALT_SHOWN)
    } else {
        e.base.to_string()
    };
    let mut columns = vec![ColumnDef::dynamic(
        e.base_key,
        &base,
        ColumnKind::Text,
        visible,
    )];
    if let Some(px) = e.base_px {
        columns.push(ColumnDef::dynamic(
            &format!("{p} 1 Pixel Width"),
            px,
            ColumnKind::Int,
            visible,
        ));
    }
    for k in 1..=MAX_CANDIDATES {
        let shown = visible && k <= 3;
        columns.push(ColumnDef::dynamic(
            &format!("{p} Suggestion {k}"),
            &candidate(e.id, k, "c.value"),
            ColumnKind::Text,
            shown,
        ));
        columns.push(ColumnDef::dynamic(
            &format!("{p} Suggestion {k} Length"),
            &candidate(e.id, k, "c.length"),
            ColumnKind::Int,
            shown,
        ));
        if e.base_px.is_some() {
            columns.push(ColumnDef::dynamic(
                &format!("{p} Suggestion {k} Pixel Width"),
                &candidate(e.id, k, "c.pixel_width"),
                ColumnKind::Int,
                shown,
            ));
        }
        // AI-075: Kennzeichnung je Kandidat (gültig/ungültig).
        columns.push(ColumnDef::dynamic(
            &format!("{p} Suggestion {k} Valid"),
            &candidate(e.id, k, "(c.status = 'valid')"),
            ColumnKind::Bool,
            false,
        ));
    }
    if alt {
        // Reihenfolge nach AI-073: hinter den Vorschlägen, vor Status und Prüfung.
        columns.push(ColumnDef::dynamic(
            "Decorative Suggested",
            &record(e.id, "r.decorative"),
            ColumnKind::Bool,
            visible,
        ));
        columns.push(ColumnDef::dynamic(
            "Pages",
            &record(e.id, "json_extract(r.value, '$.pages')"),
            ColumnKind::Int,
            visible,
        ));
    }
    columns.push(ColumnDef {
        status_hints: AI_STATUS_HINTS,
        ..ColumnDef::dynamic(
            &format!("{p} Suggestion Status"),
            &record(e.id, "r.status"),
            ColumnKind::Text,
            visible,
        )
    });
    if alt {
        // AI-020, Nachtrag 22.12.2026: Detailgrund zu `Skipped (image unavailable)`.
        columns.push(ColumnDef::dynamic(
            &format!("{p} Suggestion Status Detail"),
            &record(e.id, "r.status_detail"),
            ColumnKind::Text,
            visible,
        ));
    }
    // AI-071: Status und Kandidat 1 sind bis zum Nachlauf vorläufig.
    columns.push(ColumnDef::dynamic(
        &format!("{p} Suggestion Provisional"),
        &record(e.id, "r.provisional"),
        ColumnKind::Bool,
        false,
    ));
    columns.push(ColumnDef::dynamic(
        &format!("{p} Suggestion Violations"),
        &record(
            e.id,
            "(SELECT group_concat(j.value, '; ') FROM json_each(r.violations_json) j)",
        ),
        ColumnKind::Text,
        visible,
    ));
    columns.push(ColumnDef::dynamic(
        e.review,
        &record(
            e.id,
            "CASE r.review_status WHEN 'accepted' THEN 'Accepted' WHEN 'edited' THEN 'Edited' \
             WHEN 'rejected' THEN 'Rejected' ELSE 'Open' END",
        ),
        ColumnKind::Text,
        visible,
    ));
    columns.push(ColumnDef::dynamic(
        e.accepted,
        &record(e.id, "r.accepted_value"),
        ColumnKind::Text,
        visible,
    ));
    columns
}

fn keys(columns: &[ColumnDef]) -> Vec<&'static str> {
    columns.iter().map(|c| c.key).collect()
}

/// Standardspalten der Elementfilter `Titles`, `Meta Descriptions`, `H1`, `Alt Text` (einmal je Prozess festgehalten).
fn default_columns() -> &'static [Vec<&'static str>; 4] {
    static COLUMNS: OnceLock<[Vec<&'static str>; 4]> = OnceLock::new();
    COLUMNS.get_or_init(|| {
        let pick = |e: &ElementColumns| {
            let mut v = vec!["Address"];
            v.extend(
                keys(&element_columns(e, true))
                    .into_iter()
                    .filter(|k| !k.ends_with(" Valid") && !k.ends_with(" Provisional")),
            );
            v.retain(|k| {
                // Nur Kandidaten 1–3 in der Standardansicht.
                !(k.contains("Suggestion 4") || k.contains("Suggestion 5"))
            });
            v
        };
        [pick(&TITLE), pick(&META), pick(&H1), pick(&ALT)]
    })
}

fn exists(predicate: &str) -> &'static str {
    crate::defs::intern(&format!(
        "EXISTS (SELECT 1 FROM ai_suggestions s WHERE s.url_id = u.id AND s.candidate = 0 AND {predicate})"
    ))
}

fn filter(id: &'static str, predicate: &'static str) -> FilterDef {
    FilterDef {
        predicate,
        ..FilterDef::placeholder(id, FilterKind::Live, &[])
    }
}

/// Element-Filter eines Vorschlagstyps: mit Auswertung nur, wenn die zugehörige Vorschlagsaufgabe in Release 1.1 Funktion
/// hat (`os_model::config::task_offered`; 05 UI-004, Nachtrag K4-106, K4-106-N2). Sonst ist er ein Platzhalter
/// (Prädikat `0`) und wird nicht angeboten (`tabs::without_ai_placeholders`); registriert bleibt er.
fn element_filter(
    id: &'static str,
    element: &str,
    task: &str,
    columns: &'static [&'static str],
) -> FilterDef {
    if os_model::config::task_offered(task) {
        FilterDef {
            default_columns: columns,
            ..filter(id, exists(&format!("s.element = '{element}'")))
        }
    } else {
        FilterDef::placeholder(id, FilterKind::Live, &[])
    }
}

/// Definition des Tabs „AI Suggestions“.
pub fn tab() -> TabDef {
    let mut tab = super::stub_tab("AI Suggestions");
    // Fremde Bilder nur, wenn ein Lauf mit „Externe Bilder einbeziehen“ sie aufgenommen hat (AI-026).
    tab.population = "EXISTS (SELECT 1 FROM ai_suggestions s WHERE s.url_id = u.id \
         AND s.candidate = 0 AND s.element IN ('title', 'meta_description', 'h1', 'alt'))";
    let mut columns = tab.columns;
    columns.extend(element_columns(&TITLE, true));
    columns.extend(element_columns(&META, true));
    // Auch H1 und Alt-Text sichtbar: Die Tabelle der App zeigt je Tab dieselben Spalten, nicht die Standardspalten des Filters.
    columns.extend(element_columns(&H1, true));
    columns.extend(element_columns(&ALT, true));
    tab.columns = columns;
    let [title_cols, meta_cols, h1_cols, alt_cols] = default_columns();
    let real = "s.element IN ('title', 'meta_description', 'h1', 'alt')";
    let mut titles = filter("Titles", exists("s.element = 'title'"));
    titles.default_columns = title_cols.as_slice();
    let mut metas = filter(
        "Meta Descriptions",
        exists("s.element = 'meta_description'"),
    );
    metas.default_columns = meta_cols.as_slice();
    tab.filters = vec![
        FilterDef::placeholder("All", FilterKind::Live, &[]),
        titles,
        metas,
        element_filter("H1", "h1", "suggest-h1", h1_cols),
        element_filter("Alt Text", "alt", "suggest-alt", alt_cols),
        filter(
            "No Valid Suggestion",
            exists(&format!("{real} AND s.status = 'No valid suggestion'")),
        ),
        filter(
            "Accepted",
            exists(&format!("{real} AND s.review_status IN ('accepted', 'edited')")),
        ),
        filter(
            "Open",
            exists(&format!(
                "{real} AND s.status IN ('Valid', 'No valid suggestion') \
                 AND s.review_status NOT IN ('accepted', 'edited', 'rejected')"
            )),
        ),
        filter(
            "Rejected",
            exists(&format!("{real} AND s.review_status = 'rejected'")),
        ),
        // AI-020: `Error: …`, `Quota exceeded`, `Budget exceeded`; `Skipped (…)` und `Refusal` zählen nicht dazu.
        filter(
            "Errors",
            exists(&format!(
                "{real} AND (s.status LIKE 'Error: %' OR s.status IN ('Quota exceeded', 'Budget exceeded'))"
            )),
        ),
    ];
    tab
}

/// Zeigt der Tab „Images“ die Alt-Text-Vorschläge? Nur, wenn das Profil sie einschaltet oder die Crawl-Datei welche hat;
/// sonst bleiben seine Spalten und Exporte unverändert.
pub fn alt_active(cfg: &os_model::CrawlConfig, file: Option<&os_store::CrawlFile>) -> bool {
    (cfg.ai.enabled && cfg.ai.suggestions.alt) || file.is_some_and(has_alt)
}

/// Enthält die Crawl-Datei Alt-Text-Vorschläge?
pub fn has_alt(file: &os_store::CrawlFile) -> bool {
    file.conn()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM ai_suggestions WHERE element = 'alt' AND candidate = 0)",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false)
}

/// Spalten der Alt-Text-Vorschläge im Tab „Images“ (AI-073; gemeldet über `ai_decisions::image_column_source`).
/// Sichtbar (`visible`), sobald die Crawl-Datei Vorschläge enthält; sonst nur einblendbar.
pub fn image_columns(visible: bool) -> Vec<ColumnDef> {
    element_columns(&ALT, visible)
}

/// Filter der Alt-Text-Vorschläge im Tab „Images“.
pub fn image_filter() -> FilterDef {
    let [_, _, _, alt_cols] = default_columns();
    element_filter(IMAGE_FILTER, "alt", "suggest-alt", alt_cols)
}

/// Spalten- bzw. Filterausdruck der Vorschläge (Schalter „KI“ aus: `ai_decisions::strip_ai_columns`).
pub fn is_suggestion_sql(sql: &str) -> bool {
    sql.contains("FROM ai_suggestions ")
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-070 [M4]
    // spec: AI-071 [M4]
    // spec: AI-072 [M4]
    // spec: UI-004 [M4]
    #[test]
    fn tab_carries_the_spec_columns_and_filters() {
        let tab = tab();
        let keys: Vec<&str> = tab.columns.iter().map(|c| c.key).collect();
        for k in [
            "Address",
            "Title 1",
            "Title 1 Pixel Width",
            "Title Suggestion 1",
            "Title Suggestion 1 Length",
            "Title Suggestion 1 Pixel Width",
            "Title Suggestion 5",
            "Title Suggestion Status",
            "Title Suggestion Violations",
            "Review Status",
            "Accepted Title",
            "Meta Description 1",
            "Meta Description 1 Pixel Width",
            "Meta Description Suggestion 1",
            "Meta Description Suggestion Status",
            "Meta Description Suggestion Violations",
            "Accepted Meta Description",
        ] {
            assert!(keys.contains(&k), "Spalte {k} fehlt");
        }
        let unique: std::collections::BTreeSet<&str> = keys.iter().copied().collect();
        assert_eq!(unique.len(), keys.len(), "doppelte Spalte");
        let filters: Vec<&str> = tab.filters.iter().map(|f| f.id).collect();
        assert_eq!(
            filters,
            [
                "All",
                "Titles",
                "Meta Descriptions",
                "H1",
                "Alt Text",
                "No Valid Suggestion",
                "Accepted",
                "Open",
                "Rejected",
                "Errors"
            ]
        );
        // Seit 1.2 sind auch H1 (AI-074) und Alt Text (AI-073) gebaut (bis 1.1 Platzhalter, K4-106-N2).
        let stubs: Vec<&str> = tab
            .filters
            .iter()
            .filter(|f| f.is_stub())
            .map(|f| f.id)
            .collect();
        assert!(stubs.is_empty(), "{stubs:?}");
        let titles = tab.filters.iter().find(|f| f.id == "Titles").unwrap();
        assert!(titles.default_columns.contains(&"Title Suggestion 1"));
        assert!(!titles
            .default_columns
            .contains(&"Meta Description Suggestion 1"));
    }

    // spec: AI-073
    // spec: AI-074
    // Vorschläge für H1 und Alt-Text stehen ohne weitere Einstellung in der Tabelle des Tabs.
    #[test]
    fn h1_and_alt_columns_are_visible_by_default() {
        let tab = tab();
        for key in [
            "H1 Suggestion 1",
            "H1 Review Status",
            "Alt Text",
            "Alt Text Suggestion 1",
            "Decorative Suggested",
            "Alt Text Review Status",
        ] {
            let column = tab.columns.iter().find(|c| c.key == key).unwrap();
            assert!(column.default_visible, "{key}");
        }
    }

    // spec: AI-020 [M4]
    // Nachtrag 28.11.2026 (K4-38): Die Spaltenangaben des Tabs tragen an den Statusspalten die Zuordnung Statuswert →
    // Hinweis-ID (`Error: Output limit reached`, `Skipped (input unavailable)`); `Valid` und die übrigen Spalten keine.
    #[test]
    fn status_columns_carry_the_hint_ids() {
        let tab = tab();
        for c in &tab.columns {
            let status = [
                "Title Suggestion Status",
                "Meta Description Suggestion Status",
                "H1 Suggestion Status",
                "Alt Text Suggestion Status",
            ]
            .contains(&c.key);
            if status {
                let hints: std::collections::BTreeMap<&str, &str> =
                    c.status_hints.iter().copied().collect();
                assert_eq!(
                    hints.get("Error: Output limit reached"),
                    Some(&"status-hint-output-limit-reached")
                );
                assert_eq!(
                    hints.get("Skipped (input unavailable)"),
                    Some(&"status-hint-input-unavailable")
                );
                assert_eq!(hints.get("Valid"), None);
            } else {
                assert!(
                    c.status_hints.is_empty(),
                    "Spalte {} ohne Statushinweise",
                    c.key
                );
            }
        }
    }
}

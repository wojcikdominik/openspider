//! Angaben einer Seite für eigene KI-Prompts (04 INTEG-163), gelesen aus der Crawl-Datei. Es wird keine Seite neu abgerufen.
//!
//! Seitentext und HTML kommen nur aus gespeichertem HTML (INTEG-162, INTEG-190), im Rendering-Modus nur aus dem gerenderten: Das
//! rohe HTML enthielte dort nicht, was die Seite zeigt. Die gekürzten KI-Eingaben aus 08 AI-032 zählen hier nicht.
use std::path::Path;

use os_model::ai::prompts::{
    extractor_names, PromptNeeds, PromptPage, PromptPageReader, UrlDetail,
};
use os_model::{CrawlConfig, RenderingMode, UrlId};
use os_parse::ParseConfig;
use os_store::{queries, CrawlFile, OpenMode, StoreError};

/// Spalten in der Reihenfolge von [`UrlDetail::ALL`].
const PAGE_SQL: &str =
    "SELECT address, title_1, title_2, meta_desc_1, meta_desc_2, h1_1, h1_2, h2_1, h2_2, \
     CAST(word_count AS TEXT) FROM urls \
     WHERE id = ?1 AND is_internal = 1 AND content_class = 'HTML' AND status_code = 200";
const EXTRACTION_SQL: &str = "SELECT value FROM custom_extraction_values \
     WHERE url_id = ?1 AND def_index = ?2 AND error IS NULL ORDER BY number";

/// Liest die Seiten `ids`; Kennungen außerhalb des Geltungsbereichs fehlen im Ergebnis.
pub fn load(
    path: &Path,
    cfg: &CrawlConfig,
    needs: &PromptNeeds,
    ids: &[i64],
) -> Result<Vec<PromptPage>, StoreError> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
    let pcfg = ParseConfig::from_crawl_config(cfg);
    let rendering = cfg.rendering.mode == RenderingMode::JavaScript;
    let names = extractor_names(cfg);
    let extractors: Vec<(&String, i64)> = needs
        .extractors
        .iter()
        .filter_map(|n| {
            let index = names.iter().position(|name| name == n)?;
            Some((n, i64::try_from(index).ok()?))
        })
        .collect();
    let mut pages = file.conn().prepare(PAGE_SQL)?;
    let mut values = file.conn().prepare(EXTRACTION_SQL)?;
    let mut out = Vec::with_capacity(ids.len());
    for &url_id in ids {
        let mut rows = pages.query([url_id])?;
        let Some(row) = rows.next()? else {
            continue;
        };
        let mut page = PromptPage {
            url_id,
            ..PromptPage::default()
        };
        for (i, detail) in UrlDetail::ALL.into_iter().enumerate() {
            if let Some(value) = row.get::<_, Option<String>>(i)? {
                page.details.insert(detail, value);
            }
        }
        if needs.page_text || needs.html {
            let id = UrlId(url_id);
            let stored = if rendering {
                queries::stored_rendered_html(&file, id)?
            } else {
                queries::stored_html(&file, id)?
            };
            if let Some(stored) = stored {
                let content_type = stored
                    .charset
                    .as_deref()
                    .map(|c| format!("text/html; charset={c}"));
                let (html, _) =
                    os_parse::charset::decode(&stored.bytes, content_type.as_deref(), &[]);
                if needs.page_text {
                    let doc = os_parse::dom::Document::parse(&html);
                    page.page_text = Some(os_parse::content::area_text(&doc, &pcfg.content_area));
                }
                if needs.html {
                    page.html = Some(html);
                }
            }
        }
        for (name, index) in &extractors {
            let found = values
                .query_map([url_id, *index], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            page.extractions.insert((*name).clone(), found.join("\n"));
        }
        out.push(page);
    }
    Ok(out)
}

/// [`load`] als Leser für den Lauf in `os-ai`.
pub fn reader() -> PromptPageReader {
    std::sync::Arc::new(
        |path: &Path, cfg: &CrawlConfig, needs: &PromptNeeds, ids: &[i64]| {
            load(path, cfg, needs, ids).map_err(|e| e.to_string())
        },
    )
}

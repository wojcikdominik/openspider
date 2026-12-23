//! `ai.suggestImplementation` (08 AI-078, M4-V02): „Umsetzung prüfen gegen…“ – übernommene Vorschläge eines früheren
//! Crawls gegen die Werte des geöffneten Crawls. Liest nur, kein Request; eine ältere Crawl-Datei wird wie im Vergleich
//! als Kopie migriert, das Original bleibt unverändert.
use os_ai::tasks::suggest::recrawl::compare;
use os_analyze::compare::CrawlSide;

use super::*;
use crate::commands::compare::{compare_error, remove_copies, resolve};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImplementationArgs {
    /// Früherer Crawl: Kennung aus der Crawl-Verwaltung oder Pfad.
    previous: String,
}

pub(super) fn suggest_implementation<'a>(
    app: &'a App,
    ctx: CallCtx,
    args: Value,
) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let s = session(app, &ctx)?;
        let a: ImplementationArgs = parse_args(args)?;
        let previous = resolve(app, &a.previous, "previous").await?;
        let work = app.config().paths.cache.join("compare");
        let current = s.path.clone();
        let rows = tokio::task::spawn_blocking(move || -> Result<_, CmdError> {
            std::fs::create_dir_all(&work).map_err(|source| {
                store_error(&os_store::StoreError::Io {
                    path: work.clone(),
                    source,
                })
            })?;
            let before = CrawlSide::open(&previous, &work).map_err(compare_error)?;
            let copies: Vec<_> = before.migrated.iter().cloned().collect();
            let rows = CrawlSide::open(&current, &work)
                .map_err(compare_error)
                .and_then(|now| {
                    compare(before.file.conn(), now.file.conn()).map_err(|e| store_error(&e))
                });
            drop(before);
            remove_copies(&copies);
            rows
        })
        .await
        .map_err(|e| internal("ai suggest implementation", e.to_string()))??;
        Ok(json!({
            "rows": rows.iter().map(|r| json!({
                "address": r.address,
                "element": r.element.id(),
                "accepted": r.accepted,
                "current": r.current,
                "status": r.status.as_str(),
            })).collect::<Vec<_>>(),
        }))
    })
}

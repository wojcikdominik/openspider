//! „Fehler erneut prüfen“ (CRAWL-131 und UI-114, Nachtrag 27.12.2026): Vorschau der Anzahl und Lauf. Die Auswahl trifft
//! `os_store::queries::error_recheck`, abgerufen wird über denselben Weg wie `crawl.recrawl`.
use futures_util::future::BoxFuture;
use os_analyze::analysis::CancelToken;
use os_store::queries::error_recheck::{self, ErrorGroups, RecheckPlan};

use super::crawl::{ensure_selection_crawl, existing_urls, recrawl_batch};
use crate::{
    dto::*,
    ops::ProgressSink,
    registry::{CmdResult, CommandMeta, Registry},
    runtime::{
        error::{parse_args, to_json},
        sessions::SessionInfo,
    },
    session::{self, control, protection::Continuation, SessionService},
    App, CallCtx, CmdError,
};

/// URLs je Abschnitt zwischen zwei Prüfungen auf Abbruch, wie bei `crawl.recrawl`.
const BATCH: usize = 100;

fn groups(a: &ErrorRecheckArgs) -> ErrorGroups {
    ErrorGroups {
        client: a.client_errors,
        server: a.server_errors,
        no_response: a.no_response,
    }
}

/// Dieselben Voraussetzungen wie „Neu crawlen“, bevor etwas geändert wird.
async fn admit(
    app: &App,
    ctx: &CallCtx,
    a: &ErrorRecheckArgs,
) -> Result<(SessionInfo, Continuation), CmdError> {
    let s = session::current(app, &ctx.window)?;
    ensure_selection_crawl(Some(&a.crawl_id), &s.key.0)?;
    control::ensure_idle(app, &s).await?;
    let continuation = session::protection::continuation(app, &s).await?;
    Ok((s, continuation))
}

fn preview<'a>(app: &'a App, ctx: CallCtx, args: serde_json::Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: ErrorRecheckArgs = parse_args(args)?;
        let (s, _) = admit(app, &ctx, &a).await?;
        let value = app
            .read_pool()
            .run(s.key, move |f, _| {
                let n = error_recheck::counts(f.conn())?;
                let chosen = [
                    (a.client_errors, n.client),
                    (a.server_errors, n.server),
                    (a.no_response, n.no_response),
                ]
                .into_iter()
                .filter(|(on, _)| *on)
                .map(|(_, n)| n)
                .sum();
                Ok(ErrorRecheckPreview {
                    client_errors: n.client,
                    server_errors: n.server,
                    no_response: n.no_response,
                    // Ohne verlinkende Seiten steht die Zahl schon fest; die Links bleiben ungelesen.
                    urls: if a.linking_pages == LinkingPages::None {
                        chosen
                    } else {
                        error_recheck::plan(f.conn(), groups(&a), a.linking_pages.max())?.urls()
                    },
                })
            })
            .await?;
        to_json(&value)
    })
}

fn recheck<'a>(app: &'a App, ctx: CallCtx, args: serde_json::Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: ErrorRecheckArgs = parse_args(args)?;
        let (s, continuation) = admit(app, &ctx, &a).await?;
        let app = app.clone();
        let ops = app.ops().clone();
        to_json(
            &ops.spawn("op-error-recheck", true, move |cancel, progress| {
                Box::pin(async move {
                    let svc = app.ext::<SessionService>();
                    let _guard = svc.mutation.lock().await;
                    control::ensure_idle(&app, &s).await?;
                    let plan = app
                        .read_pool()
                        .run(s.key.clone(), move |f, _| {
                            error_recheck::plan(f.conn(), groups(&a), a.linking_pages.max())
                        })
                        .await?;
                    let result = run(&app, &s, continuation, plan, &cancel, &progress).await;
                    // Auch nach einem Fehler: bereits ersetzte Daten gelten und müssen sichtbar werden.
                    session::feed::invalidate(&app, &s.key);
                    to_json(&result?)
                })
            }),
        )
    })
}

/// Ruft erst die Fehlerseiten, dann die verlinkenden Seiten ab. Nach einem Abbruch endet der laufende Abschnitt noch;
/// die Zusammenfassung zählt dann nur die abgerufenen Fehlerseiten.
async fn run(
    app: &App,
    s: &SessionInfo,
    continuation: Continuation,
    plan: RecheckPlan,
    cancel: &CancelToken,
    progress: &ProgressSink,
) -> Result<ErrorRecheckResult, CmdError> {
    let total = plan.urls();
    let mut done = 0u64;
    progress.report(0, Some(total));
    let urls: Vec<os_model::UrlId> = plan
        .errors
        .iter()
        .map(|e| e.id)
        .chain(plan.linking.iter().copied())
        .collect();
    for batch in urls.chunks(BATCH) {
        if cancel.is_cancelled() {
            break;
        }
        let existing = match existing_urls(app, s, batch.to_vec()).await {
            Err(e) if e.code == ErrorCode::Cancelled => break,
            other => other?,
        };
        recrawl_batch(app, s, continuation, &existing).await?;
        done += batch.len() as u64;
        progress.report(done, Some(total));
    }
    let planned = plan.errors.len();
    let mut checked = plan.errors;
    checked.truncate(usize::try_from(done).unwrap_or(usize::MAX));
    let n = checked.len() as u64;
    let incomplete_links = checked.iter().filter(|e| e.incomplete).count() as u64;
    // Eigene Marke: Nach einem Abbruch wäre die der Operation schon gesetzt.
    let outcome = app
        .read_pool()
        .run_with(s.key.clone(), CancelToken::new(), move |f, _| {
            error_recheck::outcome(f.conn(), &checked)
        })
        .await?;
    Ok(ErrorRecheckResult {
        checked: n,
        fixed: outcome.fixed,
        unlinked: outcome.unlinked,
        failing: outcome.failing,
        incomplete_links,
        unchecked: planned as u64 - n,
        cancelled: done < total,
    })
}

pub fn register(r: &mut Registry) {
    r.register(
        CommandMeta {
            name: "crawl.errorRecheckPreview",
            args: "ErrorRecheckArgs",
            ret: "ErrorRecheckPreview",
            long_running: false,
        },
        preview,
    );
    r.register(
        CommandMeta {
            name: "crawl.errorRecheck",
            args: "ErrorRecheckArgs",
            ret: "ErrorRecheckResult",
            long_running: true,
        },
        recheck,
    );
}

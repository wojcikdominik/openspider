//! `evnxt.*`: Konto verbinden, „An die Cloud senden“, Verlauf, Einwilligung, Cloud-Crawl (12-evnxt.md, EV-04).
//!
//! Kein Befehl wartet auf eine Übertragung: `evnxt.send` und `evnxt.resume` starten sie im Hintergrund, Fortschritt und Ende
//! stehen in `Tick.evnxt`. Keine Antwort enthält den Schlüssel.
use futures_util::future::BoxFuture;
use serde_json::Value;

use crate::dto::*;
use crate::evnxt::{cloud_crawl, crawl_file, crawl_id, service};
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{parse_args, to_json};
use crate::runtime::{App, CallCtx};

fn status<'a>(app: &'a App, _: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move { to_json(&service(app).status()) })
}

fn connect<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move { to_json(&service(app).connect(connect_args(args)?).await?) })
}

/// Ohne `parse_args`: Dessen Fehlertext zitiert den Wert, und der ist hier der Schlüssel.
fn connect_args(args: Value) -> Result<EvnxtConnectArgs, CmdError> {
    serde_json::from_value(args)
        .map_err(|_| CmdError::invalid_input("err-evnxt-key-required", "key"))
}

fn disconnect<'a>(app: &'a App, _: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        service(app).disconnect().await?;
        Ok(Value::Null)
    })
}

fn refresh<'a>(app: &'a App, _: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let service = service(app);
        service.refresh().await?;
        to_json(&service.status())
    })
}

/// Öffnet evnxt im Browser (Website anlegen, Kontingent). Die Adresse ist fest; die Oberfläche gibt keine vor.
fn open_service<'a>(app: &'a App, _: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move { open(app, service(app).service_base()?.to_string()) })
}

fn open_report<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: EvnxtReportArgs = parse_args(args)?;
        let previous = a.previous.unwrap_or(false);
        let address = service(app)
            .report(crawl_id(&a.crawl_id)?, a.website_id, previous)
            .await?;
        open(app, address)
    })
}

fn open(app: &App, address: String) -> CmdResult {
    app.desktop_actions()
        .ok_or_else(|| CmdError::new(ErrorCode::Unsupported, "err-desktop-actions-unavailable"))?
        .open_urls(&[address])?;
    Ok(Value::Null)
}

fn consent_status<'a>(app: &'a App, _: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move { to_json(&service(app).consent_status().await?) })
}

fn consent_grant<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        service(app).consent_grant(parse_args(args)?).await?;
        Ok(Value::Null)
    })
}

fn consent_withdraw<'a>(app: &'a App, _: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        service(app).consent_withdraw().await?;
        Ok(Value::Null)
    })
}

fn prepare<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: EvnxtCrawlArgs = parse_args(args)?;
        let (id, file) = crawl_file(app, &a.crawl_id).await?;
        to_json(&service(app).prepare(id, file).await?)
    })
}

fn send<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: EvnxtSendArgs = parse_args(args)?;
        let (id, file) = crawl_file(app, &a.crawl_id).await?;
        to_json(&service(app).send(a, id, file).await?)
    })
}

fn resume<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: EvnxtResumeArgs = parse_args(args)?;
        let id = crawl_id(&a.crawl_id)?;
        // Ohne Original lässt sich nur die vorhandene Kopie fortsetzen.
        let file = crate::commands::crawls::path_of(app, id).await.ok();
        to_json(&service(app).resume(a, id, file).await?)
    })
}

fn cancel<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: EvnxtCrawlArgs = parse_args(args)?;
        service(app).cancel(&crawl_id(&a.crawl_id)?);
        Ok(Value::Null)
    })
}

fn retry_now<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: EvnxtCrawlArgs = parse_args(args)?;
        service(app).retry_now(&crawl_id(&a.crawl_id)?)?;
        Ok(Value::Null)
    })
}

fn answer<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: EvnxtAnswerArgs = parse_args(args)?;
        service(app).answer(&crawl_id(&a.crawl_id)?, a.send)?;
        Ok(Value::Null)
    })
}

fn discard<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let a: EvnxtDiscardArgs = parse_args(args)?;
        let id = crawl_id(&a.crawl_id)?;
        to_json(&service(app).discard(id, a.website_id).await?)
    })
}

fn uploads<'a>(app: &'a App, _: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move { to_json(&service(app).uploads().await?) })
}

fn sends<'a>(app: &'a App, _: CallCtx, _: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move { to_json(&service(app).sends()) })
}

fn cloud_crawl_preview<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move { to_json(&cloud_crawl::preview(app, ctx, parse_args(args)?).await?) })
}

/// Trägt die Commands dieser Domäne in die Registry ein.
pub fn register(r: &mut Registry) {
    for (name, args, ret, handler) in [
        ("evnxt.status", "void", "EvnxtStatus", status as Handler),
        ("evnxt.connect", "EvnxtConnectArgs", "EvnxtStatus", connect),
        ("evnxt.disconnect", "void", "void", disconnect),
        ("evnxt.refresh", "void", "EvnxtStatus", refresh),
        ("evnxt.openService", "void", "void", open_service),
        (
            "evnxt.consentStatus",
            "void",
            "EvnxtConsentStatus",
            consent_status,
        ),
        (
            "evnxt.consentGrant",
            "EvnxtConsentArgs",
            "void",
            consent_grant,
        ),
        ("evnxt.consentWithdraw", "void", "void", consent_withdraw),
        (
            "evnxt.prepare",
            "EvnxtCrawlArgs",
            "EvnxtSendPreview",
            prepare,
        ),
        ("evnxt.send", "EvnxtSendArgs", "EvnxtSendDto", send),
        ("evnxt.resume", "EvnxtResumeArgs", "EvnxtSendDto", resume),
        ("evnxt.cancel", "EvnxtCrawlArgs", "void", cancel),
        ("evnxt.retryNow", "EvnxtCrawlArgs", "void", retry_now),
        ("evnxt.answer", "EvnxtAnswerArgs", "void", answer),
        (
            "evnxt.discard",
            "EvnxtDiscardArgs",
            "EvnxtDiscardResult",
            discard,
        ),
        ("evnxt.sends", "void", "EvnxtSendDto[]", sends),
        ("evnxt.uploads", "void", "EvnxtUploadDto[]", uploads),
        ("evnxt.openReport", "EvnxtReportArgs", "void", open_report),
        (
            "evnxt.cloudCrawlPreview",
            "EvnxtCloudCrawlArgs",
            "EvnxtCloudCrawlPreview",
            cloud_crawl_preview,
        ),
    ] {
        r.register(
            CommandMeta {
                name,
                args,
                ret,
                long_running: false,
            },
            handler,
        );
    }
}

//! `crawl.hostAction`: „Jetzt prüfen“, „Fortsetzen“ und „Host aufgeben“ für einen nicht antwortenden Host (CRAWL-149).

use futures_util::future::BoxFuture;
use os_engine::host_pause::HostAction;

use crate::{
    dto::*,
    registry::{CmdResult, CommandMeta, Registry},
    runtime::error::{parse_args, to_json},
    session, App, CallCtx, CmdError,
};

fn host_action<'a>(
    app: &'a App,
    ctx: CallCtx,
    args: serde_json::Value,
) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: HostActionArgs = parse_args(args)?;
        let s = session::current(app, &ctx.window)?;
        session::writable(&s)?;
        let action = match args.action {
            HostActionDto::Check => HostAction::Check,
            HostActionDto::Resume => HostAction::Resume,
            HostActionDto::GiveUp => HostAction::GiveUp,
        };
        let sent = s.engine.as_ref().is_some_and(|engine| {
            let handle = engine.handle.lock().unwrap_or_else(|p| p.into_inner());
            handle
                .as_ref()
                .map(|h| h.host_action(&args.host, action))
                .is_some()
        });
        if !sent {
            return Err(CmdError::new(
                ErrorCode::InvalidInput,
                "err-crawl-not-running",
            ));
        }
        to_json(&())
    })
}

pub fn register(r: &mut Registry) {
    r.register(
        CommandMeta {
            name: "crawl.hostAction",
            args: "HostActionArgs",
            ret: "void",
            long_running: false,
        },
        host_action,
    );
}

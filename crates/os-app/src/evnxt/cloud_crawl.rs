//! „Cloud-Crawl“ (CLOUD-018): ein Crawl auf diesem Rechner, der alles speichert, was die Auswertung in der Cloud braucht.
//!
//! Die Einstellungen gelten nur für diesen Crawl. Weil ein neuer Crawl sonst die Konfiguration der geöffneten Sitzung
//! übernimmt, merkt sich die App je Cloud-Crawl die vorherigen Werte und nimmt sie beim nächsten Start ohne die Auswahl zurück.
use std::collections::HashMap;
use std::sync::Mutex;

use os_model::{CrawlConfig, RobotsMode};
use serde_json::{json, Value};

use crate::dto::{
    CrawlRef, CrawlStartArgs, EvnxtCloudCrawlArgs, EvnxtCloudCrawlPreview, EvnxtSettingChange,
    StartScope, StartSource,
};
use crate::pool::CrawlKey;
use crate::runtime::error::store_error;
use crate::session::control;
use crate::{App, CallCtx, CmdError};

/// Wiederholungen bei 5xx, die ein Cloud-Crawl mindestens macht.
const MIN_RETRIES_5XX: u32 = 2;

/// Konfiguration vor der Auswahl „Cloud-Crawl“, je Crawl dieser Sitzung.
#[derive(Default)]
struct Originals(Mutex<HashMap<CrawlKey, CrawlConfig>>);

fn flags(config: &mut CrawlConfig) -> [(&'static str, &mut bool); 6] {
    [
        ("extraction.store_html", &mut config.extraction.store_html),
        (
            "extraction.http_headers",
            &mut config.extraction.http_headers,
        ),
        ("sitemaps.crawl_linked", &mut config.sitemaps.crawl_linked),
        (
            "sitemaps.auto_discover_robots",
            &mut config.sitemaps.auto_discover_robots,
        ),
        (
            "robots.show_blocked_internal",
            &mut config.robots.show_blocked_internal,
        ),
        (
            "advanced.always_follow_redirects",
            &mut config.advanced.always_follow_redirects,
        ),
    ]
}

/// Setzt die Einstellungen und nennt die, die dadurch abweichen.
pub fn apply(config: &mut CrawlConfig) -> Vec<EvnxtSettingChange> {
    let mut changes = Vec::new();
    let mut note = |path: &str, from: Value, to: Value| {
        changes.push(EvnxtSettingChange {
            path: path.into(),
            from,
            to,
        });
    };
    for (path, flag) in flags(config) {
        if !*flag {
            *flag = true;
            note(path, json!(false), json!(true));
        }
    }
    let retries = &mut config.http.retries_5xx;
    if *retries < MIN_RETRIES_5XX {
        note("http.retries_5xx", json!(*retries), json!(MIN_RETRIES_5XX));
        *retries = MIN_RETRIES_5XX;
    }
    changes
}

/// Nimmt [`apply`] zurück. Werte, die der Nutzer seither selbst geändert hat, bleiben.
fn restore(config: &mut CrawlConfig, original: &CrawlConfig) {
    let mut original = original.clone();
    for ((_, flag), (_, before)) in flags(config).into_iter().zip(flags(&mut original)) {
        *flag = *flag && *before;
    }
    if config.http.retries_5xx == MIN_RETRIES_5XX {
        config.http.retries_5xx = original.http.retries_5xx.min(MIN_RETRIES_5XX);
    }
}

/// Eingebettete Konfiguration und Start-URL eines gespeicherten Crawls, ohne die Datei zu ändern.
async fn stored(app: &App, crawl_id: &str) -> Result<(CrawlConfig, Option<String>), CmdError> {
    let (_, path) = super::crawl_file(app, crawl_id).await?;
    super::blocking(move || {
        let config = os_store::registry::evnxt::crawl_config(&path).map_err(|e| store_error(&e))?;
        let start = os_store::registry::read_listing(&path)
            .map_err(|e| store_error(&e))?
            .meta
            .start_url
            .as_deref()
            .map(os_url::redact::without_userinfo);
        Ok((config, start))
    })
    .await
}

/// Die Konfiguration, mit der das Fenster einen neuen Crawl startet.
async fn base(
    app: &App,
    ctx: &CallCtx,
    profile: Option<String>,
    from_crawl: Option<&str>,
) -> Result<(CrawlConfig, Option<String>), CmdError> {
    if let Some(id) = from_crawl {
        return stored(app, id).await;
    }
    let from_session = profile.is_none();
    let mut config = control::config(app, ctx, profile).await?;
    if let Some(session) = app.sessions().current(&ctx.window).filter(|_| from_session) {
        let originals = app.ext::<Originals>();
        let originals = originals.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(original) = originals.get(&session.key) {
            restore(&mut config, original);
        }
    }
    Ok((config, None))
}

/// `crawl.start`, auch ohne die Auswahl „Cloud-Crawl“.
pub async fn start(app: &App, ctx: CallCtx, args: CrawlStartArgs) -> Result<CrawlRef, CmdError> {
    let CrawlStartArgs {
        request,
        cloud_crawl,
        config_from_crawl,
    } = args;
    let cloud = cloud_crawl == Some(true);
    if cloud && !matches!(request.source, StartSource::Spider { .. }) {
        return Err(CmdError::invalid_input(
            "err-evnxt-cloud-crawl-mode",
            "cloudCrawl",
        ));
    }
    let (config, _) = base(
        app,
        &ctx,
        request.profile.clone(),
        config_from_crawl.as_deref(),
    )
    .await?;
    let original = cloud.then(|| config.clone());
    let started = control::start_with_config(app, ctx, request, config, |config| {
        if cloud {
            apply(config);
        }
    })
    .await?;
    if let Some(original) = original {
        app.ext::<Originals>()
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(CrawlKey(started.crawl_id.clone()), original);
    }
    Ok(started)
}

/// Was „Cloud-Crawl“ ändern würde; startet nichts.
pub async fn preview(
    app: &App,
    ctx: CallCtx,
    args: EvnxtCloudCrawlArgs,
) -> Result<EvnxtCloudCrawlPreview, CmdError> {
    let (mut config, start_url) =
        base(app, &ctx, args.profile, args.config_from_crawl.as_deref()).await?;
    let scope = if config.scope.all_subdomains {
        StartScope::Subdomains
    } else if config.scope.crawl_outside_start_folder {
        StartScope::Domain
    } else {
        StartScope::Folder
    };
    Ok(EvnxtCloudCrawlPreview {
        robots_not_respected: config.robots.mode != RobotsMode::Respect,
        changes: apply(&mut config),
        start_url,
        scope,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: CLOUD-018
    #[test]
    fn only_the_listed_settings_change_and_each_is_named() {
        let mut config = CrawlConfig::default();
        config.sitemaps.crawl_linked = false;
        config.robots.show_blocked_internal = false;
        config.robots.mode = RobotsMode::Ignore;
        let before = config.clone();
        let changes = apply(&mut config);
        let paths: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
        for path in [
            "extraction.store_html",
            "extraction.http_headers",
            "sitemaps.crawl_linked",
            "robots.show_blocked_internal",
            "http.retries_5xx",
        ] {
            assert!(paths.contains(&path), "{path} fehlt in {paths:?}");
        }
        assert_eq!(config.robots.mode, RobotsMode::Ignore);
        assert!(apply(&mut config).is_empty(), "zweites Mal ohne Wirkung");
        restore(&mut config, &before);
        assert_eq!(config, before);
    }

    // spec: CLOUD-018
    #[test]
    fn a_higher_retry_count_and_own_later_changes_stay() {
        let mut config = CrawlConfig::default();
        config.http.retries_5xx = 5;
        let before = config.clone();
        assert!(apply(&mut config)
            .iter()
            .all(|c| c.path != "http.retries_5xx"));
        config.extraction.http_headers = false;
        config.speed.threads = 3;
        restore(&mut config, &before);
        assert_eq!(config.http.retries_5xx, 5);
        assert_eq!(config.speed.threads, 3);
        assert!(!config.extraction.http_headers && !config.extraction.store_html);
    }
}

//! Zielschutz in der App (06 OUT-275, Klärungen 5 und 7; AGENT-020).
//!
//! Die App hat genau einen Aufbau des geschützten Abrufs: [`protected_fetcher`]. Ihn nutzen der MCP-Server der App
//! (Start und Fortsetzen von MCP-Crawls) und die Oberfläche („Fortsetzen“, „URLs hinzufügen“, „Neu crawlen“ für einen
//! mit `block` begonnenen Crawl). Abrufkonfiguration aus dem Crawl und den Netzwerkeinstellungen der App wie bei MCP;
//! der Schutz verbindet direkt mit den geprüften Adressen, ein eingestellter Proxy wird dafür nicht benutzt
//! (Klärung 5). Rendering läuft in der Rendering-Sitzung der Engine hinter dem Gateway desselben Schutzes.
//!
//! [`continuation`] entscheidet, wie die Oberfläche einen Crawl weiterführt: ohne Schutz (`allow` oder Schlüssel
//! fehlt) wie bisher, geschützt (`block` ohne Positivliste) mit demselben Schutz wie ein Crawl des MCP-Servers der
//! App ohne Positivliste, abgelehnt (`block` mit Positivliste, `private_targets_exceptions = 1`): Die App kennt die
//! Liste nicht und würde Hosts, die der Crawl bisher erreichte, sonst stillschweigend sperren.
use std::sync::{Arc, Mutex};

use os_fetch::guard::{PrivateTargets, TargetProtection, TestNetwork};
use os_mcp::{permissions::DomainPolicy, target::ProtectedFetcher};
use os_model::CrawlConfig;
use os_store::meta::PRIVATE_TARGETS_EXCEPTIONS_KEY;

use crate::{dto::ErrorCode, runtime::sessions::SessionInfo, App, CmdError};

/// Wie die Oberfläche einen Crawl weiterführt (06 OUT-275, Klärung 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Continuation {
    /// Ohne Zielschutz begonnen (`allow` oder Schlüssel fehlt): wie bisher.
    Unprotected,
    /// Mit `block` begonnen, ohne Positivliste: geschützt weiter, der Crawl bleibt `block`.
    Protected,
}

/// Liest aus der Crawl-Datei, wie „Fortsetzen“, „URLs hinzufügen“ und „Neu crawlen“ laufen.
///
/// # Errors
/// `err-crawl-private-targets` (`Permission`), wenn der Crawl mit `block` und einer Positivliste begonnen wurde;
/// es wird nichts geändert und nichts abgerufen.
pub async fn continuation(app: &App, s: &SessionInfo) -> Result<Continuation, CmdError> {
    // Eigene Leseverbindung „session-meta“ wie die übrigen Sitzungsdaten (`control::resume`, `feed`): Die allgemeinen
    // Leseverbindungen können mit Auswertungen belegt sein; „Fortsetzen“ darf darauf nicht warten (beta_n04).
    let (protected, exceptions) = app
        .read_pool()
        .run_cached(
            s.key.clone(),
            "session-meta",
            crate::runtime::current_cancel(),
            |f, _| {
                Ok((
                    f.started_protected()?,
                    f.get_meta(PRIVATE_TARGETS_EXCEPTIONS_KEY)?.as_deref() == Some("1"),
                ))
            },
        )
        .await?;
    match (protected, exceptions) {
        (false, _) => Ok(Continuation::Unprotected),
        (true, false) => Ok(Continuation::Protected),
        (true, true) => Err(super::control::private_targets_error()),
    }
}

/// Regel der Oberfläche für den geschützten Abruf: keine Domainliste, private Ziele gesperrt, keine Positivliste –
/// dieselbe Regel wie ein MCP-Crawl der App mit Schutz.
pub fn ui_policy() -> DomainPolicy {
    DomainPolicy::default().protecting_private_targets()
}

/// Was der geschützte Abruf der Oberfläche meldet: `block`, keine Positivliste.
pub const UI_PROTECTION: TargetProtection = TargetProtection::Guarded {
    private_targets: PrivateTargets::Block,
    exceptions: false,
};

/// Testschnittstelle des Schutzes (06 OUT-275 „Testfixture“), am `App`-Objekt.
#[derive(Default)]
struct TestNetworkSlot(Mutex<Option<TestNetwork>>);

/// Testschnittstelle (06 OUT-275 „Testfixture“): Hängt an jeden geschützten Abruf dieser App (Oberfläche und
/// MCP-Server) das Testnetz des gemeinsamen Schutzes (eingespeiste Namensauflösung, Zähler der Verbindungsversuche,
/// „Loopback gilt als öffentlich“). Nur aus Rust erreichbar; kein Befehl, kein Schalter, keine Umgebungsvariable und
/// kein Konfigurationsschlüssel führt hierher.
#[doc(hidden)]
pub fn attach_test_network(app: &App, test: TestNetwork) {
    *app.ext::<TestNetworkSlot>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(test);
}

/// Der geschützte Abruf der App (MCP-Server und Oberfläche): Abrufkonfiguration aus `config` und den
/// Netzwerkeinstellungen der App, Schutzregel aus `policy` (Domainliste als Vorprüfung, private Ziele nach
/// `allow_private_targets`).
///
/// # Errors
/// Ungültige Abrufkonfiguration oder Proxy-Kennwort nicht lesbar (Meldung als Text).
pub fn protected_fetcher(
    app: &App,
    config: &CrawlConfig,
    policy: &DomainPolicy,
) -> Result<Arc<ProtectedFetcher>, String> {
    let network = app.settings_snapshot().network;
    let mut fetch_config = os_fetch::FetchConfig::from_crawl_config(
        config,
        app.config().secrets.as_ref(),
        app.config().clock.clone(),
    )
    .map_err(|e| e.to_string())?
    .with_network(&network);
    fetch_config.proxy_password = app
        .config()
        .secrets
        .try_get(os_fetch::net::PROXY_PASSWORD)
        .map_err(|e| e.to_string())?;
    let test = app
        .ext::<TestNetworkSlot>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let allow_private = policy.allows_private_targets();
    match test {
        Some(test) => {
            ProtectedFetcher::with_test_network(fetch_config, policy.clone(), allow_private, test)
        }
        None => ProtectedFetcher::new(fetch_config, policy.clone(), allow_private),
    }
    .map(Arc::new)
}

/// Der geschützte Abruf für die Oberfläche (Regel [`ui_policy`]); mit JavaScript-Rendering muss vorher wie bei MCP
/// ein Chromium verfügbar sein ([`os_mcp::render_guard::check_browser`]).
///
/// # Errors
/// `err-fetch-config` mit der Ursache.
pub async fn ui_fetcher(
    app: &App,
    config: &CrawlConfig,
) -> Result<Arc<ProtectedFetcher>, CmdError> {
    let (app, config) = (app.clone(), config.clone());
    tokio::task::spawn_blocking(move || {
        os_mcp::render_guard::check_browser(&config)?;
        protected_fetcher(&app, &config, &ui_policy())
    })
    .await
    .map_err(|e| crate::runtime::error::internal("protected fetcher", e.to_string()))?
    .map_err(|e| CmdError::new(ErrorCode::InvalidInput, "err-fetch-config").with_detail(e))
}

/// Bildlader eines KI-Laufs (08 AI-026): Abrufkonfiguration aus der gespeicherten Konfiguration des Crawls und den
/// Netzwerkeinstellungen der App (Proxy). Ein mit `block` begonnener Crawl lädt geschützt und ohne Positivliste, auch
/// wenn er eine hatte (OUT-275, Klärung 7): Ein Bild auf einem nur dort freigegebenen Host ist dann `private_target`.
///
/// # Errors
/// `err-fetch-config` mit der Ursache.
pub fn image_loader(
    app: &App,
    path: &std::path::Path,
    config: &CrawlConfig,
) -> Result<Arc<dyn os_model::ai::hook::ImageLoader>, CmdError> {
    use os_engine::ai_images::{CrawlImageLoader, ImageFetchPlan};
    use os_fetch::{guard, Fetch, FetchConfig, HttpFetcher};
    let failed =
        |e: String| CmdError::new(ErrorCode::InvalidInput, "err-fetch-config").with_detail(e);
    let clock = app.config().clock.clone();
    let secrets = super::control::deps(app).secrets;
    let plan =
        ImageFetchPlan::new(config, &*secrets, clock.clone()).map_err(|e| failed(e.to_string()))?;
    let network = app.settings_snapshot().network;
    let password = app
        .config()
        .secrets
        .try_get(os_fetch::net::PROXY_PASSWORD)
        .map_err(|e| failed(e.to_string()))?;
    let protected = os_engine::ai_images::needs_protection(path)
        .map_err(|e| crate::runtime::error::store_error(&e))?;
    let test = app
        .ext::<TestNetworkSlot>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let build = |cfg: &FetchConfig| -> Result<Arc<dyn Fetch>, String> {
        let mut cfg = cfg.clone().with_network(&network);
        cfg.proxy_password = password.clone();
        let inner = HttpFetcher::new(cfg)
            .map_err(|e| e.to_string())?
            .refusing_declared_oversize();
        if !protected {
            return Ok(Arc::new(inner));
        }
        let rule = guard::GuardRule::new(PrivateTargets::Block);
        let guarded = match test.clone() {
            Some(test) => guard::ProtectedFetcher::with_test_network(inner, rule, test),
            None => guard::ProtectedFetcher::from_fetcher(inner, rule),
        };
        Ok(Arc::new(guarded.map_err(|e| e.to_string())?))
    };
    let internal = build(&plan.internal).map_err(failed)?;
    let external = build(&plan.external).map_err(failed)?;
    CrawlImageLoader::new(path, config, plan, internal, external, clock)
        .map(|l| Arc::new(l) as Arc<dyn os_model::ai::hook::ImageLoader>)
        .map_err(|e| failed(e.to_string()))
}

/// Bildspeicher je Crawl-Datei, solange ein KI-Lauf ihn benutzt.
#[derive(Default)]
struct ImagePools(
    Mutex<
        std::collections::HashMap<
            (std::path::PathBuf, bool),
            std::sync::Weak<os_ai::run::images::SharedImages>,
        >,
    >,
);

/// Gemeinsamer Bildspeicher der KI-Läufe auf `path` (08 AI-026): Laufen Fragen und Vorschläge gleichzeitig, teilen sie sich
/// den Abruf je Bild und die Grenze von vier Bildern. Er lebt so lange wie der letzte Lauf, der ihn hält.
///
/// # Errors
/// Wie [`image_loader`].
pub fn shared_images(
    app: &App,
    path: &std::path::Path,
    config: &CrawlConfig,
) -> Result<Arc<os_ai::run::images::SharedImages>, CmdError> {
    let pools = app.ext::<ImagePools>();
    let mut pools = pools.0.lock().unwrap_or_else(|p| p.into_inner());
    pools.retain(|_, pool| pool.strong_count() > 0);
    let key = (path.to_path_buf(), config.ai.images.include_external);
    if let Some(pool) = pools.get(&key).and_then(std::sync::Weak::upgrade) {
        return Ok(pool);
    }
    let pool = Arc::new(os_ai::run::images::SharedImages::new(image_loader(
        app, path, config,
    )?));
    pools.insert(key, Arc::downgrade(&pool));
    Ok(pool)
}

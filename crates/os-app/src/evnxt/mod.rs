//! evnxt in der App (12-evnxt.md, EV-04): Verbindung, Vorgänge im Hintergrund, Verlauf. Der Ablauf selbst steht in
//! `os_integrations::evnxt`.
//!
//! Der Zustand gehört der App, nicht einem Fenster: Alle Fenster sehen dieselbe Verbindung und dieselben Vorgänge. Änderungen
//! meldet der Tick (`Tick.evnxt`). Hintergrundaufgaben halten nur [`Shared`], nie die `App` (OUT-229); mit der App enden sie.
//! Der Kontoschlüssel verlässt [`EvnxtCredentials`] nur in Richtung Client.
pub mod cloud_crawl;
mod errors;
mod secrets;
mod sending;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use os_ai::keys::AiKeyStore;
use os_fetch::SecretStoreMut;
use os_integrations::credentials::Credentials;
use os_integrations::evnxt::consent::{DataKind, CONTENT_VERSION, SHARED_DATA};
use os_integrations::evnxt::{
    client, Environment, Evnxt, EvnxtConnection, EvnxtCredentials, EvnxtError, EvnxtKey,
};
use os_integrations::ApiCtx;
use os_model::evnxt::{AccountInfo, Website};
use os_model::{Clock, CrawlConfig, CrawlId};
use os_sched::tasks::TaskStore;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::dto::*;
use crate::events::{TickParts, TickSource};
use crate::runtime::error::internal;
use crate::runtime::WeakApp;
use crate::settings_store::SettingsStore;
use crate::App;
use sending::{Sending, Watching};

/// So lange wartet „Trennen“ auf das Aufräumen laufender Vorgänge; danach holt der nächste Kontakt die Abbruchmeldung nach.
const CANCEL_BUDGET: Duration = Duration::from_secs(10);

/// Dienst im Erweiterungsspeicher der App. Sein Abbau beendet alle Hintergrundaufgaben.
#[derive(Default)]
pub struct EvnxtService(OnceLock<Arc<Shared>>);

impl Drop for EvnxtService {
    fn drop(&mut self) {
        if let Some(shared) = self.0.get() {
            shared.abort_tasks();
        }
    }
}

#[derive(Default)]
struct State {
    connection: EvnxtConnectionState,
    /// Verbundenes Konto; gesetzt, solange es einen Schlüssel dazu gibt.
    account: Option<EvnxtAccountDto>,
    /// Letzte Antwort auf F1 in dieser Sitzung; wird nie gespeichert (CLOUD-003).
    info: Option<AccountInfo>,
    error: Option<CmdError>,
    session_only: bool,
    sends: HashMap<CrawlId, Sending>,
    watching: Watching,
    startup: Option<JoinHandle<()>>,
    /// Holt nach einem Upload das Kontingent neu.
    reload: Option<JoinHandle<()>>,
}

/// Alles, was Hintergrundaufgaben brauchen, ohne die `App`.
pub(crate) struct Shared {
    app: WeakApp,
    root: PathBuf,
    settings_dir: PathBuf,
    settings: Arc<SettingsStore>,
    clock: Arc<dyn Clock>,
    handle: Handle,
    store: Arc<dyn SecretStoreMut>,
    credentials: EvnxtCredentials,
    api: Arc<Credentials>,
    ai: Arc<AiKeyStore>,
    test: Option<TestService>,
    evnxt: Mutex<Option<Evnxt>>,
    state: Mutex<State>,
    /// Zählt Verbindungsversuche; ein neuer Versuch oder „Trennen“ beendet den laufenden.
    attempt: watch::Sender<u64>,
    /// Verbinden (Abschluss) und Trennen laufen nacheinander.
    gate: tokio::sync::Mutex<()>,
    version: AtomicU64,
    dirty: AtomicBool,
}

impl TickSource for Shared {
    fn collect(&self, parts: &mut TickParts) {
        if self.dirty.swap(false, Ordering::SeqCst) {
            parts.evnxt = Some(EvnxtTick {
                version: self.version.load(Ordering::SeqCst),
                sends: self.sends(),
            });
        }
    }
}

/// Führt blockierende Arbeit (Dateien, Schlüsselbund, SQLite) außerhalb der Tokio-Worker aus.
pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, CmdError> + Send + 'static,
) -> Result<T, CmdError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| internal("evnxt", e.to_string()))?
}

/// Kennung und Datei eines Crawls aus der Verwaltung.
pub(crate) async fn crawl_file(app: &App, id: &str) -> Result<(CrawlId, PathBuf), CmdError> {
    let id = crawl_id(id)?;
    let path = crate::commands::crawls::path_of(app, id).await?;
    Ok((id, path))
}

pub(crate) fn crawl_id(id: &str) -> Result<CrawlId, CmdError> {
    id.parse()
        .map_err(|_| CmdError::invalid_input("err-crawl-id", "crawlId"))
}

pub(crate) fn service(app: &App) -> Arc<Shared> {
    app.ext::<EvnxtService>()
        .0
        .get_or_init(|| Arc::new(Shared::new(app)))
        .clone()
}

/// Beim Start: gemerkte Verbindung übernehmen, Reste beendeter Vorgänge aufräumen, offene Uploads abfragen. Alles im
/// Hintergrund und ohne Meldung; ohne Schlüssel geht keine Anfrage hinaus (CLOUD-002).
pub fn on_startup(app: &App) {
    let shared = service(app);
    app.add_tick_source(shared.clone());
    let task = shared.handle.spawn(shared.clone().start());
    shared.state().startup = Some(task);
}

/// Beenden der App: laufende Vorgänge fallen lassen. Kopie und Journal bleiben; danach heißt es „Senden fortsetzen“ (CLOUD-012).
pub(crate) async fn stop_for_quit(app: &App, budget: Duration) {
    service(app).stop_for_quit(budget).await;
}

/// Testschnittstelle ([`crate::AppConfig::with_evnxt_test_service`]): Dienstadresse des Mocks und Umgebung des Ablaufs (Uhr,
/// freier Platz). Nur aus Rust erreichbar; kein Befehl und keine Einstellung führt hierher.
#[derive(Clone)]
pub struct TestService {
    /// Dienstadresse.
    pub base: String,
    /// Umgebung; `None` = die echte.
    pub environment: Option<Environment>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

impl Shared {
    fn new(app: &App) -> Self {
        let config = app.config();
        Self {
            app: app.downgrade(),
            root: config.paths.crawls.clone(),
            settings_dir: config.paths.settings.clone(),
            settings: app.settings_shared(),
            clock: config.clock.clone(),
            handle: app.handle(),
            store: config.secrets.clone(),
            credentials: EvnxtCredentials::new(config.secrets.clone()),
            api: crate::commands::api::credentials(app),
            ai: crate::commands::ai_accounts::key_store(app),
            test: config.evnxt_test_service.clone(),
            evnxt: Mutex::default(),
            state: Mutex::default(),
            attempt: watch::channel(0).0,
            gate: tokio::sync::Mutex::default(),
            version: AtomicU64::new(0),
            dirty: AtomicBool::new(false),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Verbindung, Einwilligung oder Verlauf haben sich geändert.
    fn changed(&self) {
        self.version.fetch_add(1, Ordering::SeqCst);
        self.progressed();
    }

    /// Nur der Fortschritt eines Vorgangs hat sich geändert.
    fn progressed(&self) {
        self.dirty.store(true, Ordering::SeqCst);
    }

    /// Ablauf und Verlauf; legt bei Bedarf die Verwaltungsdatei an. Blockiert.
    fn evnxt(&self) -> Result<Evnxt, CmdError> {
        let mut slot = lock(&self.evnxt);
        if let Some(evnxt) = &*slot {
            return Ok(evnxt.clone());
        }
        let evnxt = match self.test.as_ref().and_then(|t| t.environment.clone()) {
            Some(environment) => Evnxt::with_environment(&self.root, environment),
            None => Evnxt::open(&self.root),
        }
        .map_err(|e| errors::send(&e))?;
        *slot = Some(evnxt.clone());
        Ok(evnxt)
    }

    /// Ob es schon Daten zu evnxt gibt; ohne sie bleibt der Datenordner unberührt.
    fn has_data(&self) -> bool {
        lock(&self.evnxt).is_some() || self.root.join(".evnxt").is_dir()
    }

    // -----------------------------------------------------------------------------------------------------------
    // Verbindung (CLOUD-001)

    /// Baut den Client; sendet nichts. Blockiert (Proxy-Kennwort aus dem Schlüsselbund).
    fn connection(&self, key: EvnxtKey) -> Result<EvnxtConnection, EvnxtError> {
        let base = self.test.as_ref().map(|t| t.base.as_str());
        let ctx = ApiCtx {
            cfg: CrawlConfig::default(),
            secrets: self.api.clone(),
            network: self.settings.get().network,
            // Die Testadresse gilt auch in Release-Tests; sonst ginge deren Anfrage an den echten Dienst.
            allow_api_override: base.is_some(),
            quota_ledger: None,
        };
        match base {
            Some(base) => EvnxtConnection::with_base(&ctx, key, base),
            None => EvnxtConnection::new(&ctx, key),
        }
    }

    pub(crate) fn service_base(&self) -> Result<reqwest::Url, CmdError> {
        match &self.test {
            Some(test) => reqwest::Url::parse(&test.base).map_err(|_| EvnxtError::InvalidAddress),
            None => client::service_base(false),
        }
        .map_err(|e| errors::client(&e))
    }

    /// Client mit dem verbundenen Schlüssel.
    async fn open(self: &Arc<Self>) -> Result<EvnxtConnection, CmdError> {
        let shared = self.clone();
        blocking(move || {
            let key = shared.credentials.key().map_err(|e| errors::client(&e))?;
            let key = key.ok_or_else(errors::not_connected)?;
            shared.connection(key).map_err(|e| errors::client(&e))
        })
        .await
    }

    fn account_file(&self) -> PathBuf {
        self.settings_dir.join("evnxt.json")
    }

    /// Kennung, Name und Rechte des gemerkten Kontos, damit die Verbindung nach einem Neustart ohne Anfrage bekannt ist. Kein
    /// Kontingent, kein Schlüssel.
    fn remember(&self, account: Option<&EvnxtAccountDto>) {
        let path = self.account_file();
        let result = match account {
            Some(account) => serde_json::to_vec(account)
                .map_err(std::io::Error::other)
                .and_then(|bytes| write_atomic(&path, &bytes)),
            None => match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        };
        if let Err(e) = result {
            tracing::warn!(error = %e.kind(), "Angaben zum evnxt-Konto nicht gespeichert");
        }
    }

    async fn start(self: Arc<Self>) {
        let shared = self.clone();
        let found = tokio::task::spawn_blocking(move || {
            let remembered = std::fs::read(shared.account_file())
                .ok()
                .and_then(|bytes| serde_json::from_slice::<EvnxtAccountDto>(&bytes).ok());
            // Ein gerade gesperrter Schlüsselbund trennt nicht; die nächste Aktion meldet den Fehler.
            let key = match shared.credentials.key() {
                Ok(key) => key.is_some(),
                Err(_) => remembered.is_some(),
            };
            if shared.has_data() {
                if let Err(e) = shared
                    .evnxt()
                    .and_then(|evnxt| evnxt.tidy().map_err(|e| errors::send(&e)))
                {
                    tracing::warn!(error = %e.message_key, "Aufräumen der evnxt-Uploads fehlgeschlagen");
                }
            }
            (key, remembered)
        })
        .await;
        let Ok((true, remembered)) = found else {
            if self.has_data() {
                self.changed();
            }
            return;
        };
        let attempt = *self.attempt.borrow();
        match remembered {
            Some(account) => {
                let mut state = self.state();
                if *self.attempt.borrow() != attempt || state.account.is_some() {
                    return;
                }
                state.connection = EvnxtConnectionState::Connected;
                state.account = Some(account);
            }
            None => {
                // Schlüssel ohne gemerktes Konto (z. B. von einer anderen Version): einmal still nachfragen.
                let Ok(connection) = self.open().await else {
                    return;
                };
                let Ok(info) = connection.client.account().await else {
                    return;
                };
                let _gate = self.gate.lock().await;
                if *self.attempt.borrow() != attempt {
                    return;
                }
                self.adopt(info, true).await;
            }
        }
        self.changed();
        if self.has_data() {
            self.start_watch();
        }
    }

    /// Übernimmt eine Antwort auf F1.
    async fn adopt(self: &Arc<Self>, info: AccountInfo, persisted: bool) {
        let account = EvnxtAccountDto {
            id: info.account.id.clone(),
            name: info.account.display_name().to_string(),
            can_send: info.can_send(),
            scopes: info.scopes.clone(),
        };
        {
            let mut state = self.state();
            state.connection = EvnxtConnectionState::Connected;
            state.account = Some(account.clone());
            state.info = Some(info);
            state.error = None;
            state.session_only = !persisted;
        }
        let shared = self.clone();
        let _ = tokio::task::spawn_blocking(move || {
            shared.remember(persisted.then_some(&account));
        })
        .await;
        self.changed();
    }

    pub(crate) fn status(&self) -> EvnxtStatus {
        let state = self.state();
        EvnxtStatus {
            state: state.connection,
            account: state.account.clone(),
            websites: state
                .info
                .as_ref()
                .map(|i| i.websites.iter().map(website).collect()),
            error: state.error.clone(),
            session_only: state.session_only,
        }
    }

    /// „Verbinden“: genau eine Anfrage (F1). Erst ihr Erfolg legt den Schlüssel ab.
    pub(crate) async fn connect(
        self: &Arc<Self>,
        args: EvnxtConnectArgs,
    ) -> Result<EvnxtStatus, CmdError> {
        let key = EvnxtKey::new(&args.key)
            .ok_or_else(|| CmdError::invalid_input("err-evnxt-key-required", "key"))?;
        let mut attempts = self.attempt.subscribe();
        let attempt = self.next_attempt();
        {
            let mut state = self.state();
            state.connection = EvnxtConnectionState::Connecting;
            state.error = None;
        }
        self.changed();
        let _pending = Connecting {
            shared: self.clone(),
            attempt,
        };
        let asked = async {
            let (shared, key) = (self.clone(), key.clone());
            let connection =
                blocking(move || shared.connection(key).map_err(|e| errors::client(&e))).await?;
            connection
                .client
                .account()
                .await
                .map_err(|e| errors::client(&e))
        };
        let superseded = async {
            let _ = attempts.wait_for(|n| *n != attempt).await;
        };
        let answer = tokio::select! {
            biased;
            () = superseded => return Err(cancelled()),
            answer = asked => answer,
        };
        let _gate = self.gate.lock().await;
        if *self.attempt.borrow() != attempt {
            return Err(cancelled());
        }
        let result = match answer {
            Ok(info) => {
                self.store_key(info, key, args.remember.unwrap_or(true))
                    .await
            }
            Err(e) => Err(e),
        };
        if let Err(e) = &result {
            self.failed(e);
        }
        result
    }

    async fn store_key(
        self: &Arc<Self>,
        info: AccountInfo,
        key: EvnxtKey,
        remember: bool,
    ) -> Result<EvnxtStatus, CmdError> {
        // Mit dem alten Schlüssel laufende Vorgänge eines anderen Kontos enden; das neue erfährt nichts von ihnen.
        self.cancel_sends(|s| s.account_id != info.account.id).await;
        self.stop_watch().await;
        let shared = self.clone();
        let persisted = blocking(move || {
            shared.credentials.connect(key, remember).map_err(|e| {
                // Der Sitzungsschlüssel gälte sonst, obwohl das Verbinden gescheitert ist.
                let _ = shared.credentials.disconnect();
                errors::client(&e)
            })
        })
        .await?;
        self.adopt(info, persisted).await;
        self.state().watching.blocked = false;
        self.start_watch();
        Ok(self.status())
    }

    fn next_attempt(&self) -> u64 {
        let mut attempt = 0;
        self.attempt.send_modify(|n| {
            *n += 1;
            attempt = *n;
        });
        attempt
    }

    fn failed(&self, error: &CmdError) {
        let mut state = self.state();
        state.connection = EvnxtConnectionState::Error;
        state.error = Some(error.clone());
        drop(state);
        self.changed();
    }

    /// „Trennen“: erst laufende Vorgänge abbrechen und aufräumen lassen, dann den Schlüssel entfernen.
    pub(crate) async fn disconnect(self: &Arc<Self>) -> Result<(), CmdError> {
        self.next_attempt();
        let _gate = self.gate.lock().await;
        {
            // Ab hier beginnt kein neuer Vorgang mehr.
            let mut state = self.state();
            state.connection = EvnxtConnectionState::Disconnected;
            state.account = None;
            state.info = None;
            state.error = None;
            state.session_only = false;
        }
        self.cancel_sends(|_| true).await;
        self.stop_watch().await;
        let shared = self.clone();
        let result = blocking(move || {
            shared.remember(None);
            shared
                .credentials
                .disconnect()
                .map_err(|e| errors::client(&e))
        })
        .await;
        match &result {
            Ok(()) => self.changed(),
            Err(e) => self.failed(e),
        }
        result
    }

    /// Holt Konto, Websites und Kontingent neu (CLOUD-003).
    pub(crate) async fn refresh(self: &Arc<Self>) -> Result<AccountInfo, CmdError> {
        let attempt = *self.attempt.borrow();
        if self.state().account.is_none() {
            return Err(errors::not_connected());
        }
        let answer = match self.open().await {
            Ok(connection) => connection
                .client
                .account()
                .await
                .map_err(|e| errors::client(&e)),
            Err(e) => Err(e),
        };
        let _gate = self.gate.lock().await;
        if *self.attempt.borrow() != attempt {
            // Inzwischen neu verbunden oder getrennt.
            return Err(cancelled());
        }
        match answer {
            Ok(info) => {
                let persisted = !self.state().session_only;
                self.adopt(info.clone(), persisted).await;
                Ok(info)
            }
            Err(e) => {
                self.failed(&e);
                Err(e)
            }
        }
    }

    /// Holt das Kontingent nach einem Upload im Hintergrund neu; ein Fehler bleibt ohne Meldung, die nächste Aktion zeigt ihn.
    fn reload(self: &Arc<Self>) {
        let shared = self.clone();
        let attempt = *self.attempt.borrow();
        let task = self.handle.spawn(async move {
            let Ok(connection) = shared.open().await else {
                return;
            };
            let Ok(info) = connection.client.account().await else {
                return;
            };
            let _gate = shared.gate.lock().await;
            if *shared.attempt.borrow() == attempt {
                let persisted = !shared.state().session_only;
                shared.adopt(info, persisted).await;
            }
        });
        if let Some(earlier) = self.state().reload.replace(task) {
            earlier.abort();
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Einwilligung (CLOUD-017)

    pub(crate) async fn consent_status(self: &Arc<Self>) -> Result<EvnxtConsentStatus, CmdError> {
        let account_id = self.state().account.as_ref().map(|a| a.id.clone());
        let (granted, own_consent_tasks) = match account_id.clone() {
            Some(id) => (
                self.consent_granted(id.clone()).await?,
                self.own_consent_tasks(id).await?,
            ),
            None => (false, Vec::new()),
        };
        Ok(EvnxtConsentStatus {
            account_id,
            content_version: CONTENT_VERSION,
            granted,
            data_kinds: SHARED_DATA.iter().map(|(k, _)| data_kind(*k)).collect(),
            own_consent_tasks,
        })
    }

    /// Aufgaben, die unabhängig von der Einwilligung der App senden dürfen. Unlesbare Aufgaben bleiben außen vor.
    async fn own_consent_tasks(&self, account_id: String) -> Result<Vec<String>, CmdError> {
        let settings = self.settings_dir.clone();
        blocking(move || {
            Ok(TaskStore::in_settings(&settings)
                .list()
                .into_iter()
                .filter(|t| {
                    let consent = t.output.evnxt.as_ref().and_then(|e| e.consent.as_ref());
                    consent.is_some_and(|c| {
                        c.account_id == account_id && c.content_version == CONTENT_VERSION
                    })
                })
                .map(|t| t.name)
                .collect())
        })
        .await
    }

    async fn consent_granted(self: &Arc<Self>, account_id: String) -> Result<bool, CmdError> {
        let shared = self.clone();
        blocking(move || Ok(shared.has_data() && shared.evnxt()?.consent().is_granted(&account_id)))
            .await
    }

    pub(crate) async fn consent_grant(
        self: &Arc<Self>,
        args: EvnxtConsentArgs,
    ) -> Result<(), CmdError> {
        self.require_account(&args.account_id)?;
        if args.content_version != CONTENT_VERSION {
            return Err(errors::coded(ErrorCode::Stale, "consent_outdated"));
        }
        let shared = self.clone();
        blocking(move || {
            shared
                .evnxt()?
                .consent()
                .grant(&args.account_id, shared.clock.now())
                .map_err(|e| errors::send(&e.into()))
        })
        .await?;
        self.changed();
        Ok(())
    }

    /// Nimmt die Einwilligung zurück; laufende Vorgänge des Kontos brechen ab.
    pub(crate) async fn consent_withdraw(self: &Arc<Self>) -> Result<(), CmdError> {
        let Some(account_id) = self.state().account.as_ref().map(|a| a.id.clone()) else {
            return Err(errors::not_connected());
        };
        self.signal_cancel(|s| s.account_id == account_id);
        let (shared, id) = (self.clone(), account_id.clone());
        blocking(move || {
            shared
                .evnxt()?
                .consent()
                .withdraw(&id)
                .map_err(|e| errors::send(&e.into()))
        })
        .await?;
        self.cancel_sends(|s| s.account_id == account_id).await;
        self.changed();
        Ok(())
    }

    /// Das Konto, das der Dialog genannt hat, ist noch das verbundene.
    fn require_account(&self, id: &str) -> Result<EvnxtAccountDto, CmdError> {
        match &self.state().account {
            None => Err(errors::not_connected()),
            Some(account) if account.id != id => Err(errors::other_account()),
            Some(account) => Ok(account.clone()),
        }
    }
}

/// Setzt „Verbinde…“ zurück, wenn der Aufruf vorher endet (Fenster geschlossen).
struct Connecting {
    shared: Arc<Shared>,
    attempt: u64,
}

impl Drop for Connecting {
    fn drop(&mut self) {
        let mut state = self.shared.state();
        if state.connection == EvnxtConnectionState::Connecting
            && *self.shared.attempt.borrow() == self.attempt
        {
            state.connection = match state.account {
                Some(_) => EvnxtConnectionState::Connected,
                None => EvnxtConnectionState::Disconnected,
            };
            drop(state);
            self.shared.changed();
        }
    }
}

fn cancelled() -> CmdError {
    CmdError::new(ErrorCode::Cancelled, "err-cancelled")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    let draft = path.with_extension("json.neu");
    std::fs::write(&draft, bytes)?;
    std::fs::rename(&draft, path)
}

fn website(w: &Website) -> EvnxtWebsiteDto {
    EvnxtWebsiteDto {
        id: w.id.clone(),
        name: w.name.clone().filter(|n| !n.trim().is_empty()),
        domain: w.domain.clone(),
        uploads_allowed: w.uploads_allowed,
        quota: w.quota.as_ref().map(|q| EvnxtQuotaDto {
            used: q.used,
            limit: q.limit,
            unit: q.unit.clone(),
            renews_at: q.renews_at.map(|t| t.to_db()),
        }),
    }
}

fn data_kind(kind: DataKind) -> EvnxtDataKind {
    match kind {
        DataKind::Pages => EvnxtDataKind::Pages,
        DataKind::Links => EvnxtDataKind::Links,
        DataKind::Canonicals => EvnxtDataKind::Canonicals,
        DataKind::Sitemaps => EvnxtDataKind::Sitemaps,
        DataKind::RobotsFiles => EvnxtDataKind::RobotsFiles,
        DataKind::PageSource => EvnxtDataKind::PageSource,
        DataKind::ResponseHeaders => EvnxtDataKind::ResponseHeaders,
        DataKind::Configuration => EvnxtDataKind::Configuration,
        DataKind::CrawlFacts => EvnxtDataKind::CrawlFacts,
    }
}

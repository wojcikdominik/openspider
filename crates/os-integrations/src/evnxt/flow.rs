//! Der Vorgang „An die Cloud senden“ (CLOUD-010, CLOUD-012, CLOUD-014): vorprüfen, Kopie bauen, senden, fortsetzen,
//! verwerfen, aufräumen. Die Übertragung selbst steht in `transfer`.
//!
//! Unter `<Crawl-Ordner>/.evnxt` liegen die Einwilligung, die Sperrdateien laufender Vorgänge und in `tmp` die Kopien. Wird
//! das Future eines Vorgangs fallen gelassen (App beendet), bleiben Kopie und Journal für [`Evnxt::resume`].
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use os_model::evnxt::{
    AccountInfo, IdempotencyKey, UploadManifest, UploadRequest, UploadState, Website,
    UPLOAD_ENCODING, UPLOAD_SCOPE,
};
use os_model::{CancelToken, Clock, CrawlId, Timestamp};
use os_store::files::{
    disk_space_status, location_warnings, LocationWarning, DISK_WARN_BELOW_BYTES,
};
use os_store::registry::evnxt::{upload_facts, EvnxtJournal, JournalEntry, UploadFacts};
use os_store::share::{
    assess, build_copy, Assessment, CopyRequest, KnownSecret, NotSendable, PreparedCopy, ShareError,
};
use os_store::StoreError;
use url::Url;

use super::control::{Control, FlowClock, Phase, SystemFlowClock};
use super::lock::{Held, Locks};
use super::transfer::{AbortResult, Run};
use super::{
    rules, Confirmation, ConsentSource, ConsentStore, EvnxtClient, EvnxtError, EvnxtKey, SendError,
};

/// Nicht fortgesetzte Zwischendateien verschwinden nach dieser Zeit, passend zum Verfall beim Dienst.
pub(super) const KEEP: Duration = Duration::from_secs(24 * 3600);
/// Abstand beim Warten auf eine belegte Crawl-Datei oder eine andere Übertragung des Kontos.
const WAIT_STEP: Duration = Duration::from_secs(1);
/// Endung der gepackten Kopie.
const PACKAGE: &str = ".ospider.zst";

type FreeSpace = dyn Fn(&Path) -> Result<u64, StoreError> + Send + Sync;
type Build = dyn Fn(&CopyRequest<'_>) -> Result<PreparedCopy, ShareError> + Send + Sync;

/// Uhr, freier Speicherplatz und Bau der Kopie; Tests setzen andere ein.
#[derive(Clone)]
pub struct Environment {
    /// Uhr des Ablaufs.
    pub clock: Arc<dyn FlowClock>,
    /// Freie Bytes auf dem Laufwerk eines Ordners.
    pub free_space: Arc<FreeSpace>,
    /// Bau der bereinigten Kopie.
    pub build: Arc<Build>,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            clock: Arc::new(SystemFlowClock),
            free_space: Arc::new(|path: &Path| Ok(disk_space_status(path)?.free_bytes)),
            build: Arc::new(build_copy),
        }
    }
}

/// Verbindung zu einem Konto. Der Schlüssel gehört dazu, weil jede Kopie auch nach ihm durchsucht wird.
#[derive(Debug, Clone)]
pub struct EvnxtConnection {
    /// Client, z. B. für `account()` beim Öffnen des Dialogs.
    pub client: EvnxtClient,
    key: EvnxtKey,
}

impl EvnxtConnection {
    /// Verbindung zur Dienstadresse; sendet nichts.
    pub fn new(ctx: &crate::ApiCtx, key: EvnxtKey) -> Result<Self, EvnxtError> {
        Ok(Self {
            client: EvnxtClient::new(ctx, key.clone())?,
            key,
        })
    }

    /// Wie [`EvnxtClient::with_base`].
    pub fn with_base(ctx: &crate::ApiCtx, key: EvnxtKey, base: &str) -> Result<Self, EvnxtError> {
        Ok(Self {
            client: EvnxtClient::with_base(ctx, key.clone(), base)?,
            key,
        })
    }
}

/// Auftrag zum Senden.
#[derive(Debug, Clone)]
pub struct SendOrder {
    /// Crawl-Datei; wird nur gelesen.
    pub file: PathBuf,
    /// Konto, für das der Nutzer entschieden hat (F1).
    pub account_id: String,
    /// Website des Kontos.
    pub website_id: String,
    /// Bekannte Geheimnisse ([`rules::read_secrets`]): Basic-Kennwörter, Auth-Profile, Proxy, Integrationen, KI, Mail. Eigene
    /// Request-Header und der evnxt-Schlüssel kommen von selbst dazu.
    pub secrets: Vec<KnownSecret>,
    /// Gegebene Bestätigungen.
    pub confirmed: BTreeSet<Confirmation>,
    /// Fehlt nach dem Bau die Bestätigung zu Cookie-Werten oder Werten eigener Header: über `SendStatus::question` fragen statt abzulehnen.
    pub ask_about_cookies: bool,
    /// Einwilligung.
    pub consent: ConsentSource,
    /// Auf eine gerade beschriebene Crawl-Datei warten statt mit „belegt“ zu enden.
    pub wait_if_busy: bool,
    /// Längste Zeit `angehalten`, danach endet der Vorgang mit [`SendError::Halted`] (CLI: 10 min). So lange wartet er auch
    /// auf eine andere Übertragung des Kontos, danach [`SendError::AccountBusy`]. `None`: unbegrenzt.
    pub max_halt: Option<Duration>,
}

/// Auftrag zum Fortsetzen.
#[derive(Debug, Clone)]
pub struct ResumeOrder {
    /// Der Crawl.
    pub crawl_id: CrawlId,
    /// Website des angefangenen Uploads; derselbe Crawl kann an mehreren angehalten sein.
    pub website_id: String,
    /// Einwilligung.
    pub consent: ConsentSource,
    /// Wie [`SendOrder::max_halt`].
    pub max_halt: Option<Duration>,
    /// Neuer Bau, falls die lokale Kopie fehlt oder verändert ist; ohne Angabe endet das mit [`SendError::CopyLost`].
    pub rebuild: Option<SendOrder>,
}

/// Ergebnis eines Vorgangs. In beiden Fällen ist der Eintrag der Stand im Verlauf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    /// Übertragen; der Dienst hat Größe und SHA-256 bestätigt.
    Sent(JournalEntry),
    /// Unveränderter Inhalt: Verweis auf den vorhandenen Upload, nichts übertragen, nichts gezählt.
    AlreadyThere(JournalEntry),
}

impl SendOutcome {
    /// Der Eintrag.
    pub fn entry(&self) -> &JournalEntry {
        match self {
            Self::Sent(e) | Self::AlreadyThere(e) => e,
        }
    }
}

/// Ergebnis von [`Evnxt::discard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Discarded {
    /// Zwischendateien entfernt; ist der Dienst nicht erreichbar, folgt die Meldung beim nächsten Kontakt.
    Done,
    /// Der Dienst hatte den Abschluss schon bestätigt: Der Upload ist übertragen.
    AlreadyTransferred,
}

/// Ablauf, Verlauf und Einwilligung über einem Crawl-Ordner. Kopien teilen den Zustand; je Prozess genügt eine.
#[derive(Clone)]
pub struct Evnxt(pub(super) Arc<Inner>);

pub(super) struct Inner {
    pub(super) env: Environment,
    pub(super) consent: ConsentStore,
    pub(super) locks: Locks,
    pub(super) temp: PathBuf,
    journal: Mutex<EvnxtJournal>,
    /// Frühester Zeitpunkt der nächsten Abfrage (F4) je Upload, monoton.
    pub(super) next_query: Mutex<HashMap<String, Duration>>,
}

impl std::fmt::Debug for Evnxt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Evnxt")
            .field("temp", &self.0.temp)
            .finish_non_exhaustive()
    }
}

impl Evnxt {
    /// `root` ist der Crawl-Ordner der Verwaltung (`paths.crawls`), derselbe für App, CLI und Aufgaben. Sendet nichts.
    pub fn open(root: &Path) -> Result<Self, SendError> {
        Self::with_environment(root, Environment::default())
    }

    /// Wie [`Evnxt::open`] mit eigener Umgebung (Tests).
    pub fn with_environment(root: &Path, env: Environment) -> Result<Self, SendError> {
        let dir = root.join(".evnxt");
        Ok(Self(Arc::new(Inner {
            env,
            consent: ConsentStore::new(dir.join("consent.json")),
            locks: Locks::new(dir.clone()),
            temp: dir.join("tmp"),
            journal: Mutex::new(EvnxtJournal::open(root)?),
            next_query: Mutex::default(),
        })))
    }

    /// Die Einwilligungen (CLOUD-017).
    pub fn consent(&self) -> &ConsentStore {
        &self.0.consent
    }

    /// Verlauf und Journal (CLOUD-013). Nicht über einen `await` halten.
    pub fn journal(&self) -> MutexGuard<'_, EvnxtJournal> {
        self.0.journal.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(super) fn now(&self) -> Timestamp {
        self.0.env.clock.now()
    }

    /// Konto, Rechte und Websites (F1) mit denselben Wiederholungen und derselben Wartezeit wie ein Vorgang; für Läufe ohne
    /// Bedienung, die das Konto vor [`Evnxt::send`] noch nicht erreicht haben (CLOUD-015).
    pub async fn account(
        &self,
        connection: &EvnxtConnection,
        control: &Control,
        max_halt: Option<Duration>,
    ) -> Result<AccountInfo, SendError> {
        control.begin();
        Run::new(
            self,
            &connection.client,
            control,
            "",
            ConsentSource::ThisCall,
            max_halt,
        )
        .account()
        .await
    }

    /// Sendet einen Crawl. Endet mit dem bestätigten Abschluss, nicht erst mit der Verarbeitung in evnxt.
    ///
    /// Vor jeder Anfrage geprüft: Sendbarkeit, Einwilligung und feststehende Bestätigungen. Ein angefangener Upload desselben
    /// Crawls an dieselbe Website wird verworfen; fortgesetzt wird er nur mit [`Evnxt::resume`].
    pub async fn send(
        &self,
        connection: &EvnxtConnection,
        order: SendOrder,
        control: &Control,
    ) -> Result<SendOutcome, SendError> {
        control.begin();
        let facts = self.sendable(&order, control).await?;
        let missing: Vec<Confirmation> = rules::required_confirmations(&facts)
            .into_iter()
            .filter(|c| !order.confirmed.contains(c))
            .collect();
        if !missing.is_empty() {
            return Err(SendError::ConfirmationMissing(missing));
        }
        let lock = self.lock_crawl(&facts.crawl_id)?;
        let run = Run::new(
            self,
            &connection.client,
            control,
            &order.account_id,
            order.consent,
            order.max_halt,
        );
        let info = run.preflight().await?;
        let website = self.check_website(&facts, &info, &order.website_id)?;
        self.check_space(&facts)?;

        let _account = run.wait_for_account().await?;
        self.clear_unfinished(&run, &facts.crawl_id, &website.id)
            .await?;
        run.report_aborts(Some(facts.crawl_id)).await?;

        let mut secrets = order.secrets.clone();
        secrets.push(KnownSecret::new("evnxt", connection.key.expose()));
        let dest = self.package_path(&facts.crawl_id, &info.account.id, &website.id);
        let package = Package(Some(dest.clone()));
        let copy = self
            .build(&order, secrets, dest, lock.clone(), control)
            .await?;
        for (size, limit) in [
            (copy.size_bytes, info.uploads.max_bytes),
            (copy.unpacked_bytes, info.uploads.max_unpacked_bytes),
        ] {
            if size > limit {
                return Err(SendError::TooLarge {
                    size,
                    limit: Some(limit),
                });
            }
        }
        self.confirm_findings(&order, &copy, control).await?;

        control.phase(Phase::Announce);
        if let Some(entry) = run.existing(&website, &copy.content_sha256).await? {
            return Ok(SendOutcome::AlreadyThere(entry));
        }
        run.still_allowed()?;
        let entry = JournalEntry::new(
            IdempotencyKey::new(),
            &info.account,
            &website,
            announcement(&copy, &facts)?,
            copy.path.clone(),
            self.now(),
        );
        self.journal().put(&entry)?;
        package.keep();
        run.execute(entry, false).await
    }

    /// Setzt einen angefangenen Upload fort (Neustart, neuer Schlüssel desselben Kontos). Fragt einmal sofort den Stand ab,
    /// prüft die lokale Kopie und überträgt nur, was fehlt.
    pub async fn resume(
        &self,
        connection: &EvnxtConnection,
        order: ResumeOrder,
        control: &Control,
    ) -> Result<SendOutcome, SendError> {
        control.begin();
        let lock = self.lock_crawl(&order.crawl_id)?;
        let entry = self
            .journal()
            .for_crawl(&order.crawl_id)?
            .into_iter()
            .find(|e| e.package.is_some() && e.website_id == order.website_id);
        let Some(mut entry) = entry else {
            drop(lock);
            return match order.rebuild {
                Some(rebuild) => self.send(connection, rebuild, control).await,
                None => Err(SendError::NothingToResume),
            };
        };
        let run = Run::new(
            self,
            &connection.client,
            control,
            &entry.account_id,
            order.consent,
            order.max_halt,
        );
        run.preflight().await?;
        let account = run.wait_for_account().await?;
        run.report_aborts(Some(order.crawl_id)).await?;

        control.phase(Phase::Checksum);
        if run.package_intact(&entry).await? {
            control.phase(Phase::Announce);
            return run.execute(entry, true).await;
        }
        if let Some(outcome) = run.give_up(&mut entry, None).await? {
            return Ok(outcome);
        }
        drop((account, lock));
        match order.rebuild {
            Some(rebuild) => self.send(connection, rebuild, control).await,
            None => Err(SendError::CopyLost),
        }
    }

    /// „Verwerfen“ eines nicht laufenden Uploads. Ohne Verbindung oder mit einem anderen Konto entfällt nur die Meldung an den
    /// Dienst; sie folgt beim nächsten Kontakt mit dem Konto des Uploads. `website_id`: nur diese Website, `None`: alle (der
    /// Crawl wurde gelöscht). Einen laufenden Vorgang beendet `Control::cancel`.
    pub async fn discard(
        &self,
        connection: Option<&EvnxtConnection>,
        crawl_id: &CrawlId,
        website_id: Option<&str>,
    ) -> Result<Discarded, SendError> {
        let _lock = self.lock_crawl(crawl_id)?;
        let entries: Vec<JournalEntry> = self
            .journal()
            .for_crawl(crawl_id)?
            .into_iter()
            .filter(|e| e.package.is_some() && website_id.is_none_or(|w| e.website_id == w))
            .collect();
        for mut entry in entries.iter().cloned() {
            self.shelve(&mut entry)?;
        }
        let Some(connection) = connection else {
            return Ok(Discarded::Done);
        };
        if !entries.iter().any(|e| e.upload_id.is_some()) {
            return Ok(Discarded::Done);
        }
        let Ok(info) = connection.client.account().await else {
            return Ok(Discarded::Done);
        };
        let control = Control::default();
        let run = Run::new(
            self,
            &connection.client,
            &control,
            &info.account.id,
            ConsentSource::ThisCall,
            None,
        );
        run.report_aborts(Some(*crawl_id)).await?;
        let transferred = entries.iter().any(|e| {
            matches!(self.journal().get(&e.key), Ok(Some(now)) if now.state.as_ref().is_some_and(UploadState::is_transferred))
        });
        Ok(if transferred {
            Discarded::AlreadyTransferred
        } else {
            Discarded::Done
        })
    }

    /// Räumt auf, was ein beendeter Prozess hinterlassen hat, und liefert die fortsetzbaren Uploads. Beim Start der App und vor
    /// einem CLI-Aufruf; sendet nichts und fasst laufende Vorgänge anderer Prozesse nicht an. Dateizugriffe blockieren kurz.
    pub fn tidy(&self) -> Result<Vec<JournalEntry>, SendError> {
        self.0.locks.remove_stale()?;
        let now = self.now();
        let mut resumable: Vec<JournalEntry> = Vec::new();
        let unfinished = self.journal().unfinished()?;
        for known in unfinished {
            let Some(_lock) = self.try_lock_crawl(&known.crawl_id())? else {
                continue;
            };
            // Zwischen Liste und Sperre kann ein anderer Prozess fertig geworden sein.
            let Some(mut entry) = self.journal().get(&known.key)? else {
                continue;
            };
            let Some(package) = entry.package.clone() else {
                if entry.abort_pending && older_than_keep(&entry, now) {
                    entry.abort_pending = false;
                    self.put(&mut entry)?;
                }
                continue;
            };
            let superseded = resumable
                .iter()
                .any(|newer| newer.package.as_ref() == Some(&package));
            if superseded {
                // Absturz zwischen neuer Anmeldung und Entfernen der alten: Die Datei gehört dem jüngeren Eintrag.
                self.journal().remove(&entry.key)?;
            } else if entry
                .state
                .as_ref()
                .is_some_and(UploadState::is_transferred)
            {
                remove_package(&package);
                entry.package = None;
                self.put(&mut entry)?;
            } else if older_than_keep(&entry, now) {
                remove_package(&package);
                entry.package = None;
                if entry.upload_id.is_some() {
                    entry.state = Some(UploadState::Expired);
                    self.put(&mut entry)?;
                    self.forget_if_superseded(&entry)?;
                } else {
                    self.journal().remove(&entry.key)?;
                }
            } else {
                resumable.push(entry);
            }
        }
        self.remove_orphans()?;
        Ok(resumable)
    }

    /// Entfernt Dateien im Temp-Bereich, zu denen es keinen Eintrag gibt (Absturz beim Bau).
    fn remove_orphans(&self) -> Result<(), SendError> {
        let entries = match std::fs::read_dir(&self.0.temp) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        for file in entries {
            let file = file?;
            let name = file.file_name().to_string_lossy().into_owned();
            let Some(crawl_id) = name
                .split_once('.')
                .and_then(|(id, _)| id.parse::<CrawlId>().ok())
            else {
                continue;
            };
            let Some(_lock) = self.try_lock_crawl(&crawl_id)? else {
                continue;
            };
            let known = self
                .journal()
                .for_crawl(&crawl_id)?
                .iter()
                .any(|e| e.package.as_deref() == Some(file.path().as_path()));
            if !known {
                let _ = std::fs::remove_file(file.path());
            }
        }
        Ok(())
    }

    /// Prüft und liest den Crawl; wartet bei einer belegten Datei, wenn der Auftrag das will.
    async fn sendable(
        &self,
        order: &SendOrder,
        control: &Control,
    ) -> Result<UploadFacts, SendError> {
        loop {
            let (file, clock) = (order.file.clone(), self.0.env.clock.clone());
            let found = tokio::task::spawn_blocking(move || {
                let assessment = assess(&file, as_clock(&clock))?;
                if let Assessment::NotSendable(reason) = assessment {
                    return Err(SendError::NotSendable(reason));
                }
                Ok(upload_facts(&file, &rules::has_sensitive_params)?)
            })
            .await
            .map_err(|_| SendError::Internal("Prüfung des Crawls"))?;
            match found {
                Err(SendError::NotSendable(NotSendable::Occupied)) if order.wait_if_busy => {
                    self.wait_step(control).await?
                }
                other => {
                    control.update(|s| s.waiting = false);
                    return other;
                }
            }
        }
    }

    pub(super) async fn wait_step(&self, control: &Control) -> Result<(), SendError> {
        control.update(|s| s.waiting = true);
        tokio::select! {
            biased;
            () = control.cancelled() => Err(SendError::Cancelled),
            () = self.0.env.clock.sleep(WAIT_STEP) => Ok(()),
        }
    }

    fn check_website(
        &self,
        facts: &UploadFacts,
        info: &AccountInfo,
        website_id: &str,
    ) -> Result<Website, SendError> {
        let website = info
            .websites
            .iter()
            .find(|w| w.id == website_id)
            .ok_or(SendError::WebsiteUnknown)?;
        if !website.uploads_allowed {
            return Err(SendError::WebsiteLocked);
        }
        if !rules::website_matches(facts, website) {
            return Err(SendError::WebsiteMismatch);
        }
        let counted = self
            .journal()
            .is_counted(&info.account.id, &website.id, &facts.crawl_id)?;
        if rules::quota_blocks(website, counted) {
            return Err(SendError::QuotaExhausted {
                renews_at: website.quota.as_ref().and_then(|q| q.renews_at),
            });
        }
        Ok(website.clone())
    }

    /// Doppelte Originalgröße (Schnappschuss und Neuaufbau liegen kurz nebeneinander) plus Startwarngrenze aus CRAWL-124.
    fn check_space(&self, facts: &UploadFacts) -> Result<(), SendError> {
        for warning in location_warnings(&self.0.temp) {
            if let LocationWarning::SyncFolder(service) = warning {
                return Err(SendError::SyncedFolder(service));
            }
        }
        let needed = facts
            .file_bytes
            .saturating_mul(2)
            .saturating_add(DISK_WARN_BELOW_BYTES);
        let free = (self.0.env.free_space)(&self.0.temp)?;
        if free < needed {
            return Err(SendError::NoSpace { needed, free });
        }
        Ok(())
    }

    /// Baut die Kopie auf einem eigenen Thread. Er hält die Sperre des Crawls bis zu seinem Ende und bricht ab, wenn dieses Future
    /// fallen gelassen wird.
    async fn build(
        &self,
        order: &SendOrder,
        secrets: Vec<KnownSecret>,
        dest: PathBuf,
        lock: Arc<Held>,
        control: &Control,
    ) -> Result<PreparedCopy, SendError> {
        std::fs::create_dir_all(&self.0.temp)?;
        control.phase(Phase::Copy);
        loop {
            remove_package(&dest);
            let cancel = CancelToken::new();
            let _stop = CancelOnDrop(cancel.clone());
            let mut task = {
                let (env, control, lock) = (self.0.env.clone(), control.clone(), lock.clone());
                let (source, dest, secrets) = (order.file.clone(), dest.clone(), secrets.clone());
                let cancel = cancel.clone();
                tokio::task::spawn_blocking(move || {
                    let _lock = lock;
                    let result = (env.build)(&CopyRequest {
                        source: &source,
                        dest: &dest,
                        secrets: &secrets,
                        cancel: &cancel,
                        clock: as_clock(&env.clock),
                        progress: &|p| control.build_progress(p),
                    });
                    if cancel.is_cancelled() || result.is_err() {
                        remove_package(&dest);
                    }
                    if cancel.is_cancelled() {
                        return Err(ShareError::Cancelled);
                    }
                    result
                })
            };
            let result = tokio::select! {
                biased;
                () = control.cancelled() => {
                    cancel.cancel();
                    (&mut task).await
                }
                result = &mut task => result,
            }
            .map_err(|_| SendError::Internal("Bau der Kopie"))?;
            if control.is_cancelled() {
                remove_package(&dest);
                return Err(SendError::Cancelled);
            }
            match result {
                Err(ShareError::Busy) if order.wait_if_busy => self.wait_step(control).await?,
                other => {
                    control.update(|s| s.waiting = false);
                    return Ok(other?);
                }
            }
        }
    }

    /// Holt die Bestätigungen ein, die erst die fertige Kopie verlangt: Cookies der Website, harmlose eigene Header.
    async fn confirm_findings(
        &self,
        order: &SendOrder,
        copy: &PreparedCopy,
        control: &Control,
    ) -> Result<(), SendError> {
        let open: Vec<_> = copy
            .needs_confirmation
            .iter()
            .filter(|f| rules::confirmation_for(f).is_none_or(|c| !order.confirmed.contains(&c)))
            .cloned()
            .collect();
        if open.is_empty() {
            return Ok(());
        }
        let missing = || {
            SendError::ConfirmationMissing(rules::confirmations_for(&open).into_iter().collect())
        };
        if !order.ask_about_cookies {
            return Err(missing());
        }
        tokio::select! {
            biased;
            () = control.cancelled() => Err(SendError::Cancelled),
            yes = control.ask(open.clone()) => yes.then_some(()).ok_or_else(missing),
        }
    }

    /// Verwirft angefangene Uploads dieses Crawls an diese Website vor einem neuen Bau. Uploads an andere Websites haben ihren
    /// eigenen Stand und bleiben fortsetzbar (CLOUD-013).
    async fn clear_unfinished(
        &self,
        run: &Run<'_>,
        crawl_id: &CrawlId,
        website_id: &str,
    ) -> Result<(), SendError> {
        let entries = self
            .journal()
            .for_website(&run.account_id, website_id, crawl_id)?;
        for mut entry in entries.into_iter().filter(|e| e.package.is_some()) {
            run.give_up(&mut entry, None).await?;
        }
        Ok(())
    }

    /// Entfernt die lokale Kopie und merkt den Abbruch zum Nachholen vor; ohne Anmeldung gibt es nichts zu melden.
    fn shelve(&self, entry: &mut JournalEntry) -> Result<(), SendError> {
        self.drop_package(entry);
        if entry.upload_id.is_none() {
            return Ok(self.journal().remove(&entry.key)?);
        }
        if entry
            .state
            .as_ref()
            .is_some_and(UploadState::is_transferred)
        {
            return self.put(entry);
        }
        self.apply_abort(entry, AbortResult::Pending)
    }

    /// Hält das Ergebnis der Abbruchmeldung fest (außer `Completed`, das der Aufrufer übernimmt).
    pub(super) fn apply_abort(
        &self,
        entry: &mut JournalEntry,
        result: AbortResult,
    ) -> Result<(), SendError> {
        entry.abort_pending = matches!(result, AbortResult::Pending);
        if entry.state != Some(UploadState::Failed) {
            entry.state = Some(UploadState::Aborted);
        }
        self.put(entry)?;
        self.forget_if_superseded(entry)
    }

    /// Ein nicht übertragener Versuch verdeckt im Verlauf nicht die frühere, übertragene Fassung derselben Website
    /// (CLOUD-014).
    pub(super) fn forget_if_superseded(&self, entry: &JournalEntry) -> Result<(), SendError> {
        if entry.is_unfinished() {
            return Ok(());
        }
        let journal = self.journal();
        let versions =
            journal.for_website(&entry.account_id, &entry.website_id, &entry.crawl_id())?;
        let earlier = versions.iter().any(|e| {
            e.key != entry.key
                && !e.gone
                && e.state
                    .as_ref()
                    .is_some_and(|s| s.is_transferred() && *s != UploadState::Failed)
        });
        if earlier {
            journal.remove(&entry.key)?;
        }
        Ok(())
    }

    pub(super) fn put(&self, entry: &mut JournalEntry) -> Result<(), SendError> {
        entry.updated_at = self.now();
        Ok(self.journal().put(entry)?)
    }

    pub(super) fn drop_package(&self, entry: &mut JournalEntry) {
        if let Some(path) = entry.package.take() {
            remove_package(&path);
        }
    }

    /// Je Crawl und Website eine Datei. Der Name beginnt mit der Crawl-ID (`remove_orphans`); die Kennungen des Dienstes gehen nur
    /// als Prüfsumme ein, weil sie Zeichen enthalten dürfen, die Dateinamen nicht erlauben.
    fn package_path(&self, crawl_id: &CrawlId, account_id: &str, website_id: &str) -> PathBuf {
        let target = os_store::meta::sha256_hex(&format!("{account_id}\n{website_id}"));
        self.0
            .temp
            .join(format!("{crawl_id}.{}{PACKAGE}", &target[..16]))
    }

    fn lock_crawl(&self, crawl_id: &CrawlId) -> Result<Arc<Held>, SendError> {
        self.try_lock_crawl(crawl_id)?
            .map(Arc::new)
            .ok_or(SendError::AlreadySending)
    }

    pub(super) fn try_lock_crawl(&self, crawl_id: &CrawlId) -> Result<Option<Held>, SendError> {
        Ok(self.0.locks.try_acquire(&format!("crawl-{crawl_id}"))?)
    }
}

/// Anmeldung aus dem Manifest der Kopie (Zuordnung nach Abschnitt F, F2).
fn announcement(copy: &PreparedCopy, facts: &UploadFacts) -> Result<UploadRequest, SendError> {
    let value = |key: &str| {
        copy.manifest
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v.as_deref())
            .ok_or(SendError::Internal("Manifest der Kopie unvollständig"))
    };
    let invalid = |_| SendError::Internal("Manifest der Kopie ungültig");
    let number = |key: &str| {
        value(key)?
            .parse::<u64>()
            .map_err(|_| SendError::Internal("Manifest der Kopie ungültig"))
    };
    let small = |key: &str| {
        number(key)?
            .try_into()
            .map_err(|_| SendError::Internal("Manifest der Kopie ungültig"))
    };
    let crawl_id: CrawlId = value("crawl_id")?.parse().map_err(invalid)?;
    if crawl_id != facts.crawl_id {
        return Err(SendError::Internal("Die Crawl-Datei wurde ausgetauscht"));
    }
    Ok(UploadRequest {
        encoding: UPLOAD_ENCODING.into(),
        unpacked_bytes: copy.unpacked_bytes,
        size_bytes: copy.size_bytes,
        sha256: copy.sha256.clone(),
        content_sha256: copy.content_sha256.clone(),
        scope: UPLOAD_SCOPE.into(),
        manifest: UploadManifest {
            format: value("format")?.into(),
            read_api_version: small("read_api_version")?,
            schema_version: small("schema_version")?,
            app_version: env!("CARGO_PKG_VERSION").into(),
            crawl_id,
            start_url: value("start_url")?.into(),
            final_url: facts.final_url.as_deref().map(without_userinfo),
            started_at: Timestamp::from_db(value("started_at")?).map_err(invalid)?,
            finished_at: Timestamp::from_db(value("ended_at")?).map_err(invalid)?,
            url_count: number("urls_total")?,
            state: value("state")?.into(),
        },
    })
}

/// Der Nachweis lehnt Adressen mit Zugangsdaten schon ab; die Anmeldung liest aber das Original, nicht die Kopie.
fn without_userinfo(address: &str) -> String {
    let Ok(mut url) = Url::parse(address) else {
        return address.into();
    };
    if url.username().is_empty() && url.password().is_none() {
        return address.into();
    }
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.into()
}

fn older_than_keep(entry: &JournalEntry, now: Timestamp) -> bool {
    now.0 >= entry.created_at.plus(KEEP).0
}

fn as_clock(clock: &Arc<dyn FlowClock>) -> &dyn Clock {
    clock.as_ref()
}

/// Entfernt die Kopie und Reste ihres Baus.
fn remove_package(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let name = name.to_string_lossy();
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if file.file_name().to_string_lossy().starts_with(&*name) {
            if let Err(e) = std::fs::remove_file(file.path()) {
                tracing::warn!(error = %e.kind(), "Zwischendatei des evnxt-Uploads nicht entfernt");
            }
        }
    }
}

/// Entfernt die fertige Kopie, solange kein Journaleintrag sie übernommen hat.
struct Package(Option<PathBuf>);

impl Package {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            remove_package(path);
        }
    }
}

struct CancelOnDrop(CancelToken);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

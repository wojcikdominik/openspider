//! Vorgänge im Hintergrund und Verlauf (CLOUD-010, CLOUD-012 bis CLOUD-014). Höchstens ein Vorgang je Crawl; über Prozesse hinweg
//! sorgt die Sperre in `os_integrations::evnxt` dafür.
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use os_integrations::evnxt::{
    openable_report, rules, Confirmation, ConsentSource, Control, Discarded, Evnxt, Halt, Phase,
    ResumeOrder, SendError, SendOrder, SendOutcome, SendStatus, Standing, WatchEnd,
};
use os_model::evnxt::{FailReason, UploadLimits, UploadState};
use os_model::CrawlId;
use os_store::registry::evnxt::{crawl_config, JournalEntry, SendWish};
use os_store::share::{Assessment, KnownSecret};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use super::{blocking, errors, secrets, website, Shared, CANCEL_BUDGET};
use crate::dto::*;
use crate::runtime::error::{internal, store_error};

/// Ein Vorgang dieser Sitzung; bleibt nach seinem Ende für die Anzeige stehen, bis der Crawl erneut gesendet wird.
pub(super) struct Sending {
    pub account_id: String,
    website_id: String,
    confirmed: BTreeSet<Confirmation>,
    control: Control,
    task: JoinHandle<()>,
    /// Schließt mit dem Ende der Aufgabe, auch bei einem Abbruch von außen.
    ended: watch::Receiver<()>,
    outcome: Option<Outcome>,
}

struct Outcome {
    state: EvnxtSendState,
    halted: Option<EvnxtHalt>,
    error: Option<CmdError>,
}

impl Sending {
    fn is_running(&self) -> bool {
        self.outcome.is_none() && !self.task.is_finished()
    }
}

/// Abfrage gesendeter Uploads (CLOUD-013).
#[derive(Default)]
pub(super) struct Watching {
    task: Option<JoinHandle<()>>,
    /// Während des Laufs kam ein Upload hinzu.
    again: bool,
    /// 401 oder 403: keine Abfrage bis zum nächsten Verbinden.
    pub blocked: bool,
}

/// Was ein Vorgang tun soll.
struct Job {
    crawl: CrawlId,
    account_id: String,
    /// `None`: Der Crawl ist gelöscht; nur die vorhandene Kopie lässt sich fortsetzen.
    file: Option<PathBuf>,
    website_id: String,
    confirmed: BTreeSet<Confirmation>,
    resume: bool,
}

struct Failure {
    error: Box<CmdError>,
    halt: Option<Halt>,
}

impl From<SendError> for Failure {
    fn from(e: SendError) -> Self {
        Failure {
            error: Box::new(errors::send(&e)),
            halt: match e {
                SendError::Halted(halt) => Some(halt),
                _ => None,
            },
        }
    }
}

impl From<CmdError> for Failure {
    fn from(error: CmdError) -> Self {
        Failure {
            error: Box::new(error),
            halt: None,
        }
    }
}

fn code(error: &CmdError) -> Option<&str> {
    error.args.get("code").and_then(|c| c.as_str())
}

pub(super) fn confirmations(given: Vec<EvnxtConfirmation>) -> BTreeSet<Confirmation> {
    given
        .into_iter()
        .map(|c| match c {
            EvnxtConfirmation::Login => Confirmation::Login,
            EvnxtConfirmation::PrivateAddress => Confirmation::PrivateAddress,
            EvnxtConfirmation::SiteCookies => Confirmation::SiteCookies,
            EvnxtConfirmation::OwnHeaders => Confirmation::OwnHeaders,
        })
        .collect()
}

impl Shared {
    // -----------------------------------------------------------------------------------------------------------
    // Sendedialog

    /// Alles für den Dialog. Ist der Crawl nicht sendbar, geht keine Anfrage hinaus.
    pub(crate) async fn prepare(
        self: &Arc<Self>,
        crawl: CrawlId,
        file: PathBuf,
    ) -> Result<EvnxtSendPreview, CmdError> {
        let clock = self.clock.clone();
        let found =
            blocking(move || rules::inspect(&file, clock.as_ref()).map_err(|e| errors::send(&e)))
                .await?;
        let facts = found.facts;
        let reason = match found.assessment {
            Assessment::Sendable => None,
            Assessment::NotSendable(reason) => Some(reason),
        };
        let mut preview = EvnxtSendPreview {
            crawl_id: crawl.to_string(),
            name: facts.name.clone(),
            start_url: facts
                .start_url
                .as_deref()
                .map(os_url::redact::without_userinfo),
            final_url: facts.final_url.clone(),
            started_at: facts.started_at.map(|t| t.to_db()),
            ended_at: facts.ended_at.map(|t| t.to_db()),
            urls: facts.urls_total,
            urls_crawled: facts.urls_crawled,
            incomplete: facts.incomplete,
            sensitive_urls: facts.sensitive_urls,
            estimated_bytes: rules::estimated_bytes(&facts),
            not_sendable: reason.map(errors::not_sendable),
            offers_restart: reason.is_some_and(rules::offers_restart),
            confirmations: rules::required_confirmations(&facts)
                .into_iter()
                .map(errors::confirmation)
                .collect(),
            account: self.state().account.clone(),
            max_bytes: None,
            websites: Vec::new(),
            preselected: None,
            consent_granted: false,
            account_error: None,
        };
        if reason.is_some() {
            return Ok(preview);
        }
        let info = match self.refresh().await {
            Ok(info) => info,
            Err(e) => {
                preview.account_error = Some(e);
                return Ok(preview);
            }
        };
        preview.account = self.state().account.clone();
        preview.max_bytes = UploadLimits::reported(info.uploads.max_bytes);
        preview.consent_granted = self.consent_granted(info.account.id.clone()).await?;
        let candidates = rules::candidates(&facts, &info.websites);
        preview.preselected = candidates
            .preselected
            .map(|i| candidates.matching[i].id.clone());
        let shared = self.clone();
        preview.websites = blocking(move || {
            let evnxt = shared.evnxt()?;
            let journal = evnxt.journal();
            let rows: Result<Vec<_>, CmdError> = candidates
                .matching
                .iter()
                .map(|w| {
                    let counted = journal
                        .is_counted(&info.account.id, &w.id, &facts.crawl_id)
                        .map_err(|e| store_error(&e))?;
                    Ok(EvnxtCandidateDto {
                        website: website(w),
                        quota_blocked: rules::quota_blocks(w, counted),
                    })
                })
                .collect();
            rows
        })
        .await?;
        Ok(preview)
    }

    // -----------------------------------------------------------------------------------------------------------
    // Starten und steuern

    pub(crate) async fn send(
        self: &Arc<Self>,
        args: EvnxtSendArgs,
        crawl: CrawlId,
        file: PathBuf,
    ) -> Result<EvnxtSendDto, CmdError> {
        let account = self.require_account(&args.account_id)?;
        if !account.can_send {
            return Err(errors::send(&SendError::ScopeMissing));
        }
        if !self.consent_granted(account.id.clone()).await? {
            return Err(errors::send(&SendError::ConsentMissing));
        }
        self.launch(Job {
            crawl,
            account_id: account.id,
            file: Some(file),
            website_id: args.website_id,
            confirmed: confirmations(args.confirmed),
            resume: false,
        })
    }

    /// „Senden fortsetzen“. Fehlt die lokale Kopie oder ist sie verändert, wird neu gebaut.
    pub(crate) async fn resume(
        self: &Arc<Self>,
        args: EvnxtResumeArgs,
        crawl: CrawlId,
        file: Option<PathBuf>,
    ) -> Result<EvnxtSendDto, CmdError> {
        let account = self
            .state()
            .account
            .clone()
            .ok_or_else(errors::not_connected)?;
        let (shared, website_id) = (self.clone(), args.website_id.clone());
        let (entry, wish) = blocking(move || {
            let evnxt = shared.evnxt()?;
            let journal = evnxt.journal();
            let entry = journal
                .for_crawl(&crawl)
                .map_err(|e| store_error(&e))?
                .into_iter()
                .find(|e| e.package.is_some() && e.website_id == website_id);
            let wish = find_wish(&evnxt_wishes(&journal)?, &crawl, &website_id);
            Ok((entry, wish))
        })
        .await?;
        if entry.as_ref().is_some_and(|e| e.account_id != account.id) {
            return Err(errors::other_account());
        }
        if entry.is_none() && wish.is_none() {
            return Err(errors::send(&SendError::NothingToResume));
        }
        let confirmed = match args.confirmed {
            Some(given) => confirmations(given),
            None => self
                .state()
                .sends
                .get(&crawl)
                .filter(|s| s.website_id == args.website_id)
                .map(|s| s.confirmed.clone())
                .unwrap_or_default(),
        };
        self.launch(Job {
            crawl,
            account_id: account.id,
            file,
            website_id: args.website_id,
            confirmed,
            resume: true,
        })
    }

    fn launch(self: &Arc<Self>, job: Job) -> Result<EvnxtSendDto, CmdError> {
        let crawl = job.crawl;
        let observer = Arc::downgrade(self);
        let website_id = job.website_id.clone();
        let control = Control::new(move |_| {
            if let Some(shared) = observer.upgrade() {
                shared.progressed();
            }
        });
        {
            let mut state = self.state();
            // Zwischen Prüfung und Start kann getrennt oder ein anderes Konto verbunden worden sein.
            if state.account.as_ref().map(|a| &a.id) != Some(&job.account_id) {
                return Err(errors::not_connected());
            }
            if state.sends.get(&crawl).is_some_and(Sending::is_running) {
                return Err(errors::already_sending());
            }
            let (alive, ended) = watch::channel(());
            let sending = Sending {
                account_id: job.account_id.clone(),
                website_id: job.website_id.clone(),
                confirmed: job.confirmed.clone(),
                control: control.clone(),
                task: self.handle.spawn({
                    let (shared, control) = (self.clone(), control.clone());
                    async move {
                        let _alive = alive;
                        shared.work(job, &control).await;
                    }
                }),
                ended,
                outcome: None,
            };
            state.sends.insert(crawl, sending);
        }
        self.changed();
        Ok(dto(&crawl, website_id, &control.status(), None))
    }

    async fn work(self: Arc<Self>, job: Job, control: &Control) {
        let (crawl, website_id, file) = (job.crawl, job.website_id.clone(), job.file.clone());
        let earlier = self.note_wish(&job).await;
        let result = self.run(job, control).await;
        self.settle_wish(crawl, website_id, earlier, &result).await;
        if let Some(file) = file {
            self.forget_if_deleted(crawl, file).await;
        }
        let sent = result.is_ok();
        let outcome = match result {
            Ok(SendOutcome::Sent(_)) => Outcome {
                state: EvnxtSendState::Sent,
                halted: None,
                error: None,
            },
            Ok(SendOutcome::AlreadyThere(_)) => Outcome {
                state: EvnxtSendState::AlreadyThere,
                halted: None,
                error: None,
            },
            Err(Failure { error, .. }) if error.code == ErrorCode::Cancelled => Outcome {
                state: EvnxtSendState::Cancelled,
                halted: None,
                error: None,
            },
            Err(Failure { error, halt }) => Outcome {
                state: match halt {
                    Some(_) => EvnxtSendState::Halted,
                    None => EvnxtSendState::Failed,
                },
                halted: halt.as_ref().map(errors::halt),
                error: Some(*error),
            },
        };
        if let Some(sending) = self.state().sends.get_mut(&crawl) {
            sending.outcome = Some(outcome);
        }
        self.changed();
        if sent {
            self.reload();
            self.start_watch();
        }
    }

    async fn run(self: &Arc<Self>, job: Job, control: &Control) -> Result<SendOutcome, Failure> {
        let connection = self.open().await?;
        let shared = self.clone();
        let evnxt = blocking(move || shared.evnxt()).await?;
        if job.resume {
            let order = ResumeOrder {
                crawl_id: job.crawl,
                website_id: job.website_id.clone(),
                consent: ConsentSource::Stored,
                max_halt: None,
                rebuild: None,
            };
            match evnxt.resume(&connection, order, control).await {
                Err(SendError::CopyLost | SendError::NothingToResume) if job.file.is_some() => {}
                other => return Ok(other?),
            }
        }
        let Some(file) = job.file else {
            return Err(SendError::NothingToResume.into());
        };
        let secrets = self.known_secrets(file.clone()).await?;
        let order = SendOrder {
            file,
            account_id: job.account_id,
            website_id: job.website_id,
            secrets,
            confirmed: job.confirmed,
            ask_about_cookies: true,
            consent: ConsentSource::Stored,
            wait_if_busy: true,
            max_halt: None,
        };
        if control.is_cancelled() {
            return Err(SendError::Cancelled.into());
        }
        Ok(evnxt.send(&connection, order, control).await?)
    }

    async fn known_secrets(&self, file: PathBuf) -> Result<Vec<KnownSecret>, CmdError> {
        let sources = secrets::Sources {
            store: self.store.clone(),
            api: self.api.clone(),
            ai: self.ai.clone(),
            network: self.settings.get().network,
            settings_dir: self.settings_dir.clone(),
        };
        blocking(move || {
            let config = crawl_config(&file).map_err(|e| errors::send(&e.into()))?;
            sources.collect(&config).map_err(|e| errors::send(&e))
        })
        .await
    }

    /// Bricht einen Vorgang ab; ohne laufenden Vorgang ohne Wirkung.
    pub(crate) fn cancel(&self, crawl: &CrawlId) {
        if let Some(control) = self.running(crawl) {
            control.cancel();
        }
    }

    /// „Jetzt fortsetzen“ eines Vorgangs, der angehalten auf den nächsten Versuch wartet.
    pub(crate) fn retry_now(&self, crawl: &CrawlId) -> Result<(), CmdError> {
        self.running(crawl)
            .ok_or_else(|| errors::send(&SendError::NothingToResume))?
            .retry_now();
        Ok(())
    }

    /// Antwort auf die Rückfrage zu Cookie- und Header-Werten; „Nein“ bricht ab.
    pub(crate) fn answer(&self, crawl: &CrawlId, send: bool) -> Result<(), CmdError> {
        let control = self
            .running(crawl)
            .ok_or_else(|| errors::send(&SendError::NothingToResume))?;
        if send {
            control.answer(true);
        } else {
            control.cancel();
        }
        Ok(())
    }

    fn running(&self, crawl: &CrawlId) -> Option<Control> {
        self.state()
            .sends
            .get(crawl)
            .filter(|s| s.is_running())
            .map(|s| s.control.clone())
    }

    /// „Verwerfen“, auch eines laufenden Vorgangs oder eines Uploads eines anderen Kontos.
    pub(crate) async fn discard(
        self: &Arc<Self>,
        crawl: CrawlId,
        website_id: String,
    ) -> Result<EvnxtDiscardResult, CmdError> {
        self.cancel_only(|id, s| *id == crawl && s.website_id == website_id)
            .await;
        let sent = matches!(
            self.state()
                .sends
                .get(&crawl)
                .filter(|s| s.website_id == website_id)
                .and_then(|s| s.outcome.as_ref()),
            Some(Outcome {
                state: EvnxtSendState::Sent,
                ..
            })
        );
        // Ohne Verbindung folgt die Abbruchmeldung beim nächsten Kontakt.
        let connection = self.open().await.ok();
        let shared = self.clone();
        let evnxt = blocking(move || shared.evnxt()).await?;
        let discarded = evnxt
            .discard(connection.as_ref(), &crawl, Some(&website_id))
            .await
            .map_err(|e| errors::send(&e))?;
        let website = website_id.clone();
        with_journal(evnxt, move |journal| {
            remove_wishes(journal, &crawl, &website)
        })
        .await?;
        {
            let mut state = self.state();
            if state
                .sends
                .get(&crawl)
                .is_some_and(|s| s.website_id == website_id)
            {
                state.sends.remove(&crawl);
            }
        }
        self.changed();
        Ok(EvnxtDiscardResult {
            already_transferred: sent || discarded == Discarded::AlreadyTransferred,
        })
    }

    pub(super) fn signal_cancel(&self, which: impl Fn(&Sending) -> bool) {
        for sending in self.state().sends.values() {
            if sending.is_running() && which(sending) {
                sending.control.cancel();
            }
        }
    }

    /// Bricht passende Vorgänge ab und wartet, bis sie aufgeräumt haben.
    pub(super) async fn cancel_sends(&self, which: impl Fn(&Sending) -> bool) {
        self.cancel_only(|_, s| which(s)).await;
    }

    async fn cancel_only(&self, which: impl Fn(&CrawlId, &Sending) -> bool) {
        let running: Vec<_> = self
            .state()
            .sends
            .iter()
            .filter(|(id, s)| s.is_running() && which(id, s))
            .map(|(id, s)| {
                s.control.cancel();
                (*id, s.ended.clone(), s.task.abort_handle())
            })
            .collect();
        let deadline = tokio::time::Instant::now() + CANCEL_BUDGET;
        for (id, mut ended, task) in running {
            if tokio::time::timeout_at(deadline, until_ended(&mut ended))
                .await
                .is_err()
            {
                // Die Kopie ist schon entfernt und der Abbruch vorgemerkt; nur die Antwort des Dienstes fehlt.
                task.abort();
                until_ended(&mut ended).await;
                self.drop_unfinished(&id);
            }
        }
    }

    fn drop_unfinished(&self, id: &CrawlId) {
        let mut state = self.state();
        if state.sends.get(id).is_some_and(|s| s.outcome.is_none()) {
            state.sends.remove(id);
        }
    }

    pub(super) async fn stop_for_quit(&self, budget: Duration) {
        let stopped: Vec<_> = {
            let mut state = self.state();
            for task in [state.watching.task.take(), state.reload.take()]
                .into_iter()
                .flatten()
            {
                task.abort();
            }
            state
                .sends
                .iter()
                .filter(|(_, s)| s.is_running())
                .map(|(id, s)| {
                    s.task.abort();
                    (*id, s.ended.clone())
                })
                .collect()
        };
        let deadline = tokio::time::Instant::now() + budget;
        for (id, mut ended) in stopped {
            let _ = tokio::time::timeout_at(deadline, until_ended(&mut ended)).await;
            self.drop_unfinished(&id);
            self.changed();
        }
    }

    pub(super) fn abort_tasks(&self) {
        let state = self.state();
        for sending in state.sends.values() {
            sending.task.abort();
        }
        for task in [&state.watching.task, &state.startup, &state.reload]
            .into_iter()
            .flatten()
        {
            task.abort();
        }
    }

    pub(crate) fn sends(&self) -> Vec<EvnxtSendDto> {
        let mut sends: Vec<EvnxtSendDto> = self
            .state()
            .sends
            .iter()
            .map(|(id, s)| {
                if s.outcome.is_none() && s.task.is_finished() {
                    // Nur nach einem Programmfehler in der Aufgabe.
                    let lost = Outcome {
                        state: EvnxtSendState::Failed,
                        halted: None,
                        error: Some(internal("evnxt.send", "Vorgang unerwartet beendet")),
                    };
                    return dto(id, s.website_id.clone(), &s.control.status(), Some(&lost));
                }
                dto(
                    id,
                    s.website_id.clone(),
                    &s.control.status(),
                    s.outcome.as_ref(),
                )
            })
            .collect();
        // Kennungen sind zeitlich sortierbar; die Anzeige springt so nicht.
        sends.sort_by(|a, b| a.crawl_id.cmp(&b.crawl_id));
        sends
    }

    // -----------------------------------------------------------------------------------------------------------
    // Vermerk „Senden ausstehend“ (CLOUD-015, Nachtrag 22.12.2026)

    /// Vermerkt den Wunsch vor dem ersten Schritt: Endet die App während des Baus, bleibt er sichtbar. Liefert den vorigen.
    async fn note_wish(self: &Arc<Self>, job: &Job) -> Option<SendWish> {
        let wish = SendWish {
            crawl_id: job.crawl,
            website_id: job.website_id.clone(),
            requested_at: self.clock.now(),
            error_code: None,
        };
        let shared = self.clone();
        let noted = blocking(move || {
            let evnxt = shared.evnxt()?;
            let journal = evnxt.journal();
            let earlier = find_wish(&evnxt_wishes(&journal)?, &wish.crawl_id, &wish.website_id);
            journal.put_wish(&wish).map_err(|e| store_error(&e))?;
            Ok(earlier)
        })
        .await;
        noted.unwrap_or_else(|e| {
            tracing::warn!(error = %e.message_key, "Wunsch zu senden nicht vermerkt");
            None
        })
    }

    async fn settle_wish(
        self: &Arc<Self>,
        crawl: CrawlId,
        website_id: String,
        earlier: Option<SendWish>,
        result: &Result<SendOutcome, Failure>,
    ) {
        /// Was mit dem Vermerk geschieht.
        enum Wish {
            Remove,
            Restore,
            Keep(Option<String>),
        }
        let action = match result {
            Ok(_) => Wish::Remove,
            Err(f) if f.error.code == ErrorCode::Cancelled => Wish::Remove,
            Err(f) => match code(&f.error) {
                // Ein anderer Prozess sendet diesen Crawl; der Vermerk ist seine Sache.
                Some("already_sending") => Wish::Restore,
                // Ein nicht sendbarer Crawl steht nicht aus.
                Some("source_not_stored" | "crawl_not_finished" | "nothing_to_resume") => {
                    Wish::Remove
                }
                other => Wish::Keep(other.map(Into::into)),
            },
        };
        let shared = self.clone();
        let settled = blocking(move || {
            let evnxt = shared.evnxt()?;
            let journal = evnxt.journal();
            match (action, earlier) {
                (Wish::Restore, Some(wish)) => journal.put_wish(&wish),
                (Wish::Keep(error_code), _) => {
                    match find_wish(&evnxt_wishes(&journal)?, &crawl, &website_id) {
                        Some(wish) => journal.put_wish(&SendWish { error_code, ..wish }),
                        None => Ok(()),
                    }
                }
                _ => remove_wishes(&journal, &crawl, &website_id),
            }
            .map_err(|e| store_error(&e))
        })
        .await;
        if let Err(e) = settled {
            tracing::warn!(error = %e.message_key, "Vermerk zum Senden nicht aktualisiert");
        }
    }

    /// Wurde der Crawl während des Sendens gelöscht, verschwindet auch der Verlauf dieses Uploads (CLOUD-013); der Upload selbst
    /// bleibt in evnxt.
    async fn forget_if_deleted(self: &Arc<Self>, crawl: CrawlId, file: PathBuf) {
        if file.exists() {
            return;
        }
        // Nur in diesem seltenen Fall die `App`: Verschoben ist nicht gelöscht, und das weiß die Verwaltung.
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let known = crate::commands::crawls::path_of(&app, crawl).await;
        drop(app);
        if !known.is_err_and(|e| e.code == ErrorCode::NotFound) {
            return;
        }
        let connection = self.open().await.ok();
        let shared = self.clone();
        let Ok(evnxt) = blocking(move || shared.evnxt()).await else {
            return;
        };
        let _ = evnxt.discard(connection.as_ref(), &crawl, None).await;
        let _ = with_journal(evnxt, move |journal| {
            for entry in journal.for_crawl(&crawl)? {
                if !entry.is_unfinished() {
                    journal.remove(&entry.key)?;
                }
            }
            for wish in journal.wishes()?.iter().filter(|w| w.crawl_id == crawl) {
                journal.remove_wish(&crawl, &wish.website_id)?;
            }
            Ok(())
        })
        .await;
    }

    // -----------------------------------------------------------------------------------------------------------
    // Verlauf (CLOUD-013)

    pub(crate) async fn uploads(self: &Arc<Self>) -> Result<Vec<EvnxtUploadDto>, CmdError> {
        let (running, account) = {
            let state = self.state();
            // Je Crawl läuft höchstens ein Vorgang; er gehört nur zum Eintrag seiner Website.
            let running: HashMap<CrawlId, (String, SendStatus)> = state
                .sends
                .iter()
                .filter(|(_, s)| s.is_running())
                .map(|(id, s)| (*id, (s.website_id.clone(), s.control.status())))
                .collect();
            (running, state.account.as_ref().map(|a| a.id.clone()))
        };
        let shared = self.clone();
        let (rows, open) = blocking(move || {
            if !shared.has_data() && !shared.root.join(".registry.sqlite").is_file() {
                return Ok((Vec::new(), false));
            }
            let base = shared.service_base()?;
            let evnxt = shared.evnxt()?;
            let (history, wishes) = {
                let journal = evnxt.journal();
                (
                    journal.history().map_err(|e| store_error(&e))?,
                    evnxt_wishes(&journal)?,
                )
            };
            let report = |e: &JournalEntry| {
                e.is_ready()
                    && e.report_url
                        .as_deref()
                        .is_some_and(|url| openable_report(url, &base).is_some())
            };
            let mut open = false;
            let mut rows: Vec<EvnxtUploadDto> = Vec::new();
            for item in &history {
                let entry = &item.current;
                let own = account.as_ref() == Some(&entry.account_id);
                let status = running
                    .get(&entry.crawl_id())
                    .filter(|(website, _)| own && *website == entry.website_id)
                    .map(|(_, status)| status);
                let standing = Standing::of(entry, status);
                // Mit `reason` stammt der Text vom Dienst, sonst von der App.
                let from_service = entry.state == Some(UploadState::Failed)
                    && entry
                        .reason
                        .as_ref()
                        .is_some_and(|r| *r != FailReason::ChecksumMismatch);
                let resumable = status.is_none() && standing == Standing::Halted;
                open |= own
                    && !entry.gone
                    && entry
                        .state
                        .as_ref()
                        .is_some_and(|s| s.is_transferred() && !s.is_final());
                rows.push(EvnxtUploadDto {
                    crawl_id: entry.crawl_id().to_string(),
                    standing: standing_dto(standing),
                    account_name: Some(entry.account_name.clone()),
                    own_account: own,
                    website_id: entry.website_id.clone(),
                    website_domain: Some(entry.website_domain.clone()),
                    sent_at: Some(entry.created_at.to_db()),
                    updated_at: Some(entry.updated_at.to_db()),
                    reason: entry
                        .reason
                        .as_ref()
                        .filter(|_| entry.state == Some(UploadState::Failed))
                        .map(|r| r.as_str().into()),
                    message: entry.detail.clone().filter(|_| from_service),
                    detail: entry.detail.clone().filter(|_| !from_service),
                    can_resume: resumable && own,
                    can_discard: resumable,
                    has_report: report(entry),
                    has_previous_report: item.previous_ready.as_ref().is_some_and(report),
                    pending: None,
                });
            }
            let find = |rows: &[EvnxtUploadDto], id: &CrawlId, website: &str| {
                let id = id.to_string();
                rows.iter().position(|r| {
                    r.crawl_id == id
                        && is_same_website(website, &r.website_id, r.website_domain.as_deref())
                })
            };
            for (id, (website, status)) in &running {
                let shown = rows.iter().any(|r| {
                    r.own_account && r.website_id == *website && r.crawl_id == id.to_string()
                });
                if !shown {
                    let standing = match status.halted {
                        Some(_) => EvnxtStanding::Halted,
                        None => EvnxtStanding::Transferring,
                    };
                    rows.push(bare(id, website, standing));
                }
            }
            for wish in &wishes {
                let busy = running
                    .get(&wish.crawl_id)
                    .is_some_and(|(website, _)| *website == wish.website_id);
                if busy {
                    continue;
                }
                let at = find(&rows, &wish.crawl_id, &wish.website_id).unwrap_or_else(|| {
                    rows.push(bare(
                        &wish.crawl_id,
                        &wish.website_id,
                        EvnxtStanding::Pending,
                    ));
                    rows.len() - 1
                });
                rows[at].can_discard = true;
                rows[at].pending = Some(EvnxtPendingDto {
                    requested_at: wish.requested_at.to_db(),
                    error_code: wish.error_code.clone(),
                });
            }
            Ok((rows, open))
        })
        .await?;
        if open {
            // Auch die CLI kann inzwischen gesendet haben.
            self.start_watch();
        }
        Ok(rows)
    }

    /// Adresse der Auswertung nach der Prüfung aus CLOUD-013 (`https`, Diensthost, ohne Userinfo).
    pub(crate) async fn report(
        self: &Arc<Self>,
        crawl: CrawlId,
        website_id: String,
        previous: bool,
    ) -> Result<String, CmdError> {
        let shared = self.clone();
        blocking(move || {
            let base = shared.service_base()?;
            let evnxt = shared.evnxt()?;
            let history = evnxt.journal().history().map_err(|e| store_error(&e))?;
            let address = history
                .into_iter()
                .find(|h| h.current.crawl_id() == crawl && h.current.website_id == website_id)
                .and_then(|h| match previous {
                    true => h.previous_ready,
                    false => Some(h.current),
                })
                .filter(JournalEntry::is_ready)
                .and_then(|e| e.report_url)
                .ok_or_else(|| errors::coded(ErrorCode::NotFound, "no_report"))?;
            openable_report(&address, &base)
                .map(String::from)
                .ok_or_else(|| errors::coded(ErrorCode::Permission, "report_address_refused"))
        })
        .await
    }

    pub(super) fn start_watch(self: &Arc<Self>) {
        let mut state = self.state();
        if state.watching.blocked || state.account.is_none() {
            return;
        }
        if state
            .watching
            .task
            .as_ref()
            .is_some_and(|t| !t.is_finished())
        {
            state.watching.again = true;
            return;
        }
        state.watching.again = false;
        let shared = self.clone();
        state.watching.task = Some(self.handle.spawn(async move {
            loop {
                let halted = shared.watch_once().await;
                let mut state = shared.state();
                state.watching.blocked |= halted;
                if halted || !std::mem::take(&mut state.watching.again) {
                    state.watching.task = None;
                    return;
                }
            }
        }));
    }

    /// Fragt ab, bis alle Uploads einen Endzustand haben. `true`: 401 oder 403.
    async fn watch_once(self: &Arc<Self>) -> bool {
        let Some(account) = self.state().account.as_ref().map(|a| a.id.clone()) else {
            return false;
        };
        let Ok(connection) = self.open().await else {
            return false;
        };
        let shared = self.clone();
        let Ok(evnxt) = blocking(move || shared.evnxt()).await else {
            return false;
        };
        let end = evnxt
            .watch(&connection, &account, &Control::default(), |_| {
                self.changed()
            })
            .await;
        match end {
            Ok(WatchEnd::Halted(_)) => true,
            Ok(_) => false,
            Err(e) => {
                tracing::warn!(code = e.code(), "Abfrage der evnxt-Uploads beendet");
                false
            }
        }
    }

    pub(super) async fn stop_watch(&self) {
        let (watching, reload) = {
            let mut state = self.state();
            (state.watching.task.take(), state.reload.take())
        };
        for task in [watching, reload].into_iter().flatten() {
            task.abort();
            let _ = task.await;
        }
    }
}

/// Wartet auf das Ende der Aufgabe: Sie sendet nie, ihr Ende schließt den Kanal.
async fn until_ended(ended: &mut watch::Receiver<()>) {
    while ended.changed().await.is_ok() {}
}

type Journal = os_store::registry::evnxt::EvnxtJournal;

async fn with_journal<T: Send + 'static>(
    evnxt: Evnxt,
    f: impl FnOnce(&Journal) -> Result<T, os_store::StoreError> + Send + 'static,
) -> Result<T, CmdError> {
    blocking(move || f(&evnxt.journal()).map_err(|e| store_error(&e))).await
}

fn evnxt_wishes(journal: &Journal) -> Result<Vec<SendWish>, CmdError> {
    journal.wishes().map_err(|e| store_error(&e))
}

fn find_wish(wishes: &[SendWish], crawl: &CrawlId, website_id: &str) -> Option<SendWish> {
    wishes
        .iter()
        .find(|w| w.crawl_id == *crawl && w.website_id == website_id)
        .cloned()
}

/// Ob ein Vermerk diese Website meint. Die CLI vermerkt ihre Angabe, also auch eine Domain, solange sie die ID nicht kennt.
fn is_same_website(noted: &str, id: &str, domain: Option<&str>) -> bool {
    noted == id
        || domain.is_some_and(|d| rules::host_matches(noted, d) && rules::host_matches(d, noted))
}

/// Entfernt den Vermerk einer Website, gleich ob er die ID oder die Domain nennt.
fn remove_wishes(
    journal: &Journal,
    crawl: &CrawlId,
    website_id: &str,
) -> Result<(), os_store::StoreError> {
    let domain = journal
        .for_crawl(crawl)?
        .into_iter()
        .find(|e| e.website_id == website_id)
        .map(|e| e.website_domain);
    for wish in journal.wishes()? {
        if wish.crawl_id == *crawl
            && is_same_website(&wish.website_id, website_id, domain.as_deref())
        {
            journal.remove_wish(crawl, &wish.website_id)?;
        }
    }
    Ok(())
}

fn bare(crawl: &CrawlId, website_id: &str, standing: EvnxtStanding) -> EvnxtUploadDto {
    EvnxtUploadDto {
        crawl_id: crawl.to_string(),
        standing,
        account_name: None,
        own_account: true,
        website_id: website_id.into(),
        website_domain: None,
        sent_at: None,
        updated_at: None,
        reason: None,
        message: None,
        detail: None,
        can_resume: false,
        can_discard: false,
        has_report: false,
        has_previous_report: false,
        pending: None,
    }
}

fn standing_dto(standing: Standing) -> EvnxtStanding {
    match standing {
        Standing::Pending => EvnxtStanding::Pending,
        Standing::Transferring => EvnxtStanding::Transferring,
        Standing::Halted => EvnxtStanding::Halted,
        Standing::Transferred => EvnxtStanding::Transferred,
        Standing::Processing => EvnxtStanding::Processing,
        Standing::Ready => EvnxtStanding::Ready,
        Standing::Failed => EvnxtStanding::Failed,
        Standing::Aborted => EvnxtStanding::Aborted,
        Standing::Expired => EvnxtStanding::Expired,
        Standing::Gone => EvnxtStanding::Gone,
    }
}

fn dto(
    crawl: &CrawlId,
    website_id: String,
    status: &SendStatus,
    outcome: Option<&Outcome>,
) -> EvnxtSendDto {
    EvnxtSendDto {
        crawl_id: crawl.to_string(),
        website_id,
        state: outcome.map_or(EvnxtSendState::Running, |o| o.state),
        phase: match status.phase {
            Phase::Preflight => EvnxtPhase::Preflight,
            Phase::Copy => EvnxtPhase::Copy,
            Phase::Checksum => EvnxtPhase::Checksum,
            Phase::Announce => EvnxtPhase::Announce,
            Phase::Transfer => EvnxtPhase::Transfer,
            Phase::Complete => EvnxtPhase::Complete,
        },
        done_bytes: status.done_bytes,
        total_bytes: status.total_bytes,
        halted: match outcome {
            Some(o) => o.halted.clone(),
            None => status.halted.as_ref().map(errors::halt),
        },
        waiting: outcome.is_none() && status.waiting,
        question: match outcome {
            Some(_) => Vec::new(),
            None => errors::findings(&status.question),
        },
        error: outcome.and_then(|o| o.error.clone()),
    }
}

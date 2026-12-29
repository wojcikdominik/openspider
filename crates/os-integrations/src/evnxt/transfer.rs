//! Anmelden, übertragen, abschließen (CLOUD-012, Abschnitt F). Der Client sendet je Aufruf eine Anfrage; Wiederholung,
//! Zählung und Abstände stehen hier.
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use os_model::evnxt::{
    part_count, part_range, AccountInfo, ErrorAction, ErrorCode, IdempotencyKey, UploadState,
    UploadStatus, Website,
};
use os_model::CrawlId;
use os_store::registry::evnxt::JournalEntry;

use super::client::FilePart;
use super::control::{Control, Halt, HaltReason, Phase};
use super::flow::{Evnxt, SendOutcome};
use super::lock::Held;
use super::{ConsentSource, EvnxtClient, EvnxtError, SendError};

/// Wiederholungen je Anfrage (INTEG-005), danach `angehalten`.
const MAX_RETRIES: u32 = 5;
/// Abstand der Versuche, solange angehalten ist.
const HALT_RETRY: Duration = Duration::from_secs(60);
/// So oft wird ein Teil mit falscher Prüfsumme erneut gesendet.
const MAX_RESENDS: u32 = 5;
/// So oft beginnt ein Vorgang neu (verfallen, unbekannt, widersprüchlich), bevor er aufgibt.
const MAX_ROUNDS: u32 = 3;
/// Mindestabstand zweier Abfragen desselben Uploads (F4).
pub(super) const QUERY_GAP: Duration = Duration::from_secs(30);

/// Ergebnis der Abbruchmeldung (F6).
pub(super) enum AbortResult {
    /// Gemeldet, oder der Dienst kennt den Upload nicht.
    Done,
    /// Nicht erreicht; beim nächsten Kontakt nachholen.
    Pending,
    /// Der Dienst hatte den Abschluss schon bestätigt.
    Completed(Box<UploadStatus>),
}

/// Was nach einem Schritt folgt.
enum Next {
    /// Alle Teile bestätigt.
    Complete,
    /// Der Dienst hat den Abschluss bestätigt.
    Done(UploadStatus),
    /// Es fehlen Teile laut Dienst.
    Continue(UploadStatus),
    /// Verfallen, abgebrochen oder unbekannt: neu anmelden.
    Restart,
}

impl Next {
    /// Schritt nach einer Abfrage des Zustands.
    fn after(status: Option<UploadStatus>) -> Self {
        match status {
            None => Self::Restart,
            Some(s) if s.state.is_transferred() => Self::Done(s),
            Some(s) if s.state == UploadState::Announced => Self::Continue(s),
            Some(_) => Self::Restart,
        }
    }
}

/// Zählung der Versuche einer Anfrage.
#[derive(Default)]
struct Retry {
    count: u32,
    halted_since: Option<Duration>,
}

/// Ein Vorgang mit seinem Konto.
pub(super) struct Run<'a> {
    evnxt: &'a Evnxt,
    client: &'a EvnxtClient,
    control: &'a Control,
    pub(super) account_id: String,
    consent: ConsentSource,
    max_halt: Option<Duration>,
    /// Der Dienst kann die Anmeldung kennen, auch ohne dass eine Antwort kam.
    announced: AtomicBool,
}

impl<'a> Run<'a> {
    pub(super) fn new(
        evnxt: &'a Evnxt,
        client: &'a EvnxtClient,
        control: &'a Control,
        account_id: &str,
        consent: ConsentSource,
        max_halt: Option<Duration>,
    ) -> Self {
        Self {
            evnxt,
            client,
            control,
            account_id: account_id.into(),
            consent,
            max_halt,
            announced: AtomicBool::new(false),
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // Warten und wiederholen

    async fn or_cancel<T>(&self, work: impl Future<Output = T>) -> Result<T, SendError> {
        tokio::select! {
            biased;
            () = self.control.cancelled() => Err(SendError::Cancelled),
            result = work => Ok(result),
        }
    }

    /// Eine Anfrage; ein Erfolg beendet `angehalten`.
    async fn request<T>(
        &self,
        request: impl Future<Output = Result<T, EvnxtError>>,
    ) -> Result<Result<T, EvnxtError>, SendError> {
        let result = self.or_cancel(request).await?;
        if result.is_ok() {
            self.control.update(|s| s.halted = None);
        }
        Ok(result)
    }

    /// Wiederholt, bis die Anfrage gelingt oder ein Fehler kommt, den Wiederholen nicht behebt.
    async fn repeat<T, F>(
        &self,
        mut request: impl FnMut() -> F,
    ) -> Result<Result<T, EvnxtError>, SendError>
    where
        F: Future<Output = Result<T, EvnxtError>>,
    {
        let mut retry = Retry::default();
        loop {
            match self.request(request()).await? {
                Ok(value) => return Ok(Ok(value)),
                Err(e) => {
                    if let Some(e) = self.pause(&mut retry, e).await? {
                        return Ok(Err(e));
                    }
                }
            }
        }
    }

    /// Wartet nach einem Fehler bis zum nächsten Versuch. `Some`: Wiederholen hilft nicht.
    async fn pause(
        &self,
        retry: &mut Retry,
        error: EvnxtError,
    ) -> Result<Option<EvnxtError>, SendError> {
        let clock = &self.evnxt.0.env.clock;
        let delay = match error.action() {
            ErrorAction::Retry { after } if retry.count < MAX_RETRIES => {
                let seed = clock.now().unix_millis().unsigned_abs();
                let delay = after.unwrap_or_else(|| crate::http::backoff(retry.count, seed));
                retry.count += 1;
                self.or_cancel(clock.sleep(delay)).await?;
                return Ok(None);
            }
            ErrorAction::Retry { after } => after.unwrap_or_default().max(HALT_RETRY),
            ErrorAction::HaltFor(wait) => wait,
            ErrorAction::HaltUntilReconnect => {
                return Err(SendError::Halted(Halt {
                    reason: halt_reason(&error),
                    until: None,
                }))
            }
            _ => return Ok(Some(error)),
        };
        self.halt(retry, halt_reason(&error), delay).await?;
        Ok(None)
    }

    /// `angehalten` bis zum nächsten Versuch, „Jetzt fortsetzen“ oder Abbruch.
    async fn halt(
        &self,
        retry: &mut Retry,
        reason: HaltReason,
        delay: Duration,
    ) -> Result<(), SendError> {
        let clock = &self.evnxt.0.env.clock;
        let since = *retry.halted_since.get_or_insert_with(|| clock.monotonic());
        let halt = Halt {
            reason,
            until: Some(clock.now().plus(delay)),
        };
        let waited = clock.monotonic().saturating_sub(since);
        if self.max_halt.is_some_and(|max| waited + delay > max) {
            return Err(SendError::Halted(halt));
        }
        let retry_now = self.control.retry_requested();
        self.control.update(|s| s.halted = Some(halt));
        self.or_cancel(async {
            tokio::select! {
                () = retry_now => {}
                () = clock.sleep(delay) => {}
            }
        })
        .await
    }

    /// Vor jeder Anfrage mit Crawl-Daten und vor jeder Anmeldung: Die Einwilligung gilt noch.
    pub(super) fn still_allowed(&self) -> Result<(), SendError> {
        let granted = match self.consent {
            ConsentSource::ThisCall => true,
            ConsentSource::Stored => self.evnxt.0.consent.is_granted(&self.account_id),
        };
        granted.then_some(()).ok_or(SendError::ConsentMissing)
    }

    // -----------------------------------------------------------------------------------------------------------
    // Vorprüfung

    /// Einwilligung, dann Konto und Rechte (F1).
    pub(super) async fn preflight(&self) -> Result<AccountInfo, SendError> {
        self.still_allowed()?;
        let info = self.account().await?;
        if info.account.id != self.account_id {
            return Err(SendError::OtherAccount);
        }
        if !info.can_send() {
            return Err(SendError::ScopeMissing);
        }
        Ok(info)
    }

    pub(super) async fn account(&self) -> Result<AccountInfo, SendError> {
        self.repeat(|| self.client.account())
            .await?
            .map_err(|e| match e.action() {
                ErrorAction::ServiceUnavailable => SendError::ServiceUnavailable,
                _ => e.into(),
            })
    }

    /// Wartet, bis keine andere Übertragung dieses Kontos läuft; ohne Bedienung höchstens `max_halt` (CLOUD-015).
    pub(super) async fn wait_for_account(&self) -> Result<Held, SendError> {
        let name = format!("konto-{}", os_store::meta::sha256_hex(&self.account_id));
        let clock = &self.evnxt.0.env.clock;
        let since = clock.monotonic();
        loop {
            if let Some(held) = self.evnxt.0.locks.try_acquire(&name)? {
                self.control.update(|s| s.waiting = false);
                return Ok(held);
            }
            let waited = clock.monotonic().saturating_sub(since);
            if self.max_halt.is_some_and(|max| waited >= max) {
                return Err(SendError::AccountBusy);
            }
            self.evnxt.wait_step(self.control).await?;
        }
    }

    /// Ob die lokale Kopie noch die angemeldete ist.
    pub(super) async fn package_intact(&self, entry: &JournalEntry) -> Result<bool, SendError> {
        let Some(path) = entry.package.clone() else {
            return Ok(false);
        };
        let size = entry.request.size_bytes;
        let hash = tokio::task::spawn_blocking(move || {
            if std::fs::metadata(&path)?.len() != size {
                return Ok(String::new());
            }
            os_store::meta::sha256_range(&path, 0, size)
        });
        let hash = self
            .or_cancel(hash)
            .await?
            .map_err(|_| SendError::Internal("Prüfsumme"))?;
        Ok(hash.is_ok_and(|h: String| h == entry.request.sha256))
    }

    /// Vorhandener Upload mit diesem Inhalt laut Verlauf (CLOUD-014). Ob der Dienst ihn noch hat, sagt eine Abfrage; liegt die
    /// letzte noch keine 30 s zurück, gilt der Verlauf.
    pub(super) async fn existing(
        &self,
        website: &Website,
        content: &str,
    ) -> Result<Option<JournalEntry>, SendError> {
        let known = self
            .evnxt
            .journal()
            .find_content(&self.account_id, &website.id, content)?;
        let Some(mut entry) = known else {
            return Ok(None);
        };
        let Some(id) = entry.upload_id.clone() else {
            return Ok(None);
        };
        if self.query_wait(&id).is_zero() {
            match self.query(&id, false).await? {
                Some(status) => self.record(&mut entry, &status)?,
                None => {
                    entry.gone = true;
                    self.evnxt.put(&mut entry)?;
                }
            }
        }
        let there = !entry.gone && entry.state != Some(UploadState::Failed);
        Ok(there.then_some(entry))
    }

    // -----------------------------------------------------------------------------------------------------------
    // Ablauf nach dem Journaleintrag

    /// Überträgt und räumt auf. Nur bei `angehalten` bleiben Kopie und Eintrag zum Fortsetzen.
    pub(super) async fn execute(
        &self,
        mut entry: JournalEntry,
        resumed: bool,
    ) -> Result<SendOutcome, SendError> {
        self.announced.store(resumed, Ordering::Release);
        let error = match self.transfer(&mut entry, resumed).await {
            Ok(outcome) => return Ok(outcome),
            Err(e) => e,
        };
        if matches!(error, SendError::Halted(_)) {
            entry.detail = Some(error.to_string());
            self.evnxt.put(&mut entry)?;
            return Err(error);
        }
        if entry.package.is_none() {
            // Schon abgeschlossen; der Fehler stammt aus der Verarbeitung.
            return Err(error);
        }
        match self.give_up(&mut entry, Some(&error)).await? {
            Some(outcome) => Ok(outcome),
            None => Err(error),
        }
    }

    /// Gibt einen angefangenen Upload auf: Kopie entfernen, dem Dienst melden, festhalten. `Some`, wenn der Dienst den Abschluss
    /// schon bestätigt hatte.
    pub(super) async fn give_up(
        &self,
        entry: &mut JournalEntry,
        error: Option<&SendError>,
    ) -> Result<Option<SendOutcome>, SendError> {
        self.evnxt.drop_package(entry);
        let cancelled = matches!(error, None | Some(SendError::Cancelled));
        if !cancelled {
            entry.detail = error.map(SendError::to_string);
        }
        if matches!(error, Some(SendError::ChecksumMismatch)) {
            // Der Dienst hat den Upload selbst beendet.
            entry.state = Some(UploadState::Failed);
            entry.reason = Some(os_model::evnxt::FailReason::ChecksumMismatch);
            self.evnxt.put(entry)?;
            return Ok(None);
        }
        if entry.upload_id.is_none() {
            let lost_answer =
                cancelled && error.is_some() && self.announced.load(Ordering::Acquire);
            if !lost_answer {
                return self.not_announced(entry, cancelled);
            }
            // Die Antwort auf die Anmeldung fehlt. Derselbe Wiederholungsschlüssel liefert die Kennung; gelingt das nicht sofort,
            // verfällt der Upload beim Dienst. Später wird die Anmeldung nicht wiederholt: Der Nutzer hat abgebrochen.
            self.evnxt.put(entry)?;
            match self
                .client
                .announce(&entry.website_id, &entry.key, &entry.request)
                .await
            {
                Ok(status) => entry.upload_id = Some(status.upload_id),
                Err(_) => return self.not_announced(entry, true),
            }
        }
        if !cancelled && !matches!(error, Some(SendError::ConsentMissing)) {
            entry.state = Some(UploadState::Failed);
        }
        // Vor der Anfrage festhalten: Endet der Prozess jetzt, wird die Meldung nachgeholt.
        entry.abort_pending = true;
        self.evnxt.put(entry)?;
        match self.abort(entry).await {
            AbortResult::Completed(status) => {
                self.finish(entry, &status)?;
                Ok(Some(SendOutcome::Sent(entry.clone())))
            }
            result => {
                self.evnxt.apply_abort(entry, result)?;
                Ok(None)
            }
        }
    }

    /// Der Dienst kennt den Upload nicht: nach einem Abbruch bleibt nichts, nach einem Fehler der Grund im Verlauf („Senden
    /// ausstehend“), sofern es keine frühere Fassung gibt.
    fn not_announced(
        &self,
        entry: &mut JournalEntry,
        cancelled: bool,
    ) -> Result<Option<SendOutcome>, SendError> {
        if cancelled {
            self.evnxt.journal().remove(&entry.key)?;
        } else {
            self.evnxt.put(entry)?;
            self.evnxt.forget_if_superseded(entry)?;
        }
        Ok(None)
    }

    /// Meldet den Abbruch mit je einer Anfrage, ohne zu wiederholen: Der Nutzer wartet.
    async fn abort(&self, entry: &JournalEntry) -> AbortResult {
        let Some(id) = &entry.upload_id else {
            return AbortResult::Done;
        };
        let error = match self.client.abort(id).await {
            Ok(status) if status.state.is_transferred() => {
                return AbortResult::Completed(Box::new(status))
            }
            Ok(_) => return AbortResult::Done,
            Err(e) => e,
        };
        match error.action() {
            ErrorAction::QueryStatus => {
                self.note_query(id);
                match self.client.status(id).await {
                    Ok(s) if s.state.is_transferred() => AbortResult::Completed(Box::new(s)),
                    Ok(s) if s.state != UploadState::Announced => AbortResult::Done,
                    _ => AbortResult::Pending,
                }
            }
            // Ein abgeschalteter Dienst antwortet überall mit 404.
            ErrorAction::UploadUnknown if self.client.account().await.is_ok() => AbortResult::Done,
            ErrorAction::Reject | ErrorAction::ReloadWebsites => AbortResult::Done,
            _ => AbortResult::Pending,
        }
    }

    /// Holt Abbruchmeldungen dieses Kontos nach. `held` ist der Crawl, dessen Sperre der Aufrufer schon hält.
    pub(super) async fn report_aborts(&self, held: Option<CrawlId>) -> Result<(), SendError> {
        let pending = self.evnxt.journal().unfinished()?;
        for known in pending
            .into_iter()
            .filter(|e| e.abort_pending && e.account_id == self.account_id)
        {
            let _lock = if held == Some(known.crawl_id()) {
                None
            } else {
                match self.evnxt.try_lock_crawl(&known.crawl_id())? {
                    Some(lock) => Some(lock),
                    None => continue,
                }
            };
            let fresh = self.evnxt.journal().get(&known.key)?;
            let Some(mut entry) = fresh.filter(|e| e.abort_pending) else {
                continue;
            };
            match self.or_cancel(self.abort(&entry)).await? {
                AbortResult::Completed(status) => self.finish(&mut entry, &status)?,
                AbortResult::Pending => {}
                AbortResult::Done => self.evnxt.apply_abort(&mut entry, AbortResult::Done)?,
            }
        }
        Ok(())
    }

    async fn transfer(
        &self,
        entry: &mut JournalEntry,
        resumed: bool,
    ) -> Result<SendOutcome, SendError> {
        let mut rounds = 0;
        let mut next = match (&entry.upload_id, resumed) {
            // Beim Fortsetzen einmal sofort fragen.
            (Some(id), true) => Next::after(self.query(&id.clone(), true).await?),
            _ => match self.announce(entry).await? {
                Ok(status) => Next::after(Some(status)),
                Err(existing) => return self.adopt(entry, existing).await,
            },
        };
        loop {
            next = match next {
                Next::Done(status) => {
                    self.finish(entry, &status)?;
                    if entry.state == Some(UploadState::Failed) {
                        return Err(SendError::Failed {
                            reason: entry.reason.clone(),
                            message: entry.detail.clone(),
                        });
                    }
                    return Ok(SendOutcome::Sent(entry.clone()));
                }
                Next::Continue(status) => {
                    self.record(entry, &status)?;
                    self.send_parts(entry).await?
                }
                Next::Complete => match self.complete(entry).await? {
                    Next::Continue(status) => {
                        rounds = next_round(rounds)?;
                        Next::Continue(status)
                    }
                    other => other,
                },
                Next::Restart => {
                    rounds = next_round(rounds)?;
                    self.renew(entry)?;
                    match self.announce(entry).await? {
                        Ok(status) => Next::after(Some(status)),
                        Err(existing) => return self.adopt(entry, existing).await,
                    }
                }
            };
        }
    }

    /// Neuer Wiederholungsschlüssel für dieselbe Kopie.
    fn renew(&self, entry: &mut JournalEntry) -> Result<(), SendError> {
        let old = entry.key;
        let now = self.evnxt.now();
        *entry = JournalEntry {
            key: IdempotencyKey::new(),
            upload_id: None,
            part_bytes: None,
            expires_at: None,
            confirmed_parts: Default::default(),
            state: None,
            detail: None,
            created_at: now,
            ..entry.clone()
        };
        self.announced.store(false, Ordering::Release);
        self.evnxt.put(entry)?;
        Ok(self.evnxt.journal().remove(&old)?)
    }

    /// F2. `Err`: Der Inhalt ist schon vorhanden; der Stand des vorhandenen Uploads.
    async fn announce(
        &self,
        entry: &JournalEntry,
    ) -> Result<Result<UploadStatus, UploadStatus>, SendError> {
        self.control.phase(Phase::Announce);
        let mut retry = Retry::default();
        loop {
            self.still_allowed()?;
            if self.control.is_cancelled() {
                return Err(SendError::Cancelled);
            }
            self.announced.store(true, Ordering::Release);
            let announced = self
                .client
                .announce(&entry.website_id, &entry.key, &entry.request);
            let error = match self.request(announced).await? {
                Ok(status) => return Ok(Ok(status)),
                Err(e) => e,
            };
            let EvnxtError::Service(service) = &error else {
                match self.pause(&mut retry, error).await? {
                    None => continue,
                    Some(e) => return Err(e.into()),
                }
            };
            match &service.code {
                ErrorCode::AlreadyExists => {
                    let id = service
                        .existing_upload()
                        .ok_or(EvnxtError::UnexpectedResponse)?
                        .to_string();
                    return Ok(Err(match service.state() {
                        Some(state) => UploadStatus {
                            upload_id: id,
                            website_id: Some(entry.website_id.clone()),
                            state,
                            part_bytes: None,
                            parts: None,
                            confirmed_parts: Vec::new(),
                            next_part: None,
                            expires_at: None,
                            reason: None,
                            message: None,
                            report_url: service.report_url().map(Into::into),
                        },
                        None => self.query(&id, false).await?.ok_or(SendError::Unstable)?,
                    }));
                }
                ErrorCode::QuotaExhausted => {
                    return Err(SendError::QuotaExhausted {
                        renews_at: service.renews_at(),
                    })
                }
                ErrorCode::TooLarge => {
                    let limit = service.max_bytes();
                    let (packed, unpacked) =
                        (entry.request.size_bytes, entry.request.unpacked_bytes);
                    return Err(SendError::TooLarge {
                        size: if limit.is_none_or(|l| packed > l) {
                            packed
                        } else {
                            unpacked
                        },
                        limit,
                    });
                }
                // F1 entscheidet, ob die Website unbekannt oder der Dienst abgeschaltet ist.
                code if *code != ErrorCode::DomainMismatch
                    && error.action() == ErrorAction::ReloadWebsites =>
                {
                    if self.really_unknown().await? {
                        return Err(SendError::WebsiteUnknown);
                    }
                }
                _ => {
                    if let Some(e) = self.pause(&mut retry, error).await? {
                        return Err(e.into());
                    }
                }
            }
        }
    }

    /// Übernimmt den vorhandenen Upload in den Verlauf, auch wenn ihn dieser Rechner nicht gesendet hat (CLOUD-014).
    async fn adopt(
        &self,
        entry: &mut JournalEntry,
        existing: UploadStatus,
    ) -> Result<SendOutcome, SendError> {
        self.evnxt.drop_package(entry);
        let known = self
            .evnxt
            .journal()
            .for_website(&entry.account_id, &entry.website_id, &entry.crawl_id())?
            .into_iter()
            .find(|e| e.upload_id.as_ref() == Some(&existing.upload_id));
        if let Some(mut known) = known {
            self.evnxt.journal().remove(&entry.key)?;
            known.gone = false;
            self.record(&mut known, &existing)?;
            return Ok(SendOutcome::AlreadyThere(known));
        }
        self.record(entry, &existing)?;
        Ok(SendOutcome::AlreadyThere(entry.clone()))
    }

    /// F3 für alle fehlenden Teile.
    async fn send_parts(&self, entry: &mut JournalEntry) -> Result<Next, SendError> {
        let unexpected = || SendError::from(EvnxtError::UnexpectedResponse);
        let (Some(id), Some(part_bytes), Some(path)) = (
            entry.upload_id.clone(),
            entry.part_bytes.filter(|n| *n > 0),
            entry.package.clone(),
        ) else {
            return Err(unexpected());
        };
        let size = entry.request.size_bytes;
        let total = u32::try_from(part_count(size, part_bytes)).map_err(|_| unexpected())?;
        let range = |n| part_range(size, part_bytes, n).unwrap_or((size, 0));
        let mut done: u64 = entry.confirmed_parts.iter().map(|n| range(*n).1).sum();
        self.control.phase(Phase::Transfer);
        self.control.bytes(done, Some(size));
        for n in 1..=total {
            if entry.confirmed_parts.contains(&n) {
                continue;
            }
            let (offset, len) = range(n);
            let part = FilePart {
                path: path.clone(),
                offset,
                len,
            };
            let (mut retry, mut resends, mut refused) = (Retry::default(), 0, 0);
            loop {
                self.still_allowed()?;
                let control = self.control.clone();
                let sending = self.client.upload_part(&id, n, &part, move |sent| {
                    control.bytes(done + sent, Some(size));
                });
                let error = match self.request(sending).await? {
                    Ok(status) => {
                        self.evnxt
                            .journal()
                            .confirm_part(&entry.key, n, self.evnxt.now())?;
                        entry.confirmed_parts.insert(n);
                        done += len;
                        if status.state == UploadState::Announced {
                            break;
                        }
                        return Ok(Next::after(Some(status)));
                    }
                    Err(e) => e,
                };
                match error.action() {
                    ErrorAction::ResendPart if resends < MAX_RESENDS => resends += 1,
                    ErrorAction::ResendPart => return Err(error.into()),
                    ErrorAction::UploadUnknown => {
                        if self.really_unknown().await? {
                            return Ok(Next::Restart);
                        }
                    }
                    ErrorAction::QueryStatus => {
                        refused += 1;
                        match Next::after(self.query(&id, false).await?) {
                            Next::Continue(_) if refused < MAX_ROUNDS => {}
                            Next::Continue(_) => return Err(SendError::Unstable),
                            other => return Ok(other),
                        }
                    }
                    _ => {
                        if let Some(e) = self.pause(&mut retry, error).await? {
                            return Err(e.into());
                        }
                    }
                }
            }
        }
        Ok(Next::Complete)
    }

    /// F5. Bleibt die Antwort aus, entscheidet der Zustand (F4).
    async fn complete(&self, entry: &JournalEntry) -> Result<Next, SendError> {
        let id = entry.upload_id.clone().ok_or(SendError::Unstable)?;
        self.control.phase(Phase::Complete);
        let mut retry = Retry::default();
        loop {
            self.still_allowed()?;
            let error = match self.request(self.client.complete(&id)).await? {
                Ok(status) if status.state == UploadState::Announced => {
                    return Err(EvnxtError::UnexpectedResponse.into())
                }
                Ok(status) => return Ok(Next::after(Some(status))),
                Err(e) => e,
            };
            match error.action() {
                ErrorAction::QueryStatus => {
                    return Ok(Next::after(self.query(&id, false).await?));
                }
                ErrorAction::UploadUnknown => {
                    if self.really_unknown().await? {
                        return Ok(Next::Restart);
                    }
                }
                _ => {
                    if let Some(e) = self.pause(&mut retry, error).await? {
                        return Err(e.into());
                    }
                    // Den Abstand der Abfragen hält der Abschluss ein, indem er sich dazwischen selbst wiederholt.
                    if self.query_wait(&id).is_zero() {
                        match Next::after(self.query(&id, false).await?) {
                            Next::Continue(_) => {}
                            other => return Ok(other),
                        }
                    }
                }
            }
        }
    }

    /// F4 mit Abstand; `None`: Der Dienst kennt den Upload nicht.
    async fn query(&self, id: &str, at_once: bool) -> Result<Option<UploadStatus>, SendError> {
        let mut retry = Retry::default();
        let mut wait = if at_once {
            Duration::ZERO
        } else {
            self.query_wait(id)
        };
        loop {
            if !wait.is_zero() {
                self.or_cancel(self.evnxt.0.env.clock.sleep(wait)).await?;
            }
            self.note_query(id);
            let error = match self.request(self.client.status(id)).await? {
                Ok(status) => return Ok(Some(status)),
                Err(e) => e,
            };
            if error.action() == ErrorAction::UploadUnknown {
                if self.really_unknown().await? {
                    return Ok(None);
                }
            } else if let Some(e) = self.pause(&mut retry, error).await? {
                return Err(e.into());
            }
            wait = self.query_wait(id);
        }
    }

    fn query_wait(&self, id: &str) -> Duration {
        self.evnxt.query_wait(id)
    }

    fn note_query(&self, id: &str) {
        self.evnxt.note_query(id, QUERY_GAP);
    }

    /// Ob ein 404 wirklich den Upload bzw. die Website meint. Ist der Dienst abgeschaltet, antwortet auch F1 mit 404; dann wartet
    /// der Vorgang `angehalten`, und die Anfrage ist zu wiederholen (`false`).
    async fn really_unknown(&self) -> Result<bool, SendError> {
        let mut retry = Retry::default();
        let mut waited = false;
        loop {
            let error = match self.repeat(|| self.client.account()).await? {
                Ok(info) if info.account.id != self.account_id => {
                    return Err(SendError::OtherAccount)
                }
                Ok(_) => return Ok(!waited),
                Err(e) => e,
            };
            if error.action() != ErrorAction::ServiceUnavailable {
                return Err(error.into());
            }
            waited = true;
            self.halt(&mut retry, HaltReason::ServiceOff, HALT_RETRY)
                .await?;
        }
    }

    /// Der Dienst hat den Abschluss bestätigt: erst festhalten, dann die Kopie entfernen.
    fn finish(&self, entry: &mut JournalEntry, status: &UploadStatus) -> Result<(), SendError> {
        entry.abort_pending = false;
        entry.detail = None;
        self.record(entry, status)?;
        self.evnxt.drop_package(entry);
        self.evnxt.put(entry)
    }

    fn record(&self, entry: &mut JournalEntry, status: &UploadStatus) -> Result<(), SendError> {
        apply(entry, status);
        self.evnxt.put(entry)
    }
}

/// Übernimmt eine Zustandsantwort in den Eintrag.
pub(super) fn apply(entry: &mut JournalEntry, status: &UploadStatus) {
    entry.upload_id = Some(status.upload_id.clone());
    entry.part_bytes = status.part_bytes.or(entry.part_bytes);
    entry.expires_at = status.expires_at.or(entry.expires_at);
    if status.state == UploadState::Announced {
        entry.confirmed_parts = status.confirmed_parts.iter().copied().collect();
    }
    // Gescheiterte Uploads geben das Kontingent zurück.
    entry.counted = status.state.is_transferred() && status.state != UploadState::Failed;
    entry.reason = status.reason.clone();
    if status.state == UploadState::Failed {
        entry.detail = status.message.clone();
    }
    entry.report_url = status.report_url.clone();
    entry.state = Some(status.state.clone());
}

fn next_round(rounds: u32) -> Result<u32, SendError> {
    if rounds >= MAX_ROUNDS {
        return Err(SendError::Unstable);
    }
    Ok(rounds + 1)
}

pub(super) fn halt_reason(error: &EvnxtError) -> HaltReason {
    let EvnxtError::Service(service) = error else {
        return match error.action() {
            ErrorAction::HaltUntilReconnect => HaltReason::KeyInvalid,
            _ => HaltReason::Connection,
        };
    };
    match (&service.code, service.status) {
        (ErrorCode::InsufficientScope, _) | (_, 403) => HaltReason::ScopeMissing,
        (_, 401) => HaltReason::KeyInvalid,
        (_, 429) => HaltReason::Throttled,
        _ => HaltReason::ServiceError,
    }
}

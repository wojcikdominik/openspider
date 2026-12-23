//! Stand gesendeter Uploads (CLOUD-013): Abfrage, Anzeige und Adresse der Auswertung.
use std::time::Duration;

use os_model::evnxt::{ErrorAction, UploadState};
use os_model::CrawlId;
use os_store::registry::evnxt::JournalEntry;
use url::Url;

use super::control::{Control, HaltReason, SendStatus};
use super::flow::{Evnxt, EvnxtConnection};
use super::transfer::{apply, halt_reason, Run, QUERY_GAP};
use super::{ConsentSource, SendError};

/// Anzeige eines Eintrags in der Crawl-Verwaltung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Standing {
    /// „Senden ausstehend“: gescheitert, bevor der Dienst den Upload annahm; Grund in `detail`.
    Pending,
    /// „wird übertragen“.
    Transferring,
    /// „angehalten“; „Senden fortsetzen“ und „Verwerfen“ sind möglich.
    Halted,
    /// „übertragen“.
    Transferred,
    /// „wird verarbeitet“, auch bei einem unbekannten Zustand.
    Processing,
    /// „bereit“.
    Ready,
    /// „fehlgeschlagen“.
    Failed,
    /// „abgebrochen“.
    Aborted,
    /// „verfallen“.
    Expired,
    /// „nicht mehr in evnxt“.
    Gone,
}

impl Standing {
    /// `running` ist die Anzeige eines laufenden Vorgangs dieses Crawls an diese Website, sofern es einen gibt; ein Vorgang
    /// an eine andere Website gehört nicht hierher.
    pub fn of(entry: &JournalEntry, running: Option<&SendStatus>) -> Self {
        if let Some(status) = running {
            return match status.halted {
                Some(_) => Self::Halted,
                None => Self::Transferring,
            };
        }
        if entry.gone {
            return Self::Gone;
        }
        match &entry.state {
            Some(UploadState::Received) => Self::Transferred,
            Some(UploadState::Ready) => Self::Ready,
            Some(UploadState::Failed) => Self::Failed,
            Some(UploadState::Expired) => Self::Expired,
            Some(UploadState::Processing | UploadState::Unknown(_)) => Self::Processing,
            _ if entry.package.is_some() => Self::Halted,
            Some(UploadState::Announced | UploadState::Aborted) => Self::Aborted,
            None => Self::Pending,
        }
    }
}

/// Prüft die Adresse der Auswertung vor dem Öffnen: `https`, Diensthost oder Subdomain davon, ohne Userinfo. `service` ist
/// `EvnxtClient::base`. `None`: nicht öffnen.
pub fn openable_report(address: &str, service: &Url) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    let (host, service) = (url.host_str()?, service.host_str()?);
    let own = host == service
        || host
            .strip_suffix(service)
            .is_some_and(|sub| sub.ends_with('.'));
    let plain = url.username().is_empty() && url.password().is_none();
    (url.scheme() == "https" && own && plain).then_some(url)
}

/// Ergebnis einer Abfragerunde.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PollReport {
    /// Crawls, deren Stand sich geändert hat.
    pub changed: Vec<CrawlId>,
    /// Uploads ohne Endzustand.
    pub open: usize,
    /// Zeit bis zur nächsten fälligen Abfrage.
    pub next: Duration,
}

/// Warum [`Evnxt::watch`] endete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEnd {
    /// Alle Uploads haben einen Endzustand; nach dem nächsten Senden neu starten.
    Idle,
    /// 401 oder 403: keine Abfrage bis zum nächsten Verbinden.
    Halted(HaltReason),
    /// Über [`Control::cancel`] beendet.
    Stopped,
}

impl Evnxt {
    /// Fragt offene Uploads des Kontos ab, bis alle einen Endzustand haben. Nur bei geöffneter App; `account_id` ist das
    /// verbundene Konto (F1), Uploads anderer Konten bleiben unberührt. `changed` meldet Crawls mit neuem Stand.
    pub async fn watch(
        &self,
        connection: &EvnxtConnection,
        account_id: &str,
        control: &Control,
        changed: impl Fn(&[CrawlId]) + Send,
    ) -> Result<WatchEnd, SendError> {
        loop {
            let round = tokio::select! {
                biased;
                () = control.cancelled() => return Ok(WatchEnd::Stopped),
                round = self.poll(connection, account_id) => round,
            };
            let report = match round {
                Ok(report) => report,
                Err(SendError::Halted(halt)) => return Ok(WatchEnd::Halted(halt.reason)),
                Err(e) => return Err(e),
            };
            if !report.changed.is_empty() {
                changed(&report.changed);
            }
            if report.open == 0 {
                return Ok(WatchEnd::Idle);
            }
            tokio::select! {
                biased;
                () = control.cancelled() => return Ok(WatchEnd::Stopped),
                () = self.0.env.clock.sleep(report.next.max(Duration::from_secs(1))) => {}
            }
        }
    }

    /// Eine Runde: holt Abbruchmeldungen nach und fragt jeden fälligen Upload einmal ab. Vorübergehende Fehler verschieben nur die
    /// nächste Abfrage; 401 und 403 enden mit [`SendError::Halted`].
    pub async fn poll(
        &self,
        connection: &EvnxtConnection,
        account_id: &str,
    ) -> Result<PollReport, SendError> {
        let client = &connection.client;
        let control = Control::default();
        let run = Run::new(
            self,
            client,
            &control,
            account_id,
            ConsentSource::ThisCall,
            None,
        );
        run.report_aborts(None).await?;

        let mut report = PollReport::default();
        for known in self.transferred(account_id, |s| !s.is_final())? {
            let Some(id) = known.upload_id.clone() else {
                continue;
            };
            if self.query_wait(&id).is_zero() && self.since_change(&known) >= QUERY_GAP {
                self.note_query(&id, QUERY_GAP);
                let answer = client.status(&id).await;
                let error = match answer {
                    Ok(status) => {
                        self.change(&known, &mut report, |e| apply(e, &status))?;
                        if status.state == UploadState::Ready {
                            self.check_replaced(connection, &known, &mut report).await?;
                        }
                        continue;
                    }
                    Err(e) => e,
                };
                match error.action() {
                    ErrorAction::UploadUnknown => {
                        // Ein abgeschalteter Dienst antwortet überall mit 404.
                        if client.account().await.is_ok() {
                            self.change(&known, &mut report, |e| e.gone = true)?;
                        }
                    }
                    ErrorAction::HaltUntilReconnect => {
                        return Err(SendError::Halted(super::Halt {
                            reason: halt_reason(&error),
                            until: None,
                        }))
                    }
                    ErrorAction::Retry { after: Some(wait) } | ErrorAction::HaltFor(wait) => {
                        self.note_query(&id, wait.max(QUERY_GAP));
                    }
                    _ => {}
                }
            }
        }
        let open = self.transferred(account_id, |s| !s.is_final())?;
        report.open = open.len();
        report.next = open
            .iter()
            .filter_map(|e| {
                let wait = self.query_wait(e.upload_id.as_deref()?);
                Some(wait.max(QUERY_GAP.saturating_sub(self.since_change(e))))
            })
            .min()
            .unwrap_or(QUERY_GAP);
        Ok(report)
    }

    /// Nach `ready` ersetzt die neue Fassung die vorige; der Dienst meldet für den alten Upload dann 404 (CLOUD-014).
    async fn check_replaced(
        &self,
        connection: &EvnxtConnection,
        newer: &JournalEntry,
        report: &mut PollReport,
    ) -> Result<(), SendError> {
        let older = self
            .transferred(&newer.account_id, UploadState::is_final)?
            .into_iter()
            .filter(|e| {
                e.key != newer.key
                    && e.crawl_id() == newer.crawl_id()
                    && e.website_id == newer.website_id
                    && e.state == Some(UploadState::Ready)
            });
        for old in older {
            let Some(id) = old.upload_id.as_deref() else {
                continue;
            };
            if !self.query_wait(id).is_zero() {
                continue;
            }
            self.note_query(id, QUERY_GAP);
            // Der vorige Aufruf hat gerade geantwortet; ein 404 meint hier den Upload.
            if let Err(e) = connection.client.status(id).await {
                if e.action() == ErrorAction::UploadUnknown {
                    self.change(&old, report, |e| e.gone = true)?;
                }
            }
        }
        Ok(())
    }

    /// Übertragene, noch vorhandene Uploads des Kontos mit passendem Zustand.
    fn transferred(
        &self,
        account_id: &str,
        state: impl Fn(&UploadState) -> bool,
    ) -> Result<Vec<JournalEntry>, SendError> {
        let journal = self.journal();
        let mut found = Vec::new();
        for history in journal.history()? {
            // Der Verlauf führt je Website einen eigenen Eintrag.
            if history.current.account_id != account_id {
                continue;
            }
            found.extend(
                journal
                    .for_website(
                        account_id,
                        &history.current.website_id,
                        &history.current.crawl_id(),
                    )?
                    .into_iter()
                    .filter(|e| {
                        !e.gone
                            && e.state
                                .as_ref()
                                .is_some_and(|s| s.is_transferred() && state(s))
                    }),
            );
        }
        Ok(found)
    }

    /// Ändert einen Eintrag, sofern es ihn noch gibt: Mit dem Crawl verschwindet auch sein Verlauf.
    fn change(
        &self,
        known: &JournalEntry,
        report: &mut PollReport,
        change: impl FnOnce(&mut JournalEntry),
    ) -> Result<(), SendError> {
        let mut journal = self.journal();
        let Some(mut entry) = journal.get(&known.key)? else {
            return Ok(());
        };
        let before = entry.clone();
        change(&mut entry);
        if entry != before && !report.changed.contains(&entry.crawl_id()) {
            report.changed.push(entry.crawl_id());
        }
        // Auch ohne Änderung: `updated_at` hält den Abstand der Abfragen über einen Neustart.
        entry.updated_at = self.now();
        journal.put(&entry)?;
        Ok(())
    }

    /// Zeit seit der letzten Änderung des Eintrags; eine zurückgestellte Uhr gilt als lange her.
    fn since_change(&self, entry: &JournalEntry) -> Duration {
        Duration::try_from(self.now().0 - entry.updated_at.0).unwrap_or(Duration::MAX)
    }

    pub(super) fn query_wait(&self, id: &str) -> Duration {
        let now = self.0.env.clock.monotonic();
        self.0
            .next_query
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .map_or(Duration::ZERO, |next| next.saturating_sub(now))
    }

    pub(super) fn note_query(&self, id: &str, gap: Duration) {
        let next = self.0.env.clock.monotonic() + gap;
        self.0
            .next_query
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id.into(), next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: CLOUD-013
    #[test]
    fn only_https_addresses_of_the_service_are_opened() {
        let base = Url::parse("https://evnxt.de/").unwrap();
        for (address, ok) in [
            ("https://evnxt.de/audits/1", true),
            ("https://app.evnxt.de/audits/1", true),
            ("http://evnxt.de/audits/1", false),
            ("https://evnxt.de.example.test/", false),
            ("https://evnxt.example.test/", false),
            ("https://nichtevnxt.de/", false),
            ("https://user@evnxt.de/", false),
            ("https://user:pw@evnxt.de/", false),
            ("https://evnxt.de@example.test/", false),
            ("javascript:alert(1)", false),
            ("", false),
        ] {
            assert_eq!(openable_report(address, &base).is_some(), ok, "{address}");
        }
    }
}

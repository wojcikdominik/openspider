//! Senden an evnxt aus Kommandozeile und geplanten Aufgaben (CLOUD-015). Der Ablauf selbst liegt in
//! `os_integrations::evnxt`; hier stehen Prüfung vor dem Crawl, Geheimnisse für den Nachweis, Anzeige und Ergebnis.
//!
//! Der Schlüssel kommt aus `OPENSPIDER_EVNXT_KEY` oder dem Schlüsselbund und erscheint in keiner Ausgabe.
use std::collections::BTreeSet;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use os_ai::keys::{redact_key, AiKeyProvider};
use os_fetch::SecretStore;
use os_integrations::evnxt::client::{headless_key, SECRET_ID};
use os_integrations::evnxt::consent::CONTENT_VERSION;
use os_integrations::evnxt::{
    openable_report, rules, Confirmation, ConsentSource, Control, Environment, Evnxt,
    EvnxtConnection, EvnxtError, EvnxtKey, HaltReason, Phase, ResumeOrder, SendError, SendOrder,
    SendOutcome, SendStatus,
};
use os_integrations::ApiCtx;
use os_model::evnxt::{AccountInfo, ErrorAction, Website};
use os_model::{ApiKind, Clock, CrawlConfig, CrawlId, SystemClock};
use os_sched::history::{EvnxtRun, EvnxtRunState};
use os_sched::tasks::model::EvnxtConsent;
use os_store::paths::AppPaths;
use os_store::registry::evnxt::{crawl_config, EvnxtJournal, JournalEntry, SendWish, UploadFacts};
use os_store::share::{crawled_with_login, KnownSecret, NotSendable};
use serde_json::{json, Value};

use crate::args::RunArgs;
use crate::exit::CliError;
use crate::plan::{Plan, Source};
use crate::reporter::Reporter;
use crate::signals::Signals;

/// Längste Zeit ohne Verbindung, danach endet das Senden als ausstehend (CLOUD-015).
const MAX_HALT: Duration = Duration::from_secs(10 * 60);
/// Abstand der Fortschrittszeilen als Text; als JSON höchstens eine je Sekunde (OUT-205).
const TEXT_STEP: Duration = Duration::from_secs(5);

/// Sendeauftrag eines Aufrufs oder einer Aufgabe.
#[derive(Debug, Clone)]
pub struct SendRequest {
    /// ID oder Domain der Website.
    pub website: String,
    /// `--evnxt-consent`: Einwilligung nur für diesen Aufruf.
    pub consent: bool,
    /// Einwilligung einer Aufgabe; gilt nur für das genannte Konto und die genannte Inhaltsliste (CLOUD-017).
    pub task_consent: Option<EvnxtConsent>,
    /// `--accept-publish-warning`.
    pub accept_publish_warning: bool,
    /// `--allow-api-override`.
    pub allow_api_override: bool,
}

/// Umgebung des Ablaufs und Dienstadresse für Tests im selben Prozess. Die Adresse unterliegt INTEG-019.
#[derive(Clone)]
pub struct Overrides {
    /// Uhr, Speicherplatz und Bau.
    pub environment: Environment,
    /// Dienstadresse.
    pub base: String,
}

tokio::task_local! {
    static OVERRIDES: Overrides;
}

/// Führt `work` mit eigener Umgebung aus (Tests).
pub async fn with_overrides<F: Future>(overrides: Overrides, work: F) -> F::Output {
    OVERRIDES.scope(overrides, work).await
}

/// Prüft die Schalter, soweit das ohne Netz geht (OUT-203).
pub(crate) fn request(args: &RunArgs) -> Result<Option<SendRequest>, CliError> {
    let Some(website) = &args.send_evnxt else {
        return if args.evnxt_consent || args.accept_publish_warning {
            Err(CliError::usage(
                "--evnxt-consent und --accept-publish-warning gelten nur zusammen mit --send-evnxt <website>",
            ))
        } else {
            Ok(None)
        };
    };
    let website = website.trim();
    let problem = if website.is_empty() {
        Some("braucht die ID oder die Domain einer Website in evnxt")
    } else if args.crawl_comparison.is_some() {
        Some("sendet einen einzelnen Crawl und gilt nicht mit --crawl-comparison")
    } else if args.no_store {
        Some("braucht einen gespeicherten Crawl und gilt nicht mit --no-store")
    } else if !args.crawl_list.is_empty() || !args.crawl_sitemap.is_empty() {
        Some("gilt nicht für Listen-Crawls: Ohne Start-URL gehört der Crawl zu keiner Website")
    } else {
        None
    };
    if let Some(problem) = problem {
        return Err(CliError::usage(format!("--send-evnxt {problem}")));
    }
    Ok(Some(SendRequest {
        website: website.into(),
        consent: args.evnxt_consent,
        task_consent: None,
        accept_publish_warning: args.accept_publish_warning,
        allow_api_override: args.allow_api_override,
    }))
}

/// Schaltet Quelltext und Antwort-Header für diesen Crawl ein; ein ausdrückliches Ausschalten ist ein Aufruffehler.
pub(crate) fn store_sources(
    config: &mut CrawlConfig,
    set: &[String],
    rep: &Reporter,
) -> Result<(), CliError> {
    let extraction = &mut config.extraction;
    let mut switched = Vec::new();
    for (key, on) in [
        ("extraction.store_html", &mut extraction.store_html),
        ("extraction.http_headers", &mut extraction.http_headers),
    ] {
        if *on {
            continue;
        }
        let explicit = set
            .iter()
            .any(|s| s.split('=').next().unwrap_or(s).trim() == key);
        if explicit {
            return Err(CliError::usage(format!(
                "--send-evnxt braucht {key}=true: Quelltext und Antwort-Header lassen sich nur beim Crawlen speichern; \
                 --set {key}=false weglassen"
            )));
        }
        *on = true;
        switched.push(key);
    }
    if !switched.is_empty() {
        rep.info(format!(
            "Für evnxt eingeschaltet, nur für diesen Crawl: {}",
            switched.join(", ")
        ));
    }
    Ok(())
}

/// Entfernt Reste beendeter Sendevorgänge, sofern hier je gesendet wurde.
pub(crate) fn tidy(crawls: &Path) {
    if !crawls.join(".evnxt").is_dir() {
        return;
    }
    if let Err(e) = Evnxt::open(crawls).and_then(|e| e.tidy()) {
        tracing::warn!(target: "os_cli::evnxt", "Aufräumen fehlgeschlagen: {e}");
    }
}

/// Warum nicht gesendet wird, mit Code für `evnxt.error`.
struct Problem {
    code: String,
    message: String,
}

impl Problem {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl From<SendError> for Problem {
    fn from(e: SendError) -> Self {
        let mut message = e.to_string();
        match &e {
            SendError::ConfirmationMissing(missing) => {
                let reasons: Vec<&str> = missing.iter().map(|c| reason(*c)).collect();
                message = format!(
                    "Bestätigung fehlt: {}. Zum Bestätigen --accept-publish-warning angeben",
                    reasons.join("; ")
                );
            }
            SendError::QuotaExhausted { renews_at: Some(t) } => {
                message.push_str(&format!(", Erneuerung am {}", t.to_db()));
            }
            SendError::SecretUnreadable(_) => message.push_str(
                "; ohne den Eintrag lässt sich die Kopie nicht prüfen. Rechner ohne Schlüsselbund: \
                 OPENSPIDER_SECRET_STORE=memory setzen",
            ),
            SendError::Request(e) => message = service_text(e),
            SendError::Failed {
                reason: Some(reason),
                ..
            } => {
                if let Some(text) = known_text(reason.as_str()) {
                    message = format!("In evnxt fehlgeschlagen: {text}");
                }
            }
            _ => {}
        }
        Self::new(e.code(), message)
    }
}

/// Text zu einem Fehler des Clients. Der Dienst antwortet nur auf Englisch; seine Meldung erscheint deshalb nur bei einem
/// unbekannten Code (Kapitel 12, Abschnitt F).
fn service_text(error: &EvnxtError) -> String {
    error
        .code()
        .and_then(|code| known_text(code.as_str()))
        .map_or_else(|| error.to_string(), Into::into)
}

/// Eigener Text zu jedem bekannten `code` (F7) und `reason` (bei `failed`).
fn known_text(code: &str) -> Option<&'static str> {
    Some(match code {
        "unauthenticated" => "Der Schlüssel ist ungültig",
        "key_revoked" => "Der Schlüssel wurde widerrufen",
        "insufficient_scope" => "Der Schlüssel erlaubt kein Senden",
        "quota_exhausted" => "Kontingent verbraucht",
        "rate_limit_exceeded" => "Zu viele Anfragen an evnxt",
        "validation_failed" => "evnxt hat die Angaben zum Crawl nicht angenommen",
        "not_available" => "Für diese Website in evnxt nicht freigeschaltet",
        "invalid_state" => "Der Upload lässt sich in seinem Zustand nicht fortsetzen",
        "temporarily_unavailable" => "evnxt ist vorübergehend nicht verfügbar",
        "not_found" => "In evnxt nicht gefunden",
        "too_large" => "Die Datei ist zu groß für evnxt",
        "already_exists" => "Der Crawl liegt schon in evnxt",
        "unsupported_file" => "evnxt kann diese Datei noch nicht lesen",
        "source_not_stored" => "Quelltext oder Antwort-Header der Seiten fehlen",
        "crawl_not_finished" => "Der Crawl ist nicht abgeschlossen",
        "domain_mismatch" => "Die Website passt nicht zur Start-URL des Crawls",
        "idempotency_mismatch" => "Unter dieser Anmeldung liegt in evnxt ein anderer Inhalt",
        "part_checksum_mismatch" | "checksum_mismatch" => {
            "Die Datei kam bei evnxt nicht unverändert an"
        }
        "parts_missing" => "Bei evnxt fehlen Teile der Datei",
        "already_completed" => "Der Upload ist schon abgeschlossen",
        "no_pages" => "Die Datei enthält keine Seiten",
        "website_not_public" => "Die Website ist nicht öffentlich erreichbar",
        "processing_failed" => "Die Verarbeitung ist gescheitert",
        _ => return None,
    })
}

fn reason(confirmation: Confirmation) -> &'static str {
    match confirmation {
        Confirmation::Login => {
            "der Crawl lief mit Anmeldung, der Quelltext kann nicht öffentliche Inhalte enthalten"
        }
        Confirmation::PrivateAddress => "die Start-URL hat eine private oder lokale Adresse",
        Confirmation::SiteCookies => "im Quelltext steht ein Cookie-Wert der Website",
    }
}

/// Konto und Website, an die gesendet wird.
struct Target {
    account_id: String,
    website: Website,
    consent: ConsentSource,
}

/// Geprüfter Sendeauftrag.
pub(crate) struct Prepared {
    request: SendRequest,
    evnxt: Evnxt,
    connection: EvnxtConnection,
    key: EvnxtKey,
    /// `None`: Der Dienst war beim Prüfen nicht erreichbar.
    target: Option<Target>,
}

/// Die Prüfung vor dem Crawl (Phase `validate`): Schlüssel, Recht, Website, Einwilligung. Genau eine Anfrage (F1), keine an
/// die Website des Crawls.
pub(crate) async fn prepare(
    plan: &Plan,
    secrets: &Arc<dyn SecretStore>,
    rep: &Reporter,
    signals: &Signals,
) -> Result<Option<Prepared>, CliError> {
    let Some(request) = plan.evnxt.clone() else {
        return Ok(None);
    };
    let key = headless_key(secrets.as_ref()).map_err(|e| {
        CliError::usage(match e {
            EvnxtError::NotConnected => {
                "kein evnxt-Schlüssel: evnxt in der App unter „API-Zugriff“ verbinden oder OPENSPIDER_EVNXT_KEY setzen"
                    .to_string()
            }
            e => format!("evnxt: {e}; ersatzweise OPENSPIDER_EVNXT_KEY setzen"),
        })
    })?;
    let network = os_model::settings::AppSettings::load(&plan.paths.settings)
        .map_err(|e| CliError::usage(e.to_string()))?
        .network;
    let ctx = ApiCtx {
        cfg: plan.config.clone(),
        secrets: secrets.clone(),
        network,
        allow_api_override: request.allow_api_override,
        quota_ledger: None,
    };
    let overrides = OVERRIDES.try_with(Clone::clone).ok();
    let connection = match &overrides {
        Some(o) => EvnxtConnection::with_base(&ctx, key.clone(), &o.base),
        None => EvnxtConnection::new(&ctx, key.clone()),
    }
    .map_err(|e| CliError::usage(format!("evnxt: {e}")))?;
    let root = &plan.paths.crawls;
    let evnxt = match overrides {
        Some(o) => Evnxt::with_environment(root, o.environment),
        None => Evnxt::open(root),
    }
    .map_err(|e| CliError::internal(format!("evnxt: {e}")))?;
    let mut prepared = Prepared {
        request,
        evnxt,
        connection,
        key,
        target: None,
    };

    let answer = tokio::select! {
        biased;
        () = interrupted(signals) => return Ok(Some(prepared)),
        answer = prepared.connection.client.account() => answer,
    };
    let info = match answer {
        Ok(info) => info,
        Err(e) if e.action() == ErrorAction::HaltUntilReconnect => {
            return Err(CliError::usage(
                prepared.clean(&format!("evnxt: {}", service_text(&e))),
            ))
        }
        Err(e) => {
            rep.info(prepared.clean(&format!(
                "Hinweis: evnxt lässt sich gerade nicht prüfen ({}); gesendet wird trotzdem nach Möglichkeit",
                service_text(&e)
            )));
            return Ok(Some(prepared));
        }
    };
    let facts = match &plan.source {
        Source::Load { path } => inspect(path).await.ok().map(|i| i.facts),
        _ => None,
    };
    let matches = |website: &Website| match (&plan.source, &facts) {
        (Source::Spider { start_url }, _) => rules::host_matches(start_url, &website.domain),
        // Ohne Start-URL ist der Crawl nicht sendbar; das meldet das Senden mit dem genauen Grund.
        (_, Some(f)) => f.start_url.is_none() || rules::website_matches(f, website),
        _ => true,
    };
    let target = prepared
        .target(&info, matches)
        .map_err(|p| CliError::usage(prepared.clean(&format!("evnxt: {}", p.message))))?;
    prepared.target = Some(target);
    if let Source::Spider { start_url } = &plan.source {
        let missing: Vec<&str> = [
            (crawled_with_login(&plan.config), Confirmation::Login),
            (
                rules::is_private_address(start_url),
                Confirmation::PrivateAddress,
            ),
        ]
        .into_iter()
        .filter_map(|(needed, c)| needed.then_some(reason(c)))
        .collect();
        if !missing.is_empty() && !prepared.request.accept_publish_warning {
            rep.info(format!(
                "Hinweis: Nach dem Crawl wird nicht an evnxt gesendet, solange --accept-publish-warning fehlt: {}",
                missing.join("; ")
            ));
        }
    }
    Ok(Some(prepared))
}

async fn interrupted(signals: &Signals) {
    // Der Sender lebt in `signals`; ein Fehler ist damit ausgeschlossen.
    let _ = signals.first_signal().wait_for(|stop| *stop).await;
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SendError> + Send + 'static,
) -> Result<T, SendError> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or(Err(SendError::Internal("Hilfsthread abgebrochen")))
}

async fn inspect(path: &Path) -> Result<rules::Inspection, SendError> {
    let path = path.to_path_buf();
    blocking(move || rules::inspect(&path, &SystemClock)).await
}

impl Prepared {
    /// Text für Ausgaben: ohne den Schlüssel, auch wenn er versehentlich als Website angegeben wurde, und ohne Steuerzeichen.
    fn clean(&self, text: &str) -> String {
        let text = os_fetch::redact::text(&redact_key(text, self.key.expose()));
        text.chars().filter(|c| !c.is_control()).collect()
    }

    fn target(
        &self,
        info: &AccountInfo,
        matches: impl Fn(&Website) -> bool,
    ) -> Result<Target, Problem> {
        if !info.can_send() {
            return Err(SendError::ScopeMissing.into());
        }
        let wanted = &self.request.website;
        let website = rules::find_website(wanted, &info.websites).map_err(|candidates| {
            let known = if candidates.is_empty() {
                "das Konto hat keine Website".to_string()
            } else {
                format!("zur Auswahl: {}", candidates.join(", "))
            };
            Problem::new(
                "website_unknown",
                format!("'{wanted}' passt auf keine oder mehrere Websites in evnxt; {known}"),
            )
        })?;
        if !website.uploads_allowed {
            return Err(SendError::WebsiteLocked.into());
        }
        if !matches(website) {
            return Err(Problem::new(
                SendError::WebsiteMismatch.code(),
                format!("{}: {}", SendError::WebsiteMismatch, website.domain),
            ));
        }
        let account_id = info.account.id.clone();
        let for_task =
            self.request.task_consent.as_ref().is_some_and(|c| {
                c.account_id == account_id && c.content_version == CONTENT_VERSION
            });
        let consent = if self.request.consent {
            ConsentSource::ThisCall
        } else if self.evnxt.consent().is_granted(&account_id) {
            ConsentSource::Stored
        } else if for_task {
            ConsentSource::ThisCall
        } else {
            return Err(Problem::new(
                SendError::ConsentMissing.code(),
                format!(
                    "Einwilligung fehlt für das Konto {account_id} (Inhaltsliste {CONTENT_VERSION}): in der App erteilen \
                     oder --evnxt-consent angeben. Gesendet werden Seitendaten, Links, Quelltext der Seiten, ausgewählte \
                     Antwort-Header und Teile der Konfiguration; Empfänger ist evnxt"
                ),
            ));
        };
        Ok(Target {
            account_id,
            website: website.clone(),
            consent,
        })
    }

    /// Sendet den abgeschlossenen Crawl und wartet auf den bestätigten Abschluss (Phase `send`).
    pub(crate) async fn send(
        &self,
        crawl: &Path,
        secrets: &Arc<dyn SecretStore>,
        paths: &AppPaths,
        rep: &Arc<Reporter>,
        signals: &Signals,
    ) -> EvnxtRun {
        rep.evnxt(json!({"website": self.clean(&self.request.website), "state": "sending"}));
        rep.phase("send");
        let progress = Progress::new(rep.clone());
        let control = Control::new(move |status| progress.show(status));
        let work = self.attempt(crawl, secrets, paths, rep, &control);
        tokio::pin!(work);
        let result = tokio::select! {
            result = &mut work => result,
            () = interrupted(signals) => {
                control.cancel();
                work.await
            }
        };
        let run = self.report(result);
        let mut value = serde_json::to_value(&run).unwrap_or(Value::Null);
        value["error"] = json!(run.error);
        rep.evnxt(value);
        run
    }

    async fn attempt(
        &self,
        crawl: &Path,
        secrets: &Arc<dyn SecretStore>,
        paths: &AppPaths,
        rep: &Reporter,
        control: &Control,
    ) -> Result<SendOutcome, Problem> {
        let facts = inspect(crawl).await?.facts;
        let id = facts.crawl_id;
        let given = self.target.as_ref();
        let before = self.wishes(&id, given).into_iter().next();
        let mut wish = SendWish {
            crawl_id: id,
            website_id: given.map_or_else(
                || self.clean(&self.request.website),
                |t| t.website.id.clone(),
            ),
            requested_at: SystemClock.now(),
            error_code: None,
        };
        // Vor dem Versuch: Endet der Prozess mittendrin, bleibt „Senden ausstehend“.
        self.keep_wish(&wish, given);
        let found;
        let target = match given {
            Some(target) => target,
            None => match self.find_target(&facts, control).await {
                Ok(target) => {
                    found = target;
                    wish.website_id = found.website.id.clone();
                    self.keep_wish(&wish, Some(&found));
                    &found
                }
                Err(e) => {
                    if matches!(e, Failure::Send(SendError::Cancelled)) || !crawl.is_file() {
                        self.drop_wish(&id, None);
                    } else {
                        wish.error_code = Some(e.code().into());
                        self.keep_wish(&wish, None);
                    }
                    return Err(e.into());
                }
            },
        };
        let error = match self
            .transfer(crawl, &facts, target, secrets, paths, rep, control)
            .await
        {
            Ok(outcome) => {
                self.drop_wish(&id, Some(target));
                return Ok(outcome);
            }
            Err(e) => e,
        };
        wish.error_code = Some(error.code().into());
        let pending = match &error {
            // Sendet der andere Vorgang an dieselbe Website, führt er den Vermerk; sonst steht dieser Wunsch weiter aus.
            SendError::AlreadySending => match before {
                Some(before) => Some(before),
                None => (!self.is_open(&id, target)).then_some(wish),
            },
            SendError::Cancelled => None,
            // Diesen Crawl kann auch ein späterer Versuch nicht senden.
            SendError::NotSendable(reason) if *reason != NotSendable::Occupied => None,
            // Wurde der Crawl inzwischen gelöscht, darf der Vermerk nicht wieder entstehen.
            _ => crawl.is_file().then_some(wish),
        };
        match pending {
            Some(wish) => self.keep_wish(&wish, Some(target)),
            None => self.drop_wish(&id, Some(target)),
        }
        Err(error.into())
    }

    /// Holt nach, was vor dem Crawl nicht zu prüfen war; wartet dafür wie das Senden selbst.
    async fn find_target(&self, facts: &UploadFacts, control: &Control) -> Result<Target, Failure> {
        let info = self
            .evnxt
            .account(&self.connection, control, Some(MAX_HALT))
            .await?;
        self.target(&info, |w| rules::website_matches(facts, w))
            .map_err(Failure::Target)
    }

    #[allow(clippy::too_many_arguments)]
    async fn transfer(
        &self,
        crawl: &Path,
        facts: &UploadFacts,
        target: &Target,
        secrets: &Arc<dyn SecretStore>,
        paths: &AppPaths,
        rep: &Reporter,
        control: &Control,
    ) -> Result<SendOutcome, SendError> {
        if facts.incomplete {
            rep.info("Hinweis: Der Crawl ist unvollständig; das Audit in evnxt sieht nur den erfassten Teil");
        }
        if facts.sensitive_urls > 0 {
            rep.info(format!(
                "Hinweis: {} Adressen im Crawl haben sensible Query-Parameter (z. B. key, token)",
                facts.sensitive_urls
            ));
        }
        let known = {
            let (crawl, secrets, paths) = (crawl.to_path_buf(), secrets.clone(), paths.clone());
            blocking(move || known_secrets(&crawl, secrets.as_ref(), &paths)).await?
        };
        let confirmed: BTreeSet<Confirmation> = if self.request.accept_publish_warning {
            [
                Confirmation::Login,
                Confirmation::PrivateAddress,
                Confirmation::SiteCookies,
            ]
            .into()
        } else {
            BTreeSet::new()
        };
        let order = SendOrder {
            file: crawl.to_path_buf(),
            account_id: target.account_id.clone(),
            website_id: target.website.id.clone(),
            secrets: known,
            confirmed,
            // Ohne Bedienung gilt eine Rückfrage als Nein.
            ask_about_cookies: false,
            consent: target.consent,
            wait_if_busy: false,
            max_halt: Some(MAX_HALT),
        };
        if self.resumable(crawl, facts, target)? {
            rep.info("Der angefangene Upload wird fortgesetzt");
            let order = ResumeOrder {
                crawl_id: facts.crawl_id,
                website_id: target.website.id.clone(),
                consent: target.consent,
                max_halt: Some(MAX_HALT),
                rebuild: Some(order),
            };
            return self.evnxt.resume(&self.connection, order, control).await;
        }
        self.evnxt.send(&self.connection, order, control).await
    }

    /// Ob ein angehaltener Upload genau diesen Stand des Crawls an dieses Ziel sendet. Fehlt eine Bestätigung oder wurde der
    /// Crawl seither geändert, wird neu gesendet und dabei neu geprüft.
    fn resumable(
        &self,
        crawl: &Path,
        facts: &UploadFacts,
        target: &Target,
    ) -> Result<bool, SendError> {
        let Some(entry) = self.open_entry(&facts.crawl_id, target)? else {
            return Ok(false);
        };
        let confirmed =
            self.request.accept_publish_warning || rules::required_confirmations(facts).is_empty();
        Ok(confirmed && unchanged_since(crawl, entry.created_at.0.into()))
    }

    /// Angefangener Upload dieses Crawls an dieses Ziel.
    fn open_entry(&self, id: &CrawlId, target: &Target) -> Result<Option<JournalEntry>, SendError> {
        let entries =
            self.evnxt
                .journal()
                .for_website(&target.account_id, &target.website.id, id)?;
        Ok(entries.into_iter().find(|e| e.package.is_some()))
    }

    fn is_open(&self, id: &CrawlId, target: &Target) -> bool {
        self.open_entry(id, target).is_ok_and(|e| e.is_some())
    }

    /// Vermerke des Crawls zu diesem Ziel. Ein älterer Vermerk kann die Website mit ihrer Domain nennen; ohne Ziel zählt nur
    /// die Angabe des Aufrufs.
    fn wishes(&self, id: &CrawlId, target: Option<&Target>) -> Vec<SendWish> {
        let given = self.clean(&self.request.website);
        let same = |name: &str| match target {
            Some(Target { website, .. }) => {
                name == website.id
                    || (rules::host_matches(name, &website.domain)
                        && rules::host_matches(&website.domain, name))
            }
            None => name == given,
        };
        let mut wishes = self.evnxt.journal().wishes().unwrap_or_default();
        wishes.retain(|w| w.crawl_id == *id && same(&w.website_id));
        wishes
    }

    fn keep_wish(&self, wish: &SendWish, target: Option<&Target>) {
        self.drop_wish(&wish.crawl_id, target);
        note(self.evnxt.journal().put_wish(wish));
    }

    fn drop_wish(&self, id: &CrawlId, target: Option<&Target>) {
        for old in self.wishes(id, target) {
            note(self.evnxt.journal().remove_wish(id, &old.website_id));
        }
    }

    fn report(&self, result: Result<SendOutcome, Problem>) -> EvnxtRun {
        let website = match &self.target {
            Some(t) => t.website.id.clone(),
            None => self.clean(&self.request.website),
        };
        match result {
            Ok(outcome) => {
                let entry = outcome.entry();
                let report = entry
                    .report_url
                    .as_deref()
                    .and_then(|url| openable_report(url, self.connection.client.base()));
                EvnxtRun {
                    website: entry.website_id.clone(),
                    state: match outcome {
                        SendOutcome::Sent(_) => EvnxtRunState::Sent,
                        SendOutcome::AlreadyThere(_) => EvnxtRunState::AlreadySent,
                    },
                    upload_id: entry.upload_id.clone(),
                    report_url: report.map(Into::into),
                    error: None,
                    message: None,
                }
            }
            Err(problem) => EvnxtRun {
                website,
                state: if problem.code == SendError::Cancelled.code() {
                    EvnxtRunState::Cancelled
                } else {
                    EvnxtRunState::Failed
                },
                upload_id: None,
                report_url: None,
                error: Some(problem.code),
                message: Some(self.clean(&problem.message)),
            },
        }
    }
}

/// Ergebnis in einem Satz, bei einem Fehler mit dem Weg zum erneuten Senden.
pub(crate) fn summary(run: &EvnxtRun, crawl: &Path) -> String {
    let website = &run.website;
    let report = run
        .report_url
        .as_ref()
        .map_or(String::new(), |url| format!(": {url}"));
    match run.state {
        EvnxtRunState::Sent => {
            format!("An evnxt gesendet (Website {website}); die Auswertung läuft dort weiter{report}")
        }
        EvnxtRunState::AlreadySent => format!(
            "Unverändert, nicht erneut übertragen: Der Crawl liegt schon in evnxt (Website {website}){report}"
        ),
        EvnxtRunState::Cancelled => {
            "Unterbrochen – das Senden an evnxt wurde abgebrochen; der Crawl ist abgeschlossen und gespeichert".into()
        }
        EvnxtRunState::Failed => {
            // Dateien der Crawl-Verwaltung heißen nach ihrer ID; eine andere Datei nennt der Aufruf mit Pfad.
            let id = crawl.file_stem().unwrap_or_default().to_string_lossy();
            let id = if id.parse::<CrawlId>().is_ok() {
                id
            } else {
                crawl.to_string_lossy()
            };
            format!(
                "Senden an evnxt fehlgeschlagen ({}): {}. Der Crawl ist lokal vollständig; erneut senden mit: openspider \
                 --load-crawl {id} --send-evnxt {website}",
                run.error.as_deref().unwrap_or("internal_error"),
                run.message.as_deref().unwrap_or("ohne Angabe")
            )
        }
    }
}

/// Merkt „Senden ausstehend“ wieder vor, wenn nicht der Nutzer, sondern die Höchstlaufzeit einer Aufgabe das Senden beendet
/// hat.
pub(crate) fn keep_pending(paths: &AppPaths, crawl: &CrawlId, run: &EvnxtRun) {
    let wish = SendWish {
        crawl_id: *crawl,
        website_id: run.website.clone(),
        requested_at: SystemClock.now(),
        error_code: run.error.clone(),
    };
    note(EvnxtJournal::open(&paths.crawls).and_then(|journal| journal.put_wish(&wish)));
}

fn note<E: std::fmt::Display>(result: Result<(), E>) {
    if let Err(e) = result {
        tracing::warn!(target: "os_cli::evnxt", "Vermerk „Senden ausstehend“ nicht gespeichert: {e}");
    }
}

/// Fehler vor oder in dem Ablauf.
enum Failure {
    Target(Problem),
    Send(SendError),
}

impl Failure {
    fn code(&self) -> &str {
        match self {
            Self::Target(p) => &p.code,
            Self::Send(e) => e.code(),
        }
    }
}

impl From<SendError> for Failure {
    fn from(e: SendError) -> Self {
        Self::Send(e)
    }
}

impl From<Failure> for Problem {
    fn from(e: Failure) -> Self {
        match e {
            Failure::Target(p) => p,
            Failure::Send(e) => e.into(),
        }
    }
}

/// Ob weder Datei noch WAL nach `time` geschrieben wurden.
fn unchanged_since(crawl: &Path, time: std::time::SystemTime) -> bool {
    let mut wal = crawl.as_os_str().to_owned();
    wal.push("-wal");
    let old = |meta: std::fs::Metadata| meta.modified().is_ok_and(|t| t <= time);
    std::fs::metadata(crawl).is_ok_and(old)
        && std::fs::metadata(wal).map_or(true, |m| m.len() == 0 || old(m))
}

// ---------------------------------------------------------------------------------------------------------------
// Geheimnisse für den Nachweis (CLOUD-011)

/// Alle Geheimnisse, nach denen die Kopie durchsucht wird: Integrationen, KI-Anbieter, Mailkonten, Proxy und die Anmeldungen
/// dieses Crawls. Ist ein vorhandener Eintrag nicht lesbar, wird nicht gesendet.
fn known_secrets(
    crawl: &Path,
    store: &dyn SecretStore,
    paths: &AppPaths,
) -> Result<Vec<KnownSecret>, SendError> {
    let mut entries: Vec<(String, String)> = ApiKind::ALL
        .iter()
        .map(|kind| (kind.to_string(), format!("api/{kind}")))
        .collect();
    entries.push(("majestic".into(), "api/majestic/openapp_private_key".into()));
    for provider in AiKeyProvider::ALL {
        entries.push((provider.id().into(), provider.account().into()));
    }
    let accounts = os_sched::mail::AccountStore::new(&paths.settings)
        .list()
        .map_err(|_| SendError::SecretUnreadable("Mailkonten".into()))?;
    for account in accounts {
        entries.push(("Mailkonto".into(), format!("mail/{}", account.id)));
    }
    for id in [os_fetch::net::PROXY_PASSWORD, "proxy/password"] {
        entries.push(("Proxy".into(), id.into()));
    }
    entries.push(("MCP".into(), os_mcp::http::TOKEN_KEY.into()));
    entries.push(("evnxt".into(), SECRET_ID.into()));

    let mut known = Vec::new();
    for (label, id) in &entries {
        let value = store
            .try_get(id)
            .map_err(|_| SendError::SecretUnreadable(label.clone()))?;
        if let Some(value) = value {
            known.extend(
                values(&value)
                    .into_iter()
                    .map(|v| KnownSecret::new(label, v)),
            );
        }
    }
    let providers = AiKeyProvider::ALL.map(|p| (p.id(), p.env_var()));
    let integrations = [
        ("psi", "OPENSPIDER_PSI_KEY"),
        ("ahrefs", "OPENSPIDER_AHREFS_KEY"),
        ("majestic", "OPENSPIDER_MAJESTIC_KEY"),
        ("moz", "OPENSPIDER_MOZ_KEY"),
    ];
    for (label, variable) in integrations.into_iter().chain(providers) {
        if let Ok(value) = std::env::var(variable) {
            known.push(KnownSecret::new(label, value.trim()));
        }
    }
    let config = crawl_config(crawl)?;
    crawl_logins(&config, store, paths, &mut known)?;
    Ok(known)
}

/// Anmeldungen des Crawls: Basic-Kennwörter und Inhalte seiner Profile.
fn crawl_logins(
    config: &CrawlConfig,
    store: &dyn SecretStore,
    paths: &AppPaths,
    known: &mut Vec<KnownSecret>,
) -> Result<(), SendError> {
    for entry in &config.auth.basic {
        let label = "Basic-Anmeldung";
        let password = store
            .try_get(&entry.secret_ref)
            .map_err(|_| SendError::SecretUnreadable(label.into()))?;
        known.extend(password.map(|p| KnownSecret::basic(label, &entry.username, p)));
    }
    let forms = config.auth.form.iter().filter_map(|f| f.profile.as_ref());
    for profile in config.auth.profile_refs.iter().chain(forms) {
        let label = "Anmeldeprofil";
        let unreadable = || SendError::SecretUnreadable(label.into());
        let bytes = match std::fs::read(crate::auth::profile_path(paths, profile)) {
            Ok(bytes) => bytes,
            // Wie ein fehlender Eintrag im Schlüsselbund.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(unreadable()),
        };
        let passphrase = std::env::var("OPENSPIDER_AUTH_PASSPHRASE").ok();
        let value =
            os_store::auth_profiles::open(&bytes, passphrase.as_deref(), |id| store.get(id))
                .map_err(|_| unreadable())?;
        let profile = &value["profile"];
        let secret = profile["secret"].as_str().unwrap_or_default();
        if profile["kind"] == "form" {
            let session: Value = serde_json::from_str(secret).map_err(|_| unreadable())?;
            let cookies = session["cookies"].as_array().into_iter().flatten();
            let storage = session["storage"].as_array().into_iter().flatten();
            let stored = storage
                .flat_map(|o| [&o["localStorage"], &o["sessionStorage"]])
                .filter_map(Value::as_object)
                .flat_map(|m| m.values());
            known.extend(
                cookies
                    .map(|c| &c["value"])
                    .chain(stored)
                    .filter_map(Value::as_str)
                    .map(|v| KnownSecret::new(label, v)),
            );
        } else {
            let user = profile["username"].as_str().unwrap_or_default();
            known.push(KnownSecret::basic(label, user, secret));
        }
    }
    Ok(())
}

/// Die Geheimnisse eines Eintrags: Konten und Tokens liegen als JSON vor, einfache Schlüssel als Text.
fn values(raw: &str) -> Vec<String> {
    const FIELDS: [&str; 6] = [
        "api_key",
        "access_token",
        "refresh_token",
        "client_secret",
        "password",
        "secret",
    ];
    fn walk(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, value) in map {
                    match value {
                        Value::String(s) if FIELDS.contains(&key.as_str()) => out.push(s.clone()),
                        other => walk(other, out),
                    }
                }
            }
            Value::Array(list) => list.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    match serde_json::from_str::<Value>(raw) {
        Ok(json @ (Value::Object(_) | Value::Array(_))) => {
            let mut out = Vec::new();
            walk(&json, &mut out);
            out
        }
        _ => vec![raw.to_string()],
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Anzeige

struct Progress {
    rep: Arc<Reporter>,
    last: Mutex<Option<(Shown, Instant)>>,
}

/// Was eine neue Zeile sofort auslöst; Bytes allein warten auf den Abstand.
type Shown = (Phase, Option<HaltReason>, bool);

impl Progress {
    fn new(rep: Arc<Reporter>) -> Self {
        Self {
            rep,
            last: Mutex::new(None),
        }
    }

    fn show(&self, status: &SendStatus) {
        let shown = (
            status.phase,
            status.halted.map(|h| h.reason),
            status.waiting,
        );
        let step = if self.rep.json() {
            Duration::from_secs(1)
        } else {
            TEXT_STEP
        };
        {
            let mut last = self.last.lock().unwrap_or_else(|p| p.into_inner());
            if matches!(&*last, Some((before, at)) if *before == shown && at.elapsed() < step) {
                return;
            }
            *last = Some((shown, Instant::now()));
        }
        let (step, name) = match status.phase {
            Phase::Preflight => ("preflight", "Vorprüfung"),
            Phase::Copy => ("copy", "Kopie"),
            Phase::Checksum => ("checksum", "Prüfsumme"),
            Phase::Announce => ("announce", "Anmeldung"),
            Phase::Transfer => ("transfer", "Übertragung"),
            Phase::Complete => ("complete", "Abschluss"),
        };
        if self.rep.json() {
            self.rep.evnxt(json!({
                "state": "sending",
                "step": step,
                "done_bytes": status.done_bytes,
                "total_bytes": status.total_bytes,
                "halted": status.halted.map(|h| SendError::Halted(h).code().to_string()),
                "waiting": status.waiting,
            }));
            self.rep.phase("send");
            return;
        }
        self.rep.info(match (&status.halted, status.waiting) {
            (Some(halt), _) => {
                let until = halt.until.map_or(String::new(), |t| {
                    format!("; nächster Versuch {}", t.to_db())
                });
                format!("evnxt: {}{until}", SendError::Halted(*halt))
            }
            (None, true) => {
                "evnxt: wartet, bis eine andere Übertragung dieses Kontos fertig ist".into()
            }
            (None, false) => match status.total_bytes {
                Some(total) if status.phase == Phase::Transfer => {
                    format!("evnxt: {name}, {} von {total} Bytes", status.done_bytes)
                }
                _ => format!("evnxt: {name}"),
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(change: impl FnOnce(&mut RunArgs)) -> RunArgs {
        let mut args = RunArgs {
            crawl: Some("https://example.org/".into()),
            send_evnxt: Some(" example.org ".into()),
            ..RunArgs::default()
        };
        change(&mut args);
        args
    }

    // spec: CLOUD-015
    #[test]
    fn contradicting_switches_are_usage_errors() {
        assert_eq!(
            request(&args(|_| {})).unwrap().unwrap().website,
            "example.org"
        );
        assert!(request(&RunArgs::default()).unwrap().is_none());
        let cases: [fn(&mut RunArgs); 6] = [
            |a| a.send_evnxt = Some(" ".into()),
            |a| a.no_store = true,
            |a| a.crawl_list = vec!["liste.txt".into()],
            |a| a.crawl_comparison = Some(vec!["a".into(), "b".into()]),
            |a| {
                a.send_evnxt = None;
                a.evnxt_consent = true
            },
            |a| {
                a.send_evnxt = None;
                a.accept_publish_warning = true
            },
        ];
        for change in cases {
            let e = request(&args(change)).unwrap_err();
            assert_eq!(e.exit, crate::exit::Exit::Usage);
            assert!(e.message.contains("--send-evnxt"), "{e}");
        }
    }

    // spec: CLOUD-015
    #[test]
    fn sources_are_switched_on_unless_the_call_switches_them_off() {
        let rep = Reporter::new(false);
        let mut config = CrawlConfig::default();
        store_sources(&mut config, &["speed.max_threads=2".into()], &rep).unwrap();
        assert!(config.extraction.store_html && config.extraction.http_headers);
        for key in ["extraction.store_html", "extraction.http_headers"] {
            let set = vec![format!("{key}=false")];
            let e = store_sources(&mut CrawlConfig::default(), &set, &rep).unwrap_err();
            assert_eq!(e.exit, crate::exit::Exit::Usage);
            assert!(e.message.contains(key), "{e}");
        }
    }

    // spec: CLOUD-015
    #[test]
    fn every_known_code_and_reason_has_an_own_text() {
        use os_model::evnxt::{Endpoint, ErrorCode, FailReason, ServiceError};
        let error = |code: ErrorCode| {
            EvnxtError::Service(ServiceError {
                endpoint: Endpoint::Announce,
                status: 422,
                code,
                message: "English message".into(),
                fields: Default::default(),
                retry_after: None,
            })
        };
        for code in ErrorCode::KNOWN {
            let text = service_text(&error(code.clone()));
            assert!(!text.contains("English"), "{code}: {text}");
        }
        let unknown = service_text(&error(ErrorCode::Unknown("neu".into())));
        assert!(unknown.contains("English message"), "{unknown}");
        for reason in [
            "source_not_stored",
            "domain_mismatch",
            "crawl_not_finished",
            "unsupported_file",
            "too_large",
            "checksum_mismatch",
            "no_pages",
            "website_not_public",
            "processing_failed",
        ] {
            let problem = Problem::from(SendError::Failed {
                reason: Some(FailReason::from(reason)),
                message: Some("English message".into()),
            });
            assert_eq!(problem.code, reason);
            assert!(!problem.message.contains("English"), "{}", problem.message);
        }
    }

    // spec: CLOUD-011
    #[test]
    fn accounts_stored_as_json_yield_each_secret_but_no_label() {
        let raw = r#"{"accounts":{"a":{"account_id":"a","label":"Kunde Nord","api_key":"schluessel-1",
            "access_token":"zugang-22","refresh_token":null,"client_secret":"client-333","scopes":["lesen"]}}}"#;
        let mut found = values(raw);
        found.sort();
        assert_eq!(found, ["client-333", "schluessel-1", "zugang-22"]);
        assert_eq!(values("einfacher-schluessel"), ["einfacher-schluessel"]);
        assert_eq!(values("123456789"), ["123456789"]);
    }

    // spec: CLOUD-011
    #[test]
    fn an_unreadable_entry_names_the_integration() {
        struct Locked;
        impl SecretStore for Locked {
            fn get(&self, _: &str) -> Option<String> {
                None
            }
            fn try_get(&self, id: &str) -> Result<Option<String>, os_fetch::SecretError> {
                if id == "ai.openai" {
                    return Err(os_fetch::SecretError::new("gesperrt"));
                }
                Ok(None)
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let paths = os_store::paths::app_paths_with_home(Some(dir.path().as_os_str()));
        let e = known_secrets(Path::new("egal"), &Locked, &paths).unwrap_err();
        let problem = Problem::from(e);
        assert_eq!(problem.code, "secret_unreadable");
        assert!(problem.message.contains("openai"), "{}", problem.message);
        assert!(problem.message.contains("OPENSPIDER_SECRET_STORE"));
    }
}

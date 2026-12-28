//! Commands des Bereichs „KI-Suche“ (M4-S02; 08 AI-121, AI-123), hinter dem Schalter „KI (Vorschau)“.
//!
//! * `ai.searchRun` (Katalog M4-F02, lang laufend, Argumente `AiRunArgs`-verträglich): führt die Prüfungen der
//!   1.1-Etappe aus und speichert sie in der Crawl-Datei.
//!   * `tasks` wählt die Prüfungen: `robots` (AI-121, robots.txt je AI-Crawler) und `llms` (AI-123, llms.txt); leer =
//!     beide.
//!   * `tokens`: Auswahl der Katalog-Tokens für AI-121; ohne Angabe die Standardauswahl (alle nicht veralteten).
//!     Ausgewertet wird nur der mitgelieferte Katalog (08 AI-120, Nachtrag 28.11.2026).
//!   * `llms`: Optionen von AI-123 (`crawlLinks`, Standard an; `sizeWarningBytes`, Standard 10 MB).
//!   * `tasks: ["results"]` prüft nichts und liefert nur das gespeicherte Ergebnis samt Katalog für die Auswahl der
//!     Tokens (kein Request, kein Schreibzugriff). Ein eigener Lese-Command würde die feste Command-Liste von
//!     `manifest_contract` ändern (fremder Test, Bericht M4-S02).
//!
//! Das Ergebnis der Operation ist immer `{catalog, access, llms}` (gespeicherter Stand nach dem Lauf).
//!
//! **AI-121:** [`CrawlRobots`] ist der Adapter `RobotsRules` für `os_fetch::robots::RobotsTxt` (Parser des Crawls,
//! Gruppenauswahl über die additive Methode `group_for`). Die Auswertung liest nur die gespeicherten robots.txt-Abrufe
//! und URLs und sendet **keinen** Request; das Ergebnis speichert `os_analyze::ai_search::access::save` (Report
//! „AI Crawler Access“, Sperren je URL für die Internal-Spalten). Sie läuft außerdem im Teilschritt „AI Search“ der
//! Crawl-Analyse der App ([`analysis_registry`], M4-S02b, Klärung K4-80) mit der zuletzt gespeicherten Auswahl.
//!
//! **AI-123:** Je internem Host einmal `/llms.txt` und `/llms-full.txt` mit dem Fetcher der Crawl-Konfiguration
//! (User-Agent, Netzwerk, Rate-Limit) und dem robots.txt-Modus des Crawls („Respektieren“: nach der gespeicherten
//! robots.txt gesperrte Dateien werden nicht abgerufen). Gelesen wird höchstens 50 MB. Verlinkte interne URLs werden
//! mit den Crawl-Daten abgeglichen; fehlen sie dort, werden sie mit „verlinkte URLs crawlen“ einmal abgerufen (ohne
//! Weiterleitung zu folgen). Ohne Schalter „KI (Vorschau)“ antworten beide Commands mit `err-ai-preview-off`.
use std::collections::{BTreeMap, BTreeSet};

use futures_util::future::BoxFuture;
use os_analyze::ai_search::access::{self, StoredAccess};
use os_analyze::ai_search::catalog::Catalog;
use os_analyze::ai_search::llms_txt::{
    self, check_full, check_llms, FetchState, FileKind, LinkCheck, LinkSource, LlmsFile,
    LlmsOptions, StoredLlms, READ_LIMIT_BYTES,
};
use os_analyze::ai_search::robots::{
    access_report, selected_entries, AccessOptions, AccessReport, GroupMatch, RobotsRules, RuleHit,
    StoredRobots, TokenSelection,
};
use os_analyze::analysis::runner::{self, StepFn};
use os_fetch::http::{Fetch, FetchOutcome, FetchRequest};
use os_model::{
    AnalysisStep, Clock, CrawlConfig, RobotsMode, RobotsUnreachablePolicy, StepState, SystemClock,
};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{json, Value};

use super::ai_preview;
use super::catalog::session;
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, Handler};
use crate::runtime::error::{parse_args, to_json};
use crate::{App, CallCtx};

/// Bezeichnung der Operation von `ai.searchRun`.
pub const OP_LABEL: &str = "op-ai-search";

/// Prüfung AI-121 in `tasks`.
pub const TASK_ROBOTS: &str = "robots";
/// Prüfung AI-123 in `tasks`.
pub const TASK_LLMS: &str = "llms";
/// Nur lesen: gespeichertes Ergebnis liefern.
pub const TASK_RESULTS: &str = "results";

/// Höchstzahl gefolgter Weiterleitungen beim Abruf einer llms.txt.
const MAX_REDIRECTS: u32 = 5;
/// Gelesene Bytes einer für den Linkabgleich abgerufenen Seite (Kopf für `noindex`).
const LINK_BODY_BYTES: u64 = 1024 * 1024;

/// Adapter: robots.txt des Crawl-Kerns (`os_fetch::robots`, CRAWL-098) hinter [`RobotsRules`] (AI-121).
pub struct CrawlRobots(pub os_fetch::robots::RobotsTxt);

impl RobotsRules for CrawlRobots {
    fn group_match(&self, token: &str) -> GroupMatch {
        match self.0.group_for(token) {
            Some("*") => GroupMatch::Wildcard,
            Some(_) => GroupMatch::Specific,
            None => GroupMatch::None,
        }
    }

    fn evaluate(&self, token: &str, path_and_query: &str) -> Option<RuleHit> {
        self.0.evaluate(token, path_and_query).map(|m| RuleHit {
            allowed: m.allowed,
            line_no: m.line_no,
            rule: m.line,
        })
    }
}

/// Parser für [`access_report`]: gespeicherter robots.txt-Text → Regeln des Crawl-Kerns.
pub fn parse_robots(body: &str) -> Box<dyn RobotsRules> {
    Box::new(CrawlRobots(os_fetch::robots::parse(body)))
}

/// Argumente von `ai.searchRun` (Felder von `AiRunArgs` plus `tokens` und `llms`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchRunArgs {
    /// `robots`, `llms`; leer = beide.
    pub tasks: Vec<String>,
    /// Aus `AiRunArgs`, hier ohne Wirkung.
    pub sample: Option<u32>,
    /// Aus `AiRunArgs`, hier ohne Wirkung (kein KI-Request).
    pub budget_micro_usd: Option<u64>,
    /// Auswahl der Tokens (AI-121); `None` = Standardauswahl.
    pub tokens: Option<Vec<String>>,
    /// Optionen von AI-123.
    pub llms: LlmsOptions,
}

impl SearchRunArgs {
    fn wants(&self, task: &str) -> bool {
        self.tasks.is_empty() || self.tasks.iter().any(|t| t == task)
    }
}

fn preview_required(app: &App) -> Result<(), CmdError> {
    if ai_preview::switch(app).is_on() {
        Ok(())
    } else {
        Err(CmdError::new(ErrorCode::Unsupported, "err-ai-preview-off"))
    }
}

/// Katalogeinträge für die Auswahl der Tokens (Oberfläche).
fn catalog_json() -> Value {
    let catalog = Catalog::builtin();
    let defaults: BTreeSet<&str> = catalog
        .default_selection()
        .iter()
        .map(|e| e.token.as_str())
        .collect();
    Value::Array(
        catalog
            .entries()
            .map(|e| {
                json!({
                    "token": e.token,
                    "operator": e.operator,
                    "category": e.category.as_str(),
                    "deprecated": e.deprecated,
                    "replacedBy": e.replaced_by,
                    "defaultSelected": defaults.contains(e.token.as_str()),
                })
            })
            .collect(),
    )
}

fn results_json(access: Option<StoredAccess>, llms: Option<StoredLlms>) -> Result<Value, CmdError> {
    Ok(json!({
        "catalog": catalog_json(),
        "access": to_json(&access)?,
        "llms": to_json(&llms)?,
    }))
}

async fn stored_results(app: &App, key: &crate::pool::CrawlKey) -> Result<Value, CmdError> {
    let (access, llms) = app
        .read_pool()
        .run(key.clone(), |file, _| {
            Ok((access::load(file.conn())?, llms_txt::load(file.conn())?))
        })
        .await?;
    results_json(access, llms)
}

/// `ai.searchRun`: Vorprüfung, dann Operation [`OP_LABEL`] mit dem gespeicherten Ergebnis als Resultat.
pub fn search_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: SearchRunArgs = if args.is_null() {
            SearchRunArgs::default()
        } else {
            parse_args(args)?
        };
        if let Some(bad) = args
            .tasks
            .iter()
            .find(|t| ![TASK_ROBOTS, TASK_LLMS, TASK_RESULTS].contains(&t.as_str()))
        {
            return Err(CmdError::invalid_input("err-ai-search-task", "tasks")
                .with_arg("task", bad.clone()));
        }
        let s = session(app, &ctx)?;
        if args.tasks.iter().all(|t| t == TASK_RESULTS) && !args.tasks.is_empty() {
            let owned = app.clone();
            let handle = app.ops().spawn(OP_LABEL, false, move |_, _| {
                Box::pin(async move { stored_results(&owned, &s.key).await })
            });
            return to_json(&handle);
        }
        if !s.writable {
            return Err(CmdError::new(ErrorCode::Permission, "err-crawl-readonly"));
        }
        let engine_running = s
            .engine
            .as_ref()
            .is_some_and(|e| e.handle.lock().unwrap_or_else(|p| p.into_inner()).is_some());
        if engine_running || s.state == os_model::CrawlState::Running {
            return Err(CmdError::new(
                ErrorCode::CrawlRunning,
                "err-ai-search-crawl-running",
            ));
        }
        let owned = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |cancel, _| {
            Box::pin(async move {
                let cfg = (*s.config).clone();
                if args.wants(TASK_ROBOTS) {
                    run_robots(&owned, &s.key, &cfg, args.tokens.clone()).await?;
                }
                if args.wants(TASK_LLMS) {
                    run_llms(&owned, &s.key, &cfg, args.llms, &cancel).await?;
                }
                stored_results(&owned, &s.key).await
            })
        });
        to_json(&handle)
    })
}

/// Optionen einer Auswertung AI-121: `tokens = None` = Standardauswahl (alle nicht veralteten Tokens). Rückgabe
/// Optionen, ausgewertete Tokens in Katalogreihenfolge und ob es die Standardauswahl ist.
fn access_options(
    cfg: &CrawlConfig,
    tokens: Option<Vec<String>>,
) -> (AccessOptions, Vec<String>, bool) {
    let mut opts = AccessOptions::from_config(cfg);
    let default_selection = tokens.is_none();
    if let Some(list) = tokens {
        opts.tokens = TokenSelection::Tokens(list);
    }
    let selected: Vec<String> = selected_entries(Catalog::builtin(), &opts.tokens)
        .into_iter()
        .map(|e| e.token.clone())
        .collect();
    (opts, selected, default_selection)
}

/// Gespeichertes Ergebnis einer Auswertung.
fn stored_access(
    report: &AccessReport,
    opts: &AccessOptions,
    selected: Vec<String>,
    default_selection: bool,
    evaluated_at: String,
) -> StoredAccess {
    StoredAccess::from_report(
        report,
        selected,
        default_selection,
        opts.unreachable_policy,
        evaluated_at,
    )
}

/// AI-121: Auswertung aus den gespeicherten Abrufen, Speichern des Ergebnisses. Kein Request.
pub async fn run_robots(
    app: &App,
    key: &crate::pool::CrawlKey,
    cfg: &CrawlConfig,
    tokens: Option<Vec<String>>,
) -> Result<(), CmdError> {
    let (opts, selected, default_selection) = access_options(cfg, tokens);
    let stored_opts = opts.clone();
    let report = app
        .read_pool()
        .run(key.clone(), move |file, _| {
            access_report(file, Catalog::builtin(), &parse_robots, &opts)
        })
        .await?;
    let stored = stored_access(
        &report,
        &stored_opts,
        selected,
        default_selection,
        app.config().clock.now().to_db(),
    );
    app.write_queue()
        .submit(key.clone(), move |conn| {
            access::save(conn, &stored, &report.urls)
        })
        .await
}

/// Schrittfunktionen der Crawl-Analyse in der App (`RunOptions.registry`, CRAWL-141): wie
/// [`runner::default_registry`], nur der Teilschritt „AI Search“ wertet AI-121 aus.
///
/// Teilschritt „AI Search“ der App (08 AI-121, Nachtrag 29.11.2026, Klärung K4-80): wertet die robots.txt der
/// Crawl-Datei für die zuletzt gewählten Tokens aus (gespeichert mit dem Ergebnis; ohne Wahl die Standardauswahl) und
/// speichert das Ergebnis wie „Zugriff auswerten“. Kein Request. Läuft nur, wenn der Teilschritt eingeschaltet ist;
/// mit Schalter „KI (Vorschau)“ aus schaltet `ai_preview::restrict` ihn vorher ab. Die llms.txt-Prüfung (AI-123) läuft
/// hier nicht (1.1 nur über die Schaltfläche, Arbeitsannahme K4-80 (b)). Die Crawl-Datei bekommt der Schritt vom
/// Runner (eigene Verbindung je Schritt innerhalb von `WriteQueue::submit_file`); die Parametertypen ergeben sich aus
/// [`StepFn`].
pub fn analysis_registry(step: AnalysisStep) -> StepFn {
    match step {
        AnalysisStep::AiSearch => |file, cfg, cancel| {
            if cancel.is_cancelled() {
                return Ok(StepState::Pending);
            }
            let tokens = access::load(file.conn())?
                .filter(|s| !s.default_selection)
                .map(|s| s.tokens);
            let (opts, selected, default_selection) = access_options(cfg, tokens);
            let report = access_report(file, Catalog::builtin(), &parse_robots, &opts)?;
            if cancel.is_cancelled() {
                return Ok(StepState::Pending);
            }
            // `StepFn` hat keine Uhr der App; Zeitpunkt nach der Systemuhr wie `RunOptions::default`.
            let at = SystemClock.now().to_db();
            let stored = stored_access(&report, &opts, selected, default_selection, at);
            access::save(file.conn(), &stored, &report.urls)?;
            Ok(StepState::Done)
        },
        other => runner::default_registry(other),
    }
}

/// Was der Crawl für die llms.txt-Prüfung liefert (ein Lesezugriff).
struct CrawlInputs {
    origins: Vec<String>,
    robots: BTreeMap<String, StoredRobots>,
}

/// Ob der robots.txt-Modus des Crawls den Abruf von `url` erlaubt (nur „Respektieren“ sperrt; gespeicherte robots.txt).
fn robots_allows(
    cfg: &CrawlConfig,
    robots: &BTreeMap<String, StoredRobots>,
    token: &str,
    url: &Url,
) -> bool {
    if cfg.robots.mode != RobotsMode::Respect {
        return true;
    }
    let origin = url.origin().ascii_serialization();
    let Some(stored) = robots.get(&origin) else {
        return true;
    };
    match stored.fetch_status.as_str() {
        "ok" | "custom" => {
            let path = match url.query() {
                Some(q) => format!("{}?{q}", url.path()),
                None => url.path().to_string(),
            };
            os_fetch::robots::parse(stored.body.as_deref().unwrap_or(""))
                .evaluate(token, &path)
                .is_none_or(|m| m.allowed)
        }
        "not_found" => true,
        _ => cfg.robots.unreachable_policy == RobotsUnreachablePolicy::AllowAll,
    }
}

/// Antwort eines Abrufs (ohne Weiterleitung bzw. am Ende der Kette).
struct Fetched {
    url: Url,
    /// 0 = keine Antwort.
    status: u16,
    content_type: String,
    size: u64,
    read_bytes: u64,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
}

/// Liegt `url` auf keinem Host der internen Ursprünge? Dann gehen keine eigenen Header dorthin (CRAWL-115). Schema und Port
/// spielen wie beim Crawl-Bereich keine Rolle.
pub(super) fn foreign<'a>(origins: impl IntoIterator<Item = &'a String>, url: &Url) -> bool {
    !origins
        .into_iter()
        .filter_map(|origin| Url::parse(origin).ok())
        .any(|origin| origin.host_str() == url.host_str())
}

async fn fetch_once(fetcher: &dyn Fetch, url: &Url, limit: u64, foreign: bool) -> Fetched {
    let result = fetcher
        .fetch_scoped(
            FetchRequest {
                attempt: 0,
                body_limit: os_fetch::BodyLimit {
                    max_decoded_bytes: limit,
                    abort_media_after: None,
                },
                url: url.clone(),
                purpose: os_fetch::FetchPurpose::Page,
                cookies: None,
                max_body_bytes: limit,
            },
            foreign,
        )
        .await;
    match result.outcome {
        FetchOutcome::Response(r) => {
            let content_type = r
                .headers
                .iter()
                .find(|(n, _)| n == "content-type")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            let size = r
                .untruncated_bytes
                .or(r.content_length)
                .unwrap_or(r.size_bytes)
                .max(r.size_bytes);
            Fetched {
                url: url.clone(),
                status: r.status,
                content_type,
                size,
                read_bytes: r.body.len() as u64,
                body: r.body.to_vec(),
                headers: r.headers,
            }
        }
        FetchOutcome::NoResponse { .. } => Fetched {
            url: url.clone(),
            status: 0,
            content_type: String::new(),
            size: 0,
            read_bytes: 0,
            body: Vec::new(),
            headers: Vec::new(),
        },
    }
}

/// Abruf mit bis zu [`MAX_REDIRECTS`] Weiterleitungen; `internal` sind die internen Ursprünge des Crawls.
async fn fetch_following(
    fetcher: &dyn Fetch,
    url: &Url,
    limit: u64,
    internal: &BTreeSet<String>,
) -> Fetched {
    let mut current = url.clone();
    let mut hops = 0;
    loop {
        let fetched = fetch_once(fetcher, &current, limit, foreign(internal, &current)).await;
        let location = (300..400).contains(&fetched.status).then(|| {
            fetched
                .headers
                .iter()
                .find(|(n, _)| n == "location")
                .and_then(|(_, v)| current.join(v).ok())
        });
        match location.flatten() {
            Some(next) if hops < MAX_REDIRECTS => {
                hops += 1;
                current = next;
            }
            _ => return fetched,
        }
    }
}

/// `noindex` im Header `X-Robots-Tag` oder in `<meta name="robots">` (einfacher Abgleich ohne DOM).
fn has_noindex(headers: &[(String, String)], body: &[u8]) -> bool {
    if headers
        .iter()
        .any(|(n, v)| n == "x-robots-tag" && v.to_ascii_lowercase().contains("noindex"))
    {
        return true;
    }
    let html = String::from_utf8_lossy(body).to_ascii_lowercase();
    html.split("<meta").skip(1).any(|tag| {
        let tag = tag.split('>').next().unwrap_or("");
        (tag.contains("name=\"robots\"")
            || tag.contains("name='robots'")
            || tag.contains("name=robots"))
            && tag.contains("noindex")
    })
}

/// AI-123: Abruf und Prüfung je internem Host, Linkabgleich, Speichern.
pub async fn run_llms(
    app: &App,
    key: &crate::pool::CrawlKey,
    cfg: &CrawlConfig,
    opts: LlmsOptions,
    cancel: &os_analyze::analysis::CancelToken,
) -> Result<(), CmdError> {
    let inputs = app
        .read_pool()
        .run(key.clone(), |file, _| {
            let origins = llms_txt::internal_origins(file.conn())?;
            let robots = os_analyze::ai_search::robots::stored_robots(file)?
                .into_iter()
                .map(|r| (r.origin.clone(), r))
                .collect();
            Ok(CrawlInputs { origins, robots })
        })
        .await?;
    let fetch_cfg = os_fetch::FetchConfig::from_crawl_config(
        cfg,
        &*app.config().secrets,
        app.config().clock.clone(),
    )
    .map_err(|e| {
        CmdError::new(ErrorCode::InvalidInput, "err-fetch-config").with_detail(e.to_string())
    })?;
    let fetcher = os_fetch::HttpFetcher::new(fetch_cfg)
        .map_err(|e| CmdError::new(ErrorCode::Internal, "err-fetch").with_detail(e.to_string()))?;
    let token = os_fetch::user_agents::resolve(&cfg.user_agent).robots_token;
    let internal: BTreeSet<String> = inputs.origins.iter().cloned().collect();

    let mut files = Vec::new();
    // Für den Linkabgleich: einmal je URL abgerufen.
    let mut fetched_links: BTreeMap<String, (Option<u16>, Option<bool>, LinkSource)> =
        BTreeMap::new();
    for origin in &inputs.origins {
        for kind in [FileKind::Llms, FileKind::LlmsFull] {
            if cancel.is_cancelled() {
                return Err(CmdError::new(ErrorCode::Cancelled, "err-cancelled"));
            }
            let Ok(url) = Url::parse(&format!("{origin}{}", kind.path())) else {
                continue;
            };
            if !robots_allows(cfg, &inputs.robots, &token, &url) {
                files.push(LlmsFile::without_content(
                    origin,
                    kind,
                    url.as_str(),
                    FetchState::BlockedByRobots,
                    None,
                    "",
                ));
                continue;
            }
            let got = fetch_following(&fetcher, &url, READ_LIMIT_BYTES, &internal).await;
            if !(200..300).contains(&got.status) {
                let state = if got.status == 0 {
                    FetchState::NoResponse
                } else {
                    FetchState::Missing
                };
                files.push(LlmsFile::without_content(
                    origin,
                    kind,
                    got.url.as_str(),
                    state,
                    Some(got.status),
                    &got.content_type,
                ));
                continue;
            }
            let parsed = match kind {
                FileKind::Llms => check_llms(&got.body),
                FileKind::LlmsFull => check_full(&got.body, got.size, opts.size_warning_bytes),
            };
            let mut file = LlmsFile::checked(
                origin,
                kind,
                got.url.as_str(),
                got.status,
                &got.content_type,
                got.size,
                got.read_bytes,
                &parsed,
            );
            if kind == FileKind::Llms {
                file.link_checks = check_links(
                    app,
                    key,
                    cfg,
                    &fetcher,
                    &inputs.robots,
                    &token,
                    &internal,
                    &got.url,
                    &parsed.links,
                    opts.crawl_links,
                    &mut fetched_links,
                )
                .await?;
            }
            file.summarize();
            files.push(file);
        }
    }
    let stored = StoredLlms {
        schema: llms_txt::SCHEMA,
        checked_at: app.config().clock.now().to_db(),
        options: opts,
        files,
    };
    app.write_queue()
        .submit(key.clone(), move |conn| llms_txt::save(conn, &stored))
        .await
}

/// Linkabgleich einer llms.txt: Crawl-Daten zuerst, sonst (mit „verlinkte URLs crawlen“) ein Abruf.
#[allow(clippy::too_many_arguments)]
async fn check_links(
    app: &App,
    key: &crate::pool::CrawlKey,
    cfg: &CrawlConfig,
    fetcher: &dyn Fetch,
    robots: &BTreeMap<String, StoredRobots>,
    token: &str,
    internal: &BTreeSet<String>,
    base: &Url,
    links: &[llms_txt::LinkItem],
    crawl_links: bool,
    fetched: &mut BTreeMap<String, (Option<u16>, Option<bool>, LinkSource)>,
) -> Result<Vec<LinkCheck>, CmdError> {
    let mut checks: Vec<LinkCheck> = links
        .iter()
        .map(|l| {
            let resolved = os_url::resolve(base, &l.href)
                .filter(|u| matches!(u.scheme(), "http" | "https"))
                .map(|u| os_url::normalize(&u));
            let (url, is_internal, source) = match &resolved {
                None if os_url::resolve(base, &l.href).is_some() => {
                    (String::new(), false, LinkSource::External)
                }
                None => (String::new(), false, LinkSource::Invalid),
                Some(n) if internal.contains(&n.origin) => {
                    (n.encoded.clone(), true, LinkSource::NotChecked)
                }
                Some(n) => (n.encoded.clone(), false, LinkSource::External),
            };
            LinkCheck {
                line: l.line,
                title: l.title.clone(),
                href: l.href.clone(),
                url,
                optional: l.optional,
                internal: is_internal,
                source,
                status_code: None,
                indexable: None,
            }
        })
        .collect();
    let wanted: Vec<String> = checks
        .iter()
        .filter(|c| c.internal)
        .map(|c| c.url.clone())
        .collect();
    let known = app
        .read_pool()
        .run(key.clone(), move |file, _| {
            let mut out = BTreeMap::new();
            for url in wanted {
                if let Some(state) = llms_txt::crawled_link(file.conn(), &url)? {
                    out.insert(url, state);
                }
            }
            Ok(out)
        })
        .await?;
    for c in checks.iter_mut().filter(|c| c.internal) {
        if let Some(k) = known.get(&c.url) {
            if k.robots_blocked {
                c.source = LinkSource::BlockedByRobots;
            } else {
                c.source = LinkSource::Crawl;
                c.status_code = Some(k.status_code);
                c.indexable = Some(k.indexable);
            }
            continue;
        }
        if !crawl_links {
            continue;
        }
        if let Some((status, indexable, source)) = fetched.get(&c.url) {
            c.status_code = *status;
            c.indexable = *indexable;
            c.source = *source;
            continue;
        }
        let Ok(target) = Url::parse(&c.url) else {
            continue;
        };
        let entry = if robots_allows(cfg, robots, token, &target) {
            let got = fetch_once(
                fetcher,
                &target,
                LINK_BODY_BYTES,
                foreign(internal, &target),
            )
            .await;
            let indexable =
                (200..300).contains(&got.status) && !has_noindex(&got.headers, &got.body);
            (Some(got.status), Some(indexable), LinkSource::Fetched)
        } else {
            (None, None, LinkSource::BlockedByRobots)
        };
        fetched.insert(c.url.clone(), entry);
        c.status_code = entry.0;
        c.indexable = entry.1;
        c.source = entry.2;
    }
    Ok(checks)
}

/// Umgesetzte Commands des KI-Katalogs (M4-F02) dieses Bereichs.
pub fn handler(name: &str) -> Option<Handler> {
    match name {
        "ai.searchRun" => Some(search_run),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-121 [M4]
    // Der Adapter liefert die Gruppenauswahl und Regeln des Crawl-Parsers.
    #[test]
    fn adapter_maps_group_and_rule_of_the_crawl_parser() {
        let rules = parse_robots("User-agent: GPTBot\nDisallow: /\n\nUser-agent: *\nAllow: /\n");
        assert_eq!(rules.group_match("GPTBot"), GroupMatch::Specific);
        assert_eq!(rules.group_match("OAI-SearchBot"), GroupMatch::Wildcard);
        let hit = rules.evaluate("GPTBot", "/").unwrap();
        assert_eq!(
            (hit.allowed, hit.line_no, hit.rule.as_str()),
            (false, 2, "Disallow: /")
        );
        assert_eq!(
            rules.evaluate("OAI-SearchBot", "/").map(|h| h.allowed),
            Some(true)
        );
        let none = parse_robots("User-agent: GPTBot\nDisallow: /\n");
        assert_eq!(none.group_match("ClaudeBot"), GroupMatch::None);
    }

    // spec: AI-123
    #[test]
    fn noindex_in_header_or_meta() {
        assert!(has_noindex(
            &[("x-robots-tag".into(), "NOINDEX".into())],
            b""
        ));
        assert!(has_noindex(
            &[],
            b"<head><META name=\"robots\" content=\"noindex,follow\"></head>"
        ));
        assert!(!has_noindex(
            &[],
            b"<meta name=\"description\" content=\"noindex\">"
        ));
        assert!(!has_noindex(&[], b"<p>noindex</p>"));
    }

    // spec: AI-123
    #[test]
    fn tasks_default_to_both_checks() {
        let all = SearchRunArgs::default();
        assert!(all.wants(TASK_ROBOTS) && all.wants(TASK_LLMS));
        let only: SearchRunArgs =
            serde_json::from_value(json!({"tasks": ["robots"], "tokens": ["GPTBot"]})).unwrap();
        assert!(only.wants(TASK_ROBOTS) && !only.wants(TASK_LLMS));
        assert_eq!(only.tokens.as_deref(), Some(&["GPTBot".to_string()][..]));
        assert!(only.llms.crawl_links);
        let read: SearchRunArgs = serde_json::from_value(json!({"tasks": ["results"]})).unwrap();
        assert!(!read.wants(TASK_ROBOTS) && !read.wants(TASK_LLMS));
    }
}

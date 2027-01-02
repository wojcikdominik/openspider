//! Lebenszyklus: Fortsetzen nach Pause, Absturz oder Limit und Konfigurationsänderung während der Pause
//! (CRAWL-125, CRAWL-126, CRAWL-128).
//!
//! **Fortsetzen** ([`resume_crawl`]): Zustand und Warteschlange liegen in der Crawl-Datei (`resume.rs`). Der
//! Aufruf prüft zuerst den Zustand (`Pausiert` und `Unterbrochen` lassen sich fortsetzen, `Abgeschlossen` nur mit
//! nicht leerer Warteschlange – z. B. nach einem Limit –, `Fehlgeschlagen`, ein lebender Lauf und jeder Crawl mit
//! Endgrund `stopped` nicht: „Gestoppt ist endgültig“, CRAWL-128, AGENT-020), wendet
//! die geänderte Konfiguration an, verwirft Warteschlangeneinträge, die die Include/Exclude-Regeln jetzt
//! ausschließen, setzt `owner_kind`/`owner_pid` neu und startet denselben Lauf wie `start_crawl`.
//!
//! **Änderbar in der Pause:** Limits, Include/Exclude, Geschwindigkeit/Threads, Erfassungsschalter,
//! Speichern/Crawlen-Schalter, User-Agent, Header, Authentifizierung (wirken auf noch nicht abgerufene URLs;
//! den Abrufer baut der Aufrufer aus der neuen Konfiguration). **Nicht änderbar:** Modus, Start-URL (nicht Teil
//! der Konfiguration), Crawl-Bereich, Rendering-Modus – [`check_config_change`] weist sie mit „neuer Crawl
//! nötig“ ab. [`apply_paused_config`] wendet eine Änderung sofort an (Konfigurationsdialog „OK“): sie speichert
//! die Konfiguration und verwirft passende Warteschlangeneinträge, damit der Zähler „verbleibend“ gleich sinkt.
//!
//! **Stoppen ohne laufende Engine** ([`stop_unowned`]): Ein pausierter oder unterbrochener Crawl wird mit einem
//! dauerhaften Commit endgültig beendet (UI-003 „Stoppen“ aus „Pausiert“, AGENT-020 `stop_crawl`).
//!
//! **Zielschutz** (06 OUT-275, Klärungen 7 und 8): Jeder Lauf hält in `crawl_meta` fest, ob er unter Zielschutz stand
//! (`private_targets`, `private_targets_exceptions`, Manifest). Ein mit `block` begonnener Crawl wird nur mit einem Abrufer
//! weitergeführt, der selbst Schutz mit `block` meldet ([`os_fetch::Fetch::target_protection`]); Fortsetzen, URLs
//! hinzufügen und Neu crawlen weisen ihn sonst mit [`EngineError::PrivateTargetsRequired`] ab, bevor etwas geschrieben oder
//! abgerufen wird ([`ensure_protection`]). So läuft auch ein künftiger Weg nie ungeschützt weiter.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use os_fetch::guard::{PrivateTargets, TargetProtection};
use os_fetch::Fetch;
use os_model::{
    CrawlConfig, CrawlMode, CrawlState, EndReason, NotCrawledReason, QueueOp, Timestamp, UrlId,
    UrlState, UrlUpdate, WriteBatch,
};
use os_store::meta::RunProtection;
use os_store::{CrawlFile, OpenMode, SqliteSink};
use os_url::{RuleDecision, RuleSet, Scope};

use crate::crawl::{self, CrawlHandle, Setup, MAX_THREADS};
use crate::error::EngineError;
use crate::frontier::{CrawlScope, COUNTER_EXCLUDED, COUNTER_NOT_INCLUDED};
use crate::position_rules::PositionRules;
use crate::resume::{self, PrimedFetch};
use crate::types::{CrawlSummary, EngineDeps};

/// Zustandsangabe eines gestoppten Crawls in Ablehnungen (CRAWL-128: CLI, MCP und Engine nennen denselben Hinweis).
pub const STOPPED_IS_FINAL: &str = "gestoppt – endgültig beendet";

/// Ablehnung für jeden Crawl mit Endgrund `stopped` (CRAWL-128, UI-003, AGENT-020: „Gestoppt ist endgültig“).
pub fn stopped_error() -> EngineError {
    EngineError::Invalid(format!(
        "Der Crawl ist {STOPPED_IS_FINAL} und lässt sich nicht fortsetzen – für weitere URLs einen neuen Crawl starten"
    ))
}

/// Zielschutz eines Laufs nach der Meldung des Abrufers (06 OUT-275): `block` nur bei einem Abrufer, der Schutz mit
/// `block` meldet; eine Positivliste zählt nur dann. Ein geschützter Abrufer im Modus `allow` (MCP mit
/// `allow_private_targets = true`) zählt wie ein ungeschützter als `allow` (Klärung 8).
pub fn run_protection(protection: TargetProtection) -> RunProtection {
    match protection {
        TargetProtection::Guarded {
            private_targets: PrivateTargets::Block,
            exceptions,
        } => RunProtection::block(exceptions),
        _ => RunProtection::default(),
    }
}

/// Rückfall der Engine (06 OUT-275, Klärung 7): Ein Crawl, dessen bisherige Läufe alle unter Zielschutz standen
/// (`private_targets = block`), wird nur mit einem Lauf unter Zielschutz weitergeführt.
pub fn ensure_protection(file: &CrawlFile, run: RunProtection) -> Result<(), EngineError> {
    if !run.block && file.started_protected()? {
        return Err(EngineError::PrivateTargetsRequired);
    }
    Ok(())
}

/// Ergebnis von [`apply_paused_config`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PausedConfigReport {
    /// Warteschlangeneinträge, die die neuen Regeln verworfen haben.
    pub queue_removed: u64,
    /// Einträge, die in der Warteschlange bleiben.
    pub queue_remaining: u64,
}

fn changed(name: &str) -> EngineError {
    EngineError::Invalid(format!(
        "{name} lässt sich bei einem begonnenen Crawl nicht ändern – neuer Crawl nötig"
    ))
}

/// Prüft, ob die neue Konfiguration für einen pausierten oder fortgesetzten Crawl zulässig ist.
pub fn check_config_change(old: &CrawlConfig, new: &CrawlConfig) -> Result<(), EngineError> {
    if old.mode != new.mode {
        return Err(changed("Der Modus"));
    }
    let (a, b) = (&old.scope, &new.scope);
    if a.all_subdomains != b.all_subdomains
        || a.subfolder_only != b.subfolder_only
        || a.crawl_outside_start_folder != b.crawl_outside_start_folder
    {
        return Err(changed("Der Crawl-Bereich"));
    }
    if old.rendering.mode != new.rendering.mode {
        return Err(changed("Der Rendering-Modus"));
    }
    Ok(())
}

fn join_err(e: tokio::task::JoinError) -> EngineError {
    EngineError::Join(e.to_string())
}

/// Ob ein Prozess den Crawl gerade abarbeitet (Zustand „Running“ mit frischem Heartbeat) oder ein anderer Prozess
/// ihn als aktiver Besitzer führt (08 AI-020 [M4], Wirkung b: z. B. ein KI-Lauf auf einem abgeschlossenen oder
/// pausierten Crawl). Ein aktiver Besitzer mit der eigenen PID hält den eigenen Prozess nicht auf, außer seine Engine
/// wartet gerade auf pausierte Hosts (CRAWL-149: `Paused` mit laufender Engine).
pub(crate) fn ensure_not_running(
    file: &CrawlFile,
    deps: &EngineDeps,
) -> Result<CrawlState, EngineError> {
    let state = file.effective_state(&*deps.clock)?;
    let occupancy = file.occupancy(&*deps.clock)?;
    if state == CrawlState::Running
        || occupancy.foreign_active_owner(std::process::id())
        || waits_for_hosts(file, &occupancy)?
    {
        let pid = file.get_meta("owner_pid")?.unwrap_or_default();
        let who = if pid.is_empty() {
            String::new()
        } else {
            format!(" (Prozess {pid})")
        };
        return Err(EngineError::Invalid(format!(
            "Der Crawl läuft noch{who} – pausieren oder beenden, dann fortsetzen"
        )));
    }
    Ok(state)
}

/// Ob eine laufende Engine auf pausierte Hosts wartet.
fn waits_for_hosts(
    file: &CrawlFile,
    occupancy: &os_store::owner::Occupancy,
) -> Result<bool, EngineError> {
    Ok(occupancy.active_owner
        && file.meta()?.state == CrawlState::Paused
        && file.get_meta("pause_reason")?.as_deref() == Some(crate::host_pause::PAUSE_REASON))
}

/// Verwirft Warteschlangeneinträge, die die Regeln in `cfg` ausschließen; die Start-URL ist ausgenommen.
fn purge_queue(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    start_encoded: Option<&str>,
    deps: &EngineDeps,
) -> Result<u64, EngineError> {
    // eigener RuleSet: die Trefferzähler des Laufs bleiben unberührt
    let rules = RuleSet::compile(
        &cfg.scope.include,
        &cfg.scope.exclude,
        cfg.scope.regex_partial_match,
    )
    .map_err(|e| EngineError::Invalid(e.to_string()))?;
    if cfg.scope.include.is_empty() && cfg.scope.exclude.is_empty() {
        return Ok(0);
    }
    let mut batch = WriteBatch::default();
    let (mut excluded, mut not_included) = (0i64, 0i64);
    {
        let mut stmt = file
            .conn()
            .prepare("SELECT q.url_id, u.url FROM queue q JOIN urls u ON u.id = q.url_id")
            .map_err(os_store::StoreError::from)?;
        let mut rows = stmt.query([]).map_err(os_store::StoreError::from)?;
        while let Some(row) = rows.next().map_err(os_store::StoreError::from)? {
            let id = UrlId(row.get(0).map_err(os_store::StoreError::from)?);
            let url: String = row.get(1).map_err(os_store::StoreError::from)?;
            if start_encoded == Some(url.as_str()) {
                continue;
            }
            let reason = match rules.decide(&url) {
                RuleDecision::Allowed => continue,
                RuleDecision::Excluded(_) => {
                    excluded += 1;
                    NotCrawledReason::Excluded
                }
                RuleDecision::NotIncluded => {
                    not_included += 1;
                    NotCrawledReason::NotIncluded
                }
            };
            batch.queue.push(QueueOp::Pop { id });
            batch.url_updates.push(UrlUpdate::State {
                id,
                state: UrlState::Discovered,
                reason: Some(reason),
            });
            batch
                .url_updates
                .push(UrlUpdate::InTables { id, value: false });
        }
    }
    let removed = (excluded + not_included) as u64;
    if removed == 0 {
        return Ok(0);
    }
    if excluded > 0 {
        batch
            .counters
            .push((COUNTER_EXCLUDED.to_string(), excluded));
    }
    if not_included > 0 {
        batch
            .counters
            .push((COUNTER_NOT_INCLUDED.to_string(), not_included));
    }
    let mut sink = SqliteSink::open(file.path(), deps.profile)?.with_clock(deps.clock.clone());
    os_store::CrawlSink::write(&mut sink, batch)?;
    Ok(removed)
}

fn queue_len(file: &CrawlFile) -> Result<u64, EngineError> {
    let n: i64 = file
        .conn()
        .query_row("SELECT COUNT(*) FROM queue", [], |r| r.get(0))
        .map_err(os_store::StoreError::from)?;
    Ok(n.max(0) as u64)
}

fn start_encoded(file: &CrawlFile) -> Result<Option<String>, EngineError> {
    Ok(file.meta()?.start_url)
}

/// Wendet eine geänderte Konfiguration auf einen pausierten (oder unterbrochenen, beendeten) Crawl an: prüft
/// die Änderung ([`check_config_change`]), speichert die Konfiguration in der Datei und verwirft
/// Warteschlangeneinträge, die Include/Exclude jetzt ausschließen. Ein laufender Crawl wird abgewiesen.
pub fn apply_paused_config(
    file: &Path,
    new: &CrawlConfig,
    deps: &EngineDeps,
) -> Result<PausedConfigReport, EngineError> {
    let handle = CrawlFile::open(file, OpenMode::ReadWrite)?;
    ensure_not_running(&handle, deps)?;
    let old = handle.config()?;
    check_config_change(&old, new)?;
    crawl::check_rendering(new)?;
    PositionRules::compile(new)?;
    let mut cfg = new.clone();
    cfg.speed.threads = cfg.speed.threads.clamp(1, MAX_THREADS);
    // ungültige Regeln vor dem Speichern abweisen
    RuleSet::compile(
        &cfg.scope.include,
        &cfg.scope.exclude,
        cfg.scope.regex_partial_match,
    )
    .map_err(|e| EngineError::Invalid(e.to_string()))?;
    handle.set_config_with_clock(&cfg, &*deps.clock)?;
    let start = start_encoded(&handle)?;
    let removed = purge_queue(&handle, &cfg, start.as_deref(), deps)?;
    Ok(PausedConfigReport {
        queue_removed: removed,
        queue_remaining: queue_len(&handle)?,
    })
}

/// Alles, was `resume_crawl` ohne Async vorbereitet.
struct Prepared {
    setup_cfg: Arc<CrawlConfig>,
    rules: RuleSet,
    restored: resume::Restored,
    scope: CrawlScope,
    start_encoded: String,
    seeds: Vec<crate::sitemaps::SitemapSeed>,
    rejected_sitemaps: Vec<crate::sitemaps::RejectedSitemap>,
    crawl_id: os_model::CrawlId,
    started_at: Timestamp,
    elapsed: Duration,
    paused_total: Duration,
    mode: CrawlMode,
    first: WriteBatch,
}

fn millis_between(later: Timestamp, earlier: Timestamp) -> Duration {
    Duration::from_millis(
        u64::try_from((later.unix_millis() - earlier.unix_millis()).max(0)).unwrap_or(0),
    )
}

fn prepare(
    path: &Path,
    config: Option<CrawlConfig>,
    deps: &EngineDeps,
    run: RunProtection,
) -> Result<Prepared, EngineError> {
    let file = CrawlFile::open(path, OpenMode::ReadWrite)?;
    let state = ensure_not_running(&file, deps)?;
    // OUT-275 (Klärung 7): vor jeder Änderung der Datei und vor jedem Abruf.
    ensure_protection(&file, run)?;
    let meta = file.meta()?;
    if meta.end_reason == Some(EndReason::Stopped) {
        return Err(stopped_error());
    }
    match state {
        CrawlState::Failed => {
            return Err(EngineError::Invalid(
                "Der Crawl ist fehlgeschlagen und lässt sich nicht fortsetzen".to_string(),
            ))
        }
        CrawlState::Completed if queue_len(&file)? == 0 => {
            return Err(EngineError::Invalid(
                "Der Crawl ist abgeschlossen (Warteschlange leer) – es gibt nichts fortzusetzen"
                    .to_string(),
            ))
        }
        _ => {}
    }

    let old = file.config()?;
    let mut cfg = match config {
        Some(new) => {
            check_config_change(&old, &new)?;
            file.set_config_with_clock(&new, &*deps.clock)?;
            new
        }
        None => old,
    };
    cfg.mode = meta.mode;
    cfg.speed.threads = cfg.speed.threads.clamp(1, MAX_THREADS);
    crawl::check_rendering(&cfg)?;
    PositionRules::compile(&cfg)?;
    let rules = RuleSet::compile(
        &cfg.scope.include,
        &cfg.scope.exclude,
        cfg.scope.regex_partial_match,
    )
    .map_err(|e| EngineError::Invalid(e.to_string()))?;
    let start_enc = meta.start_url.clone();
    purge_queue(&file, &cfg, start_enc.as_deref(), deps)?;

    let mut restored = resume::restore(&file, &cfg, meta.mode, true)?;
    crate::frontier::restore_follow_chains(
        &file,
        &cfg,
        &mut restored.core,
        &restored.own_checks.ids,
    )?;
    crate::session_guard::initialize(&mut restored.core, &cfg, deps)?;
    crate::pattern_guard::restore(&mut restored.core, &file, &cfg, deps.clock.clone())?;
    let (scope, start_encoded, start_url) = match meta.mode {
        CrawlMode::Serp => return Err(EngineError::Invalid(
            "SERP-Entwürfe werden offline importiert; für neue Werte die Datei erneut hochladen"
                .into(),
        )),
        CrawlMode::Spider => {
            let enc = start_enc.ok_or_else(|| {
                EngineError::Invalid("Die Crawl-Datei enthält keine Start-URL".to_string())
            })?;
            let norm = os_url::parse_start_url(&enc)
                .map_err(|e| EngineError::Invalid(format!("Start-URL: {e}")))?;
            (
                CrawlScope::new(Scope::new(&norm, &cfg.scope).with_cdns(&cfg.cdns)),
                norm.encoded.clone(),
                Some(norm.url),
            )
        }
        CrawlMode::List => {
            let anchor = restored
                .anchor
                .as_deref()
                .and_then(|a| os_url::parse_start_url(a).ok())
                .ok_or_else(|| {
                    EngineError::Invalid("Die Crawl-Datei enthält keine Listen-URL".to_string())
                })?;
            let hosts = std::mem::take(&mut restored.list_hosts);
            (
                CrawlScope::with_hosts(Scope::new(&anchor, &cfg.scope).with_cdns(&cfg.cdns), hosts),
                String::new(),
                None,
            )
        }
    };

    // Zeiten: Die Zeit zwischen Pause (bzw. letztem Heartbeat) und jetzt gilt als Pause.
    let now = deps.clock.now();
    let started_at = meta.started_at.unwrap_or(now);
    let paused_before = file
        .get_meta("paused_total_ms")?
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let paused_from = file
        .get_meta("paused_at")?
        .filter(|v| !v.is_empty())
        .and_then(|v| Timestamp::from_db(&v).ok())
        .or(meta.heartbeat_at)
        .unwrap_or(now);
    let gap = millis_between(now, paused_from);
    let paused_total = Duration::from_millis(paused_before) + gap;
    let elapsed = millis_between(now, started_at);

    let mut first = WriteBatch {
        meta: vec![
            (
                "state".to_string(),
                CrawlState::Running.as_str().to_string(),
            ),
            ("heartbeat_at".to_string(), now.to_db()),
            ("owner_kind".to_string(), deps.owner_kind.to_string()),
            ("owner_pid".to_string(), std::process::id().to_string()),
            ("ended_at".to_string(), String::new()),
            ("end_reason".to_string(), String::new()),
            ("paused_at".to_string(), String::new()),
            ("pause_reason".to_string(), String::new()),
            (
                "paused_total_ms".to_string(),
                paused_total.as_millis().to_string(),
            ),
        ],
        ..WriteBatch::default()
    };
    // CRAWL-130: Nach einem Absturz während des Abschlusses steht `finishing` noch in der Datei; der neue Lauf ruft wieder ab.
    let stale = file
        .get_meta("progress_snapshot")?
        .and_then(|v| serde_json::from_str::<os_model::Progress>(&v).ok())
        .filter(|p| p.finishing);
    // OUT-286: Der neue Besitzer meldet selbst, ob er Anforderungen annimmt; die Angabe eines früheren gilt nicht weiter.
    if file.get_meta("control")?.is_some_and(|v| v == "1")
        && !os_store::owner::is_own_pid(file.get_meta("owner_pid")?.as_deref(), std::process::id())
    {
        first.meta.push(("control".to_string(), String::new()));
    }
    if let Some(mut progress) = stale {
        progress.finishing = false;
        first
            .meta
            .extend(crate::crawl::snapshot_batch(&progress)?.meta);
    }
    // OUT-275 (Klärung 8): Zielschutz über alle Läufe; ein fehlender Wert (ältere Datei) gilt als `allow`.
    first.meta.extend(file.protection_after_run(run)?);
    if let Some(guard) = &mut restored.core.pattern_guard {
        first.trap_evidence = guard.take_evidence();
    }
    // CRAWL-010: Datei einer älteren Version, die externe Prüfungen auf dem eigenen Host noch nicht kennzeichnet.
    for id in &restored.own_checks.backfill {
        let resource = restored.core.resource_limits.kind_of(*id).is_some();
        crate::external_checks::mark(&mut first, *id, resource);
    }
    // CRAWL-148: Verworfene Sitemap-Angaben stehen je Datei einmal im Crawl-Log; neu ist nur, was in der Pause dazukam.
    let (seeds, rejected) = crawl::initial_sitemap_seeds(&cfg, start_url.as_ref());
    let mut rejected_sitemaps = Vec::new();
    for entry in rejected {
        let known: bool = file
            .conn()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM crawl_events WHERE code = ?1 AND message = ?2)",
                [crate::sitemaps::ENTRY_REJECTED, &entry.message()],
                |r| r.get(0),
            )
            .map_err(os_store::StoreError::from)?;
        if !known {
            first.events.push(entry.event(now));
            rejected_sitemaps.push(entry);
        }
    }
    if let Some(message) = crate::disk_guard::start_warning(path) {
        first.events.push(os_model::CrawlEvent {
            at: now,
            kind: "warn".to_string(),
            code: "disk_space_low".to_string(),
            message,
        });
    }

    Ok(Prepared {
        setup_cfg: Arc::new(cfg),
        rules,
        restored,
        scope,
        start_encoded,
        seeds,
        rejected_sitemaps,
        crawl_id: meta.crawl_id,
        started_at,
        elapsed,
        paused_total,
        mode: meta.mode,
        first,
    })
}

/// Setzt einen pausierten oder abgebrochenen Crawl fort (optional mit geänderter Konfiguration).
///
/// Der Abrufer gehört zur Konfiguration (User-Agent, Header, Authentifizierung, Auflösung): Wer sie in der
/// Pause geändert hat, übergibt einen neu gebauten Abrufer. Die robots.txt-Dateien bereits bekannter Hosts
/// kommen aus der Crawl-Datei und werden nicht noch einmal abgerufen.
pub async fn resume_crawl<F: Fetch>(
    fetcher: Arc<F>,
    file: PathBuf,
    config: Option<CrawlConfig>,
    mut deps: EngineDeps,
) -> Result<CrawlHandle, EngineError> {
    // M4-D05 (08 AI-020 [M4], Nachtrag K4-13): Fortsetzen setzt die KI-Warteschlange mit fort – dieselbe Laufzeile,
    // offene Einträge der bereits gecrawlten URLs.
    deps.ai_queue = deps.ai_queue.take().map(crate::ai_queue::resuming);
    let run = run_protection(fetcher.target_protection());
    let prepared = {
        let (path, deps) = (file.clone(), deps.clone());
        tokio::task::spawn_blocking(move || prepare(&path, config, &deps, run))
            .await
            .map_err(join_err)??
    };
    let Prepared {
        setup_cfg,
        rules,
        mut restored,
        scope,
        start_encoded,
        mut seeds,
        rejected_sitemaps,
        crawl_id,
        started_at,
        elapsed,
        paused_total,
        mode,
        first,
    } = prepared;
    if mode != CrawlMode::Serp && deps.renderer.is_none() {
        Box::pin(crate::render_glue::Session::preflight(
            &*fetcher, &setup_cfg,
        ))
        .await?;
    }

    // Sitemaps: bereits abgerufene Dateien überspringt der Ingest (`Core::sitemap_keys`); noch fehlende
    // (neu konfigurierte, durch einen Abbruch verlorene) werden jetzt geholt.
    if mode == CrawlMode::List {
        for s in std::mem::take(&mut restored.list_sitemaps) {
            if let Ok(norm) = os_url::parse_start_url(&s) {
                seeds.push(crate::sitemaps::SitemapSeed {
                    url: norm.url,
                    found_via: "list".to_string(),
                });
            }
        }
    }

    let writer = crate::writer_thread::WriterThread::spawn(crawl::open_sink(&deps, &file)?);
    if writer.sender().send(first).await.is_err() {
        return Err(match writer.finish().err() {
            Some(e) => EngineError::Store(e),
            None => EngineError::Join("Writer-Thread ist beendet".to_string()),
        });
    }
    let primed_origins: HashSet<String> = restored
        .primed
        .iter()
        .map(|(_, p)| p.origin.clone())
        .collect();
    let primed_fetch = Arc::new(PrimedFetch::new(fetcher, &restored.primed));
    Ok(crawl::launch(Setup {
        fetcher: primed_fetch,
        cfg: setup_cfg,
        rules,
        deps,
        file,
        crawl_id,
        core: restored.core,
        scope,
        start_encoded,
        writer,
        tracker_started_at: started_at,
        tracker_elapsed: elapsed,
        crawled: restored.crawled,
        paused_total,
        primed_origins,
        seeds,
        rejected_sitemaps,
    }))
}

/// Nimmt zusätzliche URLs atomar in Frontier und Writer auf.
pub(crate) fn admit_added<F: os_fetch::Fetch>(
    core: &mut crate::frontier::Core,
    urls: &[String],
    shared: &crate::worker::Shared<F>,
) -> Result<crate::AddUrlsSummary, EngineError> {
    let slot = shared.writer.try_reserve().map_err(|_| {
        EngineError::Invalid("Schreibwarteschlange belegt – erneut versuchen".into())
    })?;
    let (summary, batch) = added_batch(core, urls, &shared.cfg, &shared.scope, &shared.rules)?;
    slot.send(batch);
    shared.ctl.notify.notify_one();
    Ok(summary)
}

fn added_batch(
    core: &mut crate::frontier::Core,
    urls: &[String],
    cfg: &CrawlConfig,
    scope: &impl crate::frontier::Classify,
    rules: &RuleSet,
) -> Result<(crate::AddUrlsSummary, WriteBatch), EngineError> {
    use crate::frontier::{Cand, FoundVia, Purpose};
    if cfg.mode != CrawlMode::Spider {
        return Err(EngineError::Invalid(
            "URLs hinzufügen verlangt einen Spider-Crawl".into(),
        ));
    }
    let mut summary = crate::AddUrlsSummary::default();
    let mut batch = WriteBatch::default();
    for raw in urls {
        let Ok(url) = url::Url::parse(raw.trim()) else {
            summary.invalid += 1;
            continue;
        };
        if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
            summary.invalid += 1;
            continue;
        }
        let norm = os_url::normalize(&url);
        // Eine am Musterdeckel abgewiesene URL wird nachgeholt, wenn der Nutzer sie von Hand hinzufügt (CRAWL-152).
        if core.lookup(&norm.encoded).is_some_and(|known| {
            !core
                .pattern_guard
                .as_ref()
                .is_some_and(|g| g.is_rejected(known.id))
        }) {
            summary.duplicates += 1;
            continue;
        }
        if scope.classify(&norm) != os_url::ScopeClass::Internal
            || !matches!(rules.decide(&norm.encoded), RuleDecision::Allowed)
        {
            summary.excluded += 1;
            continue;
        }
        core.discover(
            &Cand {
                norm: &norm,
                internal: true,
                kind: os_model::DiscoveryKind::ListInput,
                via: FoundVia::Added,
                resource: None,
                store: true,
                crawl: true,
                reason: None,
                resource_like: false,
                apply_rules: true,
                purpose: Purpose::Page,
                source: None,
            },
            None,
            0,
            0,
            rules,
            &mut batch,
        );
        summary.added += 1;
    }
    if summary.added > 0 {
        batch.meta.extend([
            ("analysis_stale".into(), "1".into()),
            ("analysis_state".into(), "stale".into()),
        ]);
    }
    Ok((summary, batch))
}

/// Reiht URLs in eine geöffnete, nicht laufende Datei ein. Der Aufrufer setzt sie anschließend fort. Ohne Abrufer gilt
/// das Einreihen als ungeschützter Weg (siehe [`add_urls_to_file_for`]).
pub fn add_urls_to_file(
    file: &mut CrawlFile,
    urls: &[String],
    cfg: &CrawlConfig,
) -> Result<crate::AddUrlsSummary, EngineError> {
    add_urls_to_file_for(file, urls, cfg, TargetProtection::Unprotected)
}

/// Wie [`add_urls_to_file`] für einen Aufrufer, der die eingereihten URLs mit einem Abrufer weiterführt, der
/// `protection` meldet (06 OUT-275, Klärung 7: die Desktop-App führt einen mit `block` begonnenen Crawl geschützt
/// weiter). Ein mit `block` begonnener Crawl nimmt URLs nur an, wenn `protection` Schutz mit `block` meldet; das
/// Fortsetzen prüft den tatsächlichen Abrufer danach noch einmal ([`ensure_protection`]).
pub fn add_urls_to_file_for(
    file: &mut CrawlFile,
    urls: &[String],
    cfg: &CrawlConfig,
    protection: TargetProtection,
) -> Result<crate::AddUrlsSummary, EngineError> {
    use os_store::CrawlSink;
    let meta = file.meta()?;
    if file.effective_state(&os_model::SystemClock)? == CrawlState::Running
        || meta.state == CrawlState::Failed
    {
        return Err(EngineError::Invalid(
            "Der Crawl kann keine zusätzlichen URLs aufnehmen".into(),
        ));
    }
    // Ein gestoppter Crawl wird nicht fortgesetzt (CRAWL-128); eingereihte URLs blieben sonst liegen.
    if meta.end_reason == Some(EndReason::Stopped) {
        return Err(stopped_error());
    }
    // OUT-275 (Klärung 7): Das Einreihen ohne Abrufer gilt als ungeschützter Weg; einen mit `block` begonnenen Crawl
    // nehmen nur die laufende Engine dieses Crawls (`CrawlHandle::add_urls`) und ein Aufrufer mit geschütztem Abrufer an.
    ensure_protection(file, run_protection(protection))?;
    // 08 AI-020 [M4] (Wirkung b, „URLs hinzufügen“): ein anderer Prozess führt den Crawl als aktiver Besitzer.
    let occupancy = file.occupancy(&os_model::SystemClock)?;
    if occupancy.foreign_active_owner(std::process::id()) || waits_for_hosts(file, &occupancy)? {
        return Err(EngineError::Invalid(format!(
            "Der Crawl läuft noch (Prozess {}) – pausieren oder beenden, dann URLs hinzufügen",
            occupancy.owner_pid.as_deref().unwrap_or_default()
        )));
    }
    let start = meta
        .start_url
        .ok_or_else(|| EngineError::Invalid("Start-URL fehlt".into()))?;
    let norm = os_url::parse_start_url(&start).map_err(|e| EngineError::Invalid(e.to_string()))?;
    check_config_change(&file.config()?, cfg)?;
    let rules = RuleSet::compile(
        &cfg.scope.include,
        &cfg.scope.exclude,
        cfg.scope.regex_partial_match,
    )
    .map_err(|e| EngineError::Invalid(e.to_string()))?;
    let scope = CrawlScope::new(Scope::new(&norm, &cfg.scope).with_cdns(&cfg.cdns));
    let mut restored = resume::restore(file, cfg, meta.mode, true)?;
    crate::pattern_guard::restore(
        &mut restored.core,
        file,
        cfg,
        Arc::new(os_model::SystemClock),
    )?;
    let (summary, batch) = added_batch(&mut restored.core, urls, cfg, &scope, &rules)?;
    let mut sink = SqliteSink::open(file.path(), os_store::StorageProfile::Balanced)?;
    sink.write(batch)?;
    sink.checkpoint()?;
    Ok(summary)
}

/// Beendet einen pausierten oder unterbrochenen Crawl, den keine Engine abarbeitet, endgültig (UI-003 „Stoppen“ aus
/// „Pausiert“, AGENT-020 `stop_crawl`, CRAWL-126): ein Commit mit `synchronous = FULL` setzt Zustand `Completed`,
/// Endgrund `stopped`, `ended_at`/`heartbeat_at` und gibt `owner_pid` frei; die Warteschlange bleibt erhalten. Danach
/// läuft der Hook wie nach einem regulären Ende (CRAWL-141). Ein laufender oder schon beendeter Crawl wird abgewiesen.
pub fn stop_unowned(path: &Path, deps: &EngineDeps) -> Result<CrawlSummary, EngineError> {
    let file = CrawlFile::open(path, OpenMode::ReadWrite)?;
    let state = ensure_not_running(&file, deps)?;
    let meta = file.meta()?;
    if !matches!(state, CrawlState::Paused | CrawlState::Incomplete) {
        return Err(EngineError::Invalid(format!(
            "Der Crawl ist bereits beendet ({})",
            state.as_str()
        )));
    }
    let now = deps.clock.now().to_db();
    let conn = file.conn();
    conn.pragma_update(None, "synchronous", "FULL")
        .map_err(os_store::StoreError::from)?;
    // Ein atomarer Commit; die Schreibsperre vor dem Schreiben (wie die Stopp-Prüfung der App).
    conn.execute_batch("BEGIN IMMEDIATE")
        .map_err(os_store::StoreError::from)?;
    let written = [
        ("state", CrawlState::Completed.as_str()),
        ("end_reason", EndReason::Stopped.as_str()),
        ("ended_at", now.as_str()),
        ("heartbeat_at", now.as_str()),
        ("owner_pid", ""),
    ]
    .into_iter()
    .try_for_each(|(key, value)| file.set_meta(key, value));
    match written {
        Ok(()) => conn
            .execute_batch("COMMIT")
            .map_err(os_store::StoreError::from)?,
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            return Err(e.into());
        }
    }
    // Die Rückführung des WAL ist ein Nachlauf; Leser können sie verzögern (CRAWL-126).
    let _ = file.checkpoint_and_truncate();
    let crawled: i64 = file
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM urls WHERE state = 'done' AND discovered_via != 'robots_txt'",
            [],
            |r| r.get(0),
        )
        .map_err(os_store::StoreError::from)?;
    drop(file);
    let summary = CrawlSummary {
        crawl_id: meta.crawl_id,
        file: path.to_path_buf(),
        state: CrawlState::Completed,
        end_reason: Some(EndReason::Stopped),
        crawled: crawled.max(0) as u64,
        lighthouse_headers_withheld: false,
    };
    if let Some(hook) = &deps.on_finished {
        hook(&summary);
    }
    Ok(summary)
}

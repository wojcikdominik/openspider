//! Crawl-Verwaltung (M2-O02): Index, portable Snapshots und Aufbewahrung.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use os_model::settings::AppSettings;
use os_model::{CrawlId, CrawlMode, CrawlState, RetentionPolicy};
use os_store::registry::manage::{CrawlAction, Reason};
use os_store::registry::{self, Manager, Project};

use crate::dto::*;
use crate::pool::CrawlKey;
use crate::registry::{CmdResult, CommandMeta, Registry};
use crate::runtime::error::{internal, parse_args, store_error, to_json};
use crate::runtime::{App, CallCtx};

/// "Show in Finder" waits at most this long for a background WAL merge (CRAWL-126).
const REVEAL_BUDGET: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Default)]
struct ManagementState {
    gate: Arc<tokio::sync::Mutex<()>>,
    /// Register und Metadatenindex (`.registry.sqlite`, `.index.sqlite`): Verwaltungsaufträge der Hauptspur lesen
    /// geteilt, die Aufbewahrung auf der Wartungsspur exklusiv (M2-N31). So greifen nie zwei Verbindungen der App
    /// gleichzeitig schreibend auf den Index zu, und die Hauptspur wartet nie im `busy_timeout` auf die Aufbewahrung.
    registry: Arc<tokio::sync::RwLock<()>>,
    retention_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// Zuletzt gemeldeter Stand, nur um zu entscheiden, ob eine Änderung eine Runde auslöst. Gelöscht wird nie danach:
    /// Die Runde liest Richtlinie und Speicherort aus dem Einstellungsspeicher (OUT-229).
    retention_settings: Mutex<Option<AppSettings>>,
}
impl ManagementState {
    fn update_retention_settings(&self, current: AppSettings) -> bool {
        let mut previous = self
            .retention_settings
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let changed = previous
            .as_ref()
            .is_none_or(|old| old.retention != current.retention || old.storage != current.storage);
        *previous = Some(current);
        changed
    }
}

impl Drop for ManagementState {
    fn drop(&mut self) {
        if let Some(task) = self
            .retention_task
            .get_mut()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            task.abort();
        }
    }
}

pub(super) fn destination(app: &App) -> PathBuf {
    app.settings_snapshot()
        .storage
        .crawls_dir
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| app.config().paths.crawls.clone())
}

pub(super) async fn admin<T: Send + 'static>(
    app: &App,
    f: impl FnOnce(&mut Manager) -> Result<T, CmdError> + Send + 'static,
) -> Result<T, CmdError> {
    let _registry = app
        .ext::<ManagementState>()
        .registry
        .clone()
        .read_owned()
        .await;
    let root = app.config().paths.crawls.clone();
    let dir = destination(app);
    app.write_queue()
        .submit_admin(move || {
            let mut manager = Manager::open(&root).map_err(|e| store_error(&e))?;
            manager.add_location(&dir).map_err(|e| store_error(&e))?;
            f(&mut manager)
        })
        .await
}

/// Datei eines Crawls, auch außerhalb des Standardordners; `NotFound`, wenn die Verwaltung ihn nicht (mehr) kennt.
pub(crate) async fn path_of(app: &App, id: CrawlId) -> Result<PathBuf, CmdError> {
    admin(app, move |m| {
        m.get(&id).map(|l| l.path).map_err(|e| store_error(&e))
    })
    .await
}

pub(super) async fn management_guard(app: &App) -> tokio::sync::OwnedMutexGuard<()> {
    app.ext::<ManagementState>().gate.clone().lock_owned().await
}

fn ids(values: Vec<String>) -> Result<Vec<CrawlId>, CmdError> {
    if values.is_empty() || values.len() > 1000 {
        return Err(CmdError::invalid_input("err-crawl-selection", "ids"));
    }
    let mut seen = HashSet::new();
    values
        .into_iter()
        .map(|s| {
            s.parse()
                .map_err(|_| CmdError::invalid_input("err-crawl-id", "ids"))
        })
        .filter(|r: &Result<CrawlId, CmdError>| r.as_ref().map_or(true, |id| seen.insert(*id)))
        .collect()
}
fn cancelled(token: &os_analyze::analysis::CancelToken) -> Result<(), CmdError> {
    if token.is_cancelled() {
        Err(CmdError::new(ErrorCode::Cancelled, "err-cancelled"))
    } else {
        Ok(())
    }
}

async fn listing(app: &App, args: serde_json::Value) -> CmdResult {
    let mut query: CrawlListQuery = parse_args(args)?;
    let now = app.config().clock.now();
    let sessions = app.sessions().all();
    if let Some(project) = query.project.clone() {
        query.project = Some(
            admin(app, move |m| {
                Ok(m.projects()
                    .map_err(|e| store_error(&e))?
                    .into_iter()
                    .find(|p| p.id == project || p.name == project)
                    .map(|p| p.name)
                    .unwrap_or(project))
            })
            .await?,
        );
    }
    let data = admin(app, move |m| m.list().map_err(|e| store_error(&e))).await?;
    let mut items = Vec::new();
    for l in data.crawls {
        let state = l.effective_state(now);
        let project = (!l.meta.project.is_empty()).then(|| l.meta.project.clone());
        if query
            .project
            .as_ref()
            .is_some_and(|p| Some(p) != project.as_ref())
        {
            continue;
        }
        let show = match query.show {
            CrawlShow::All | CrawlShow::Crawls => true,
            CrawlShow::Comparisons => false, // Vergleichsreferenzen sind P2 (K2-32).
            CrawlShow::Running => state == CrawlState::Running,
            CrawlShow::Completed => state == CrawlState::Completed,
            CrawlShow::Incomplete => state == CrawlState::Incomplete,
            CrawlShow::Locked => l.locked,
        };
        if !show {
            continue;
        }
        if let Some(search) = query.search.as_ref().filter(|s| !s.is_empty()) {
            let needle = search.to_lowercase();
            let start =
                os_url::redact::without_userinfo(l.meta.start_url.as_deref().unwrap_or_default());
            if ![
                l.meta.name.as_str(),
                l.meta.project.as_str(),
                start.as_str(),
            ]
            .iter()
            .any(|v| v.to_lowercase().contains(&needle))
            {
                continue;
            }
        }
        let own = sessions
            .iter()
            .any(|s| s.key.0 == l.meta.crawl_id.to_string() && s.engine.is_some());
        // CRAWL-128: `can_resume` already excludes the end reason `stopped` (shared core rule).
        let can_resume = l.can_resume(now);
        // 08 AI-020 [M4]: „live“ auch bei einem aktiven Besitzer außerhalb von `Running`; steuerbar nur, solange kein
        // anderer Prozess den Crawl führt. Art und PID bleiben wie 1.0 (K4-22, Hinweis i).
        let live = state == CrawlState::Running || l.active_owner(now).is_some();
        // Nur der neue Teil von (b): ein eigener, gerade angelegter Crawl (gespeichertes `Running` noch ohne
        // `owner_pid`) bleibt wie in 1.0 steuerbar.
        let foreign_led = l.occupancy(now).foreign_active_owner(std::process::id());
        let (controllable, waiting) = (l.controllable(now), l.waits_for_resume(now));
        let for_hosts = l.waits_for_hosts(now);
        let end_reason = l.meta.end_reason.map(|r| r.as_str().to_string());
        let duration_ms = l.duration_ms.or_else(|| {
            l.meta.started_at.map(|start| {
                let end = l.meta.ended_at.or(l.meta.heartbeat_at).unwrap_or(now);
                end.unix_millis().saturating_sub(start.unix_millis()).max(0) as u64
            })
        });
        items.push(CrawlListing {
            crawl: CrawlSummaryDto {
                crawl_id: l.meta.crawl_id.to_string(),
                file: l.path.to_string_lossy().into_owned(),
                name: l.meta.name,
                phase: match state {
                    CrawlState::Running => CrawlPhase::Running,
                    CrawlState::Paused => CrawlPhase::Paused,
                    CrawlState::Completed => CrawlPhase::Completed,
                    CrawlState::Incomplete => CrawlPhase::Incomplete,
                    CrawlState::Failed => CrawlPhase::Failed,
                },
                mode: match l.meta.mode {
                    CrawlMode::Spider => CrawlModeDto::Spider,
                    CrawlMode::List => CrawlModeDto::List,
                    CrawlMode::Serp => CrawlModeDto::Serp,
                },
                started_at: l.meta.started_at.map(|t| t.to_db()).unwrap_or_default(),
                finished_at: l.meta.ended_at.map(|t| t.to_db()),
                urls: l.url_count,
                file_bytes: l.file_bytes,
                schema_version: l.meta.schema_version,
                // M4-N01 C4 (K11 Hinweis i, Befund B3-3): Art und PID aus `owner_kind`/`owner_pid` der Crawl-Datei wie in
                // der geöffneten Sitzung (`session/feed.rs`); ein eigener, gerade angelegter Crawl ohne `owner_pid` meldet
                // weiter die eigene PID.
                owner: CrawlOwner {
                    kind: match l.meta.owner_kind.as_deref() {
                        Some("cli") => OwnerKind::Cli,
                        Some("mcp-stdio") => OwnerKind::Mcp,
                        Some("scheduler") => OwnerKind::Scheduler,
                        _ => OwnerKind::App,
                    },
                    pid: l
                        .meta
                        .owner_pid
                        .as_deref()
                        .and_then(|p| p.parse().ok())
                        .or(own.then_some(std::process::id())),
                    live,
                    controllable: own && !foreign_led,
                    reachable: (foreign_led && controllable).then_some(true),
                    waiting: (foreign_led && waiting && !for_hosts).then_some(true),
                },
                waiting_for_hosts: for_hosts.then_some(true),
            },
            project,
            locked: l.locked,
            start_url: l
                .meta
                .start_url
                .as_deref()
                .map(os_url::redact::without_userinfo),
            duration_ms,
            can_resume,
            end_reason,
        });
    }
    if let Some(sort) = query.sort {
        let valid = [
            "id",
            "crawlId",
            "project",
            "name",
            "mode",
            "startUrl",
            "started",
            "startedAt",
            "duration",
            "durationMs",
            "urls",
            "sizeOnDisk",
            "fileBytes",
            "status",
            "phase",
            "locked",
        ];
        if !valid.contains(&sort.column.as_str()) {
            return Err(CmdError::invalid_input("err-crawl-sort", "sort"));
        }
        items.sort_by(|a, b| {
            let ordering = match sort.column.as_str() {
                "id" | "crawlId" => a.crawl.crawl_id.cmp(&b.crawl.crawl_id),
                "project" => a
                    .project
                    .as_ref()
                    .map(|s| s.to_lowercase())
                    .cmp(&b.project.as_ref().map(|s| s.to_lowercase())),
                "name" => a
                    .crawl
                    .name
                    .to_lowercase()
                    .cmp(&b.crawl.name.to_lowercase()),
                "mode" => format!("{:?}", a.crawl.mode).cmp(&format!("{:?}", b.crawl.mode)),
                "startUrl" => a.start_url.cmp(&b.start_url),
                "duration" | "durationMs" => a.duration_ms.cmp(&b.duration_ms),
                "urls" => a.crawl.urls.cmp(&b.crawl.urls),
                "sizeOnDisk" | "fileBytes" => a.crawl.file_bytes.cmp(&b.crawl.file_bytes),
                "status" | "phase" => {
                    format!("{:?}", a.crawl.phase).cmp(&format!("{:?}", b.crawl.phase))
                }
                "locked" => a.locked.cmp(&b.locked),
                _ => a.crawl.started_at.cmp(&b.crawl.started_at),
            }
            .then_with(|| a.crawl.crawl_id.cmp(&b.crawl.crawl_id));
            if sort.dir == SortDir::Desc {
                ordering.reverse()
            } else {
                ordering
            }
        });
    }
    to_json(&items)
}

/// Pausiert einen Crawl, den ein anderer Prozess führt, oder setzt ihn fort (OUT-286). Antwortet nach der Quittung des
/// Besitzers; den neuen Zustand zeigen Verwaltung und Sitzung, sobald er in der Datei steht.
async fn control(app: &App, args: CrawlControlArgs) -> CmdResult {
    use os_store::control::{send_and_wait, ControlError, Request};
    let open = app
        .sessions()
        .all()
        .into_iter()
        .find(|s| s.key.0 == args.id);
    let path = match open {
        Some(session) => session.path,
        None => {
            let id = args
                .id
                .parse()
                .map_err(|_| CmdError::invalid_input("err-crawl-id", "id"))?;
            path_of(app, id).await?
        }
    };
    let request = match args.request {
        CrawlControlRequest::Pause => Request::Pause,
        CrawlControlRequest::Resume => Request::Resume,
    };
    let clock = app.config().clock.clone();
    tokio::task::spawn_blocking(move || send_and_wait(&path, request, clock.as_ref()))
        .await
        .map_err(|e| internal("crawls.control", e.to_string()))?
        .map_err(|e| match e {
            ControlError::Unreachable => {
                CmdError::new(ErrorCode::Unsupported, "err-crawl-owner-unreachable")
            }
            ControlError::NoAnswer => {
                CmdError::new(ErrorCode::Timeout, "err-crawl-owner-no-answer").retryable()
            }
            ControlError::WrongState(_) => {
                CmdError::new(ErrorCode::InvalidInput, "err-crawl-control-state")
            }
            ControlError::Store(e) => store_error(&e),
        })?;
    to_json(&())
}

async fn short(app: &App, args: serde_json::Value, action: &'static str) -> CmdResult {
    if action == "crawls.list" {
        return listing(app, args).await;
    }
    if action == "crawls.checkLocation" {
        let PathArgs { path } = parse_args(args)?;
        let warnings = tokio::task::spawn_blocking(move || {
            os_store::files::location_warnings(Path::new(&path))
        })
        .await
        .map_err(|e| internal(action, e.to_string()))?;
        return to_json(
            &warnings
                .iter()
                .map(|w| match w {
                    os_store::files::LocationWarning::SyncFolder(_) => "warn-location-sync",
                    os_store::files::LocationWarning::NetworkDrive => "warn-location-network",
                    os_store::files::LocationWarning::FatFilesystem => "warn-location-filesystem",
                })
                .collect::<Vec<_>>(),
        );
    }
    if action == "crawls.control" {
        return control(app, parse_args(args)?).await;
    }
    if action == "crawls.generation" {
        // OUT-287: Die offene Verwaltung fragt damit nach Änderungen anderer Prozesse, ohne die Liste zu laden.
        let count = admin(app, |m| m.index.generation().map_err(|e| store_error(&e))).await?;
        return to_json(&CountResult { count });
    }
    let _guard = management_guard(app).await;
    let now = app.config().clock.now();
    if action == "crawls.comparisons" {
        let IdsArgs { ids: raw } = parse_args(args)?;
        let selected = ids(raw)?;
        let names = admin(app, move |m| {
            let mut names = std::collections::BTreeSet::new();
            for id in &selected {
                let found = m.comparisons_of(id).map_err(|e| store_error(&e))?;
                names.extend(found.into_iter().map(|c| c.name));
            }
            Ok(names.into_iter().collect::<Vec<_>>())
        })
        .await?;
        return to_json(&names);
    }
    if action == "crawls.rename" {
        let CrawlRenameArgs { crawl_id, name } = parse_args(args)?;
        let id = ids(vec![crawl_id])?[0];
        admin(app, move |m| {
            // 08 AI-020 [M4] (Wirkung a): ein aktiver Besitzer außerhalb von `Running` → `busy` wie Verschieben und
            // Duplizieren; ein laufender Crawl antwortet unverändert wie 1.0 (über `guard`).
            let l = m.get(&id).map_err(|e| store_error(&e))?;
            if l.occupied(now) && l.effective_state(now) != CrawlState::Running {
                return Err(CmdError::new(ErrorCode::Busy, "err-crawl-running"));
            }
            m.rename(&id, &name, now).map_err(|e| store_error(&e))
        })
        .await?;
        return Ok(serde_json::Value::Null);
    }
    let IdsArgs { ids: raw } = parse_args(args)?;
    let selected = ids(raw)?;
    if action == "crawls.lock" || action == "crawls.unlock" {
        let locked = action == "crawls.lock";
        // Bekannte eigene und fremde Live-Sitzungen vor jedem Zugriff auf Crawl-Dateien abweisen.
        if app.sessions().all().iter().any(|session| {
            session.state == CrawlState::Running
                && selected.iter().any(|id| session.key.0 == id.to_string())
        }) {
            return Err(CmdError::new(ErrorCode::Busy, "err-crawl-running"));
        }
        admin(app, move |m| {
            // Unbekannte Fremdzustände nur lesend über das VFS prüfen. Die gesamte Auswahl muss
            // zulässig sein, bevor Manager::lock die erste Schreibverbindung öffnen darf.
            for id in &selected {
                let listing = m.get(id).map_err(|e| store_error(&e))?;
                // OUT-228; 08 AI-020 [M4] (Wirkung a): auch ein aktiver Besitzer, gleich welcher Prozess.
                if listing.occupied(now) {
                    return Err(CmdError::new(ErrorCode::Busy, "err-crawl-running"));
                }
            }
            for id in &selected {
                m.lock(id, locked, now).map_err(|e| store_error(&e))?;
            }
            Ok(())
        })
        .await?;
    } else {
        let rows = admin(app, move |m| {
            selected
                .iter()
                .map(|id| m.get(id).map_err(|e| store_error(&e)))
                .collect::<Result<Vec<_>, _>>()
        })
        .await?;
        let desktop = app.desktop_actions().ok_or_else(|| {
            CmdError::new(ErrorCode::Unsupported, "err-desktop-actions-unavailable")
        })?;
        if action == "crawls.copyIds" {
            desktop.write_clipboard(
                &rows
                    .iter()
                    .map(|l| l.meta.crawl_id.to_string())
                    .collect::<Vec<_>>()
                    .join("\n"),
            )?;
        } else {
            // CRAWL-126: prefer a self-contained file, but a foreign snapshot (e.g. a CLI query) must not
            // block the call: after the budget the file is shown anyway, with a note.
            let keys: Vec<_> = rows
                .iter()
                .map(|l| CrawlKey(l.meta.crawl_id.to_string()))
                .collect();
            let merged = crate::session::merge::wait_merged_within(app, &keys, REVEAL_BUDGET).await;
            desktop.reveal_paths(&rows.into_iter().map(|l| l.path).collect::<Vec<_>>())?;
            if !merged {
                app.push_notice(Notice {
                    level: NoticeLevel::Warning,
                    code: "crawl-merge-pending".into(),
                    args: Default::default(),
                });
            }
        }
    }
    Ok(serde_json::Value::Null)
}

pub(super) async fn batch(
    app: App,
    args: serde_json::Value,
    action: &'static str,
    token: os_analyze::analysis::CancelToken,
    progress: crate::ops::ProgressSink,
) -> CmdResult {
    let _guard = management_guard(&app).await;
    cancelled(&token)?;
    let now = app.config().clock.now();
    let dir = destination(&app);
    if action == "crawls.import" {
        let CrawlsImportArgs { paths } = parse_args(args)?;
        if paths.is_empty() || paths.len() > 1000 {
            return Err(CmdError::invalid_input("err-crawl-selection", "paths"));
        }
        let mut result = ImportResult {
            crawl_ids: Vec::new(),
            rejected: Vec::new(),
        };
        let count = paths.len() as u64;
        for (i, path) in paths.into_iter().enumerate() {
            cancelled(&token)?;
            let source = PathBuf::from(&path);
            let clock = app.config().clock.clone();
            let ids = app.config().ids.clone();
            let dir = dir.clone();
            let token = token.clone();
            let progress = progress.clone();
            let imported = admin(&app, move |m| {
                m.import(
                    &source,
                    &dir,
                    ids.as_ref(),
                    clock.as_ref(),
                    &|done, total| {
                        progress.report(
                            (i as u64) * 1000 + done.saturating_mul(1000) / total.max(1),
                            Some(count * 1000),
                        );
                        !token.is_cancelled()
                    },
                )
                .and_then(|p| registry::read_listing(&p))
                .map_err(|e| store_error(&e))
            })
            .await;
            match imported {
                Ok(l) => result.crawl_ids.push(l.meta.crawl_id.to_string()),
                Err(e) if e.code == ErrorCode::Cancelled => return Err(e),
                Err(e) => result.rejected.push(ImportRejected {
                    path,
                    reason_key: e.message_key,
                }),
            }
        }
        return to_json(&result);
    }
    // OUT-287: Projekt löschen heißt seine Crawls löschen und danach den Eintrag entfernen.
    let mut removed_project = None;
    let (selected, project, dest) = match action {
        "projects.delete" => {
            let a: ProjectDeleteArgs = parse_args(args)?;
            let (project, crawls) = admin(&app, move |m| {
                project_to_delete(m, &a.id, a.with_crawls, now)
            })
            .await?;
            removed_project = Some(project);
            (crawls, None, None)
        }
        "crawls.move" => {
            let a: CrawlMoveArgs = parse_args(args)?;
            (ids(a.ids)?, a.project, a.destination_dir)
        }
        "crawls.export" => {
            let a: CrawlsExportArgs = parse_args(args)?;
            (ids(a.ids)?, None, Some(a.dest))
        }
        _ => {
            let a: IdsArgs = parse_args(args)?;
            (ids(a.ids)?, None, None)
        }
    };
    let preflight = selected.clone();
    let rows = admin(&app, move |m| {
        preflight
            .iter()
            .map(|id| m.get(id).map_err(|e| store_error(&e)))
            .collect::<Result<Vec<_>, _>>()
    })
    .await?;
    // Alle Zustandsfehler vor dem ersten Dateieingriff prüfen.
    let deleting = matches!(action, "crawls.delete" | "projects.delete");
    if deleting {
        let checked = selected.iter().map(CrawlId::to_string).collect::<Vec<_>>();
        admin(&app, move |m| {
            // OUT-287: dieselbe Prüfung wie in der Kommandozeile.
            let checked = m
                .check(&checked, CrawlAction::Delete, now)
                .map_err(|e| store_error(&e))?;
            match checked.iter().find_map(|c| c.reason) {
                Some(reason) => Err(refused(reason)),
                None => Ok(()),
            }
        })
        .await?;
    }
    for l in &rows {
        // OUT-228; 08 AI-020 [M4] (Wirkung a): auch ein aktiver Besitzer, gleich welcher Prozess.
        if l.occupied(now) {
            return Err(CmdError::new(ErrorCode::Busy, "err-crawl-running"));
        }
        if deleting
            && app
                .sessions()
                .all()
                .iter()
                .any(|s| s.key.0 == l.meta.crawl_id.to_string())
        {
            return Err(CmdError::new(ErrorCode::Busy, "err-crawl-open"));
        }
    }
    let count = selected.len() as u64;
    for (i, id) in selected.into_iter().enumerate() {
        cancelled(&token)?;
        let key = CrawlKey(id.to_string());
        let moving = action == "crawls.move" && dest.is_some();
        let old_path = rows[i].path.clone();
        let _exclusive = if moving || deleting {
            Some(app.read_pool().exclusive(&key).await)
        } else {
            None
        };
        // CRAWL-126: move only a merged file; a file about to be deleted needs no merge.
        if moving {
            crate::session::merge::wait_merged(&app, &key).await;
        } else if deleting {
            crate::session::merge::cancel(&app, &key).await;
        }
        if moving || deleting {
            app.write_queue().unregister(&key);
            app.write_queue().flush().await;
        }
        let project = project.clone();
        let dest = dest.clone();
        let dir = dir.clone();
        let clock = app.config().clock.clone();
        let ids = app.config().ids.clone();
        let token = token.clone();
        let progress = progress.clone();
        let result = admin(&app, move |m| {
            let copy_progress = |done: u64, total: u64| {
                progress.report(
                    (i as u64) * 1000 + done.saturating_mul(1000) / total.max(1),
                    Some(count * 1000),
                );
                !token.is_cancelled()
            };
            cancelled(&token)?;
            let changed = match action {
                "crawls.delete" | "projects.delete" => {
                    m.delete(&id, now).map_err(|e| store_error(&e))?;
                    None
                }
                "crawls.duplicate" => {
                    m.duplicate(&id, &dir, ids.as_ref(), clock.as_ref(), &copy_progress)
                        .map_err(|e| store_error(&e))?;
                    None
                }
                "crawls.export" => {
                    let target = PathBuf::from(dest.as_deref().unwrap_or_default());
                    let target = if count > 1 || target.is_dir() {
                        target.join(registry::file_name(&id))
                    } else {
                        target
                    };
                    m.export(&id, &target, now, &copy_progress)
                        .map_err(|e| store_error(&e))?;
                    None
                }
                _ => {
                    if dest.is_none() || project.is_some() {
                        m.move_project(&id, project.as_deref(), now)
                            .map_err(|e| store_error(&e))?;
                    }
                    if let Some(dest) = dest {
                        Some(
                            m.move_file(&id, Path::new(&dest), now, &copy_progress)
                                .map_err(|e| store_error(&e))?,
                        )
                    } else {
                        None
                    }
                }
            };
            progress.report((i as u64 + 1) * 1000, Some(count * 1000));
            Ok(changed)
        })
        .await;
        match result {
            Ok(Some(path)) => {
                app.sessions().rename_path(&key, path.clone());
                app.register_crawl(key, path);
            }
            Ok(None) if deleting => app.unregister_crawl(&key),
            Ok(None) => {}
            Err(e) => {
                if moving || deleting {
                    app.write_queue().register(key, old_path);
                }
                return Err(e);
            }
        }
    }
    if let Some(id) = removed_project {
        admin(&app, move |m| {
            m.remove_project(&id).map_err(|e| store_error(&e))
        })
        .await?;
    }
    to_json(&CountResult { count })
}

/// Kennung des Projekts und seine Crawls; `Err`, wenn es gesperrt oder ohne `with_crawls` nicht leer ist (OUT-287).
fn project_to_delete(
    m: &mut Manager,
    id: &str,
    with_crawls: bool,
    now: os_model::Timestamp,
) -> Result<(String, Vec<CrawlId>), CmdError> {
    let project: Project = m
        .projects()
        .map_err(|e| store_error(&e))?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| refused(Reason::ProjectNotFound))?;
    let (checked, refusals) = m
        .check_project_delete(&project, with_crawls, now)
        .map_err(|e| store_error(&e))?;
    if let Some(reason) = refusals.iter().find_map(|r| r.reason) {
        return Err(refused(reason));
    }
    let crawls = checked
        .iter()
        .filter_map(|c| c.listing.as_ref())
        .map(|l| l.meta.crawl_id)
        .collect();
    Ok((project.id, crawls))
}

/// Abweisung der gemeinsamen Verwaltungsregeln als Fehler der Oberfläche.
fn refused(reason: Reason) -> CmdError {
    match reason {
        Reason::Running | Reason::OwnerWaiting => {
            CmdError::new(ErrorCode::Busy, "err-crawl-running")
        }
        Reason::Locked => CmdError::new(ErrorCode::Permission, "err-crawl-locked"),
        Reason::ProjectLocked => CmdError::new(ErrorCode::Permission, "err-project-locked"),
        Reason::ProjectNotEmpty => CmdError::new(ErrorCode::InvalidInput, "err-project-not-empty"),
        Reason::NotFound => CmdError::new(ErrorCode::NotFound, "err-crawl-not-found"),
        Reason::ProjectNotFound => CmdError::new(ErrorCode::NotFound, "err-project-not-found"),
        Reason::NameExists | Reason::ConfirmationRequired | Reason::IoError => {
            CmdError::new(ErrorCode::InvalidInput, "err-invalid-input").with_detail(reason.as_str())
        }
    }
}

fn dispatch<'a>(
    app: &'a App,
    _ctx: CallCtx,
    args: serde_json::Value,
    action: &'static str,
    long: bool,
) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        if long {
            let cloned = app.clone();
            let handle = app.ops().spawn("op-crawls", true, move |token, progress| {
                Box::pin(batch(cloned, args, action, token, progress))
            });
            to_json(&handle)
        } else {
            short(app, args, action).await
        }
    })
}

/// Behält die eingefrorenen Command-Verträge bei.
pub fn register(r: &mut Registry) {
    macro_rules! command {
        ($name:literal,$args:literal,$ret:literal,$long:literal) => {
            r.register(
                CommandMeta {
                    name: $name,
                    args: $args,
                    ret: $ret,
                    long_running: $long,
                },
                |app, ctx, args| dispatch(app, ctx, args, $name, $long),
            );
        };
    }
    command!("crawls.checkLocation", "PathArgs", "string[]", false);
    command!("crawls.list", "CrawlListQuery", "CrawlListing[]", false);
    // OUT-287/OUT-150: Namen der Vergleiche für die Löschrückfrage; Änderungszähler des gemeinsamen Index.
    command!("crawls.comparisons", "IdsArgs", "string[]", false);
    command!("crawls.generation", "void", "CountResult", false);
    command!("crawls.control", "CrawlControlArgs", "void", false);
    command!("crawls.rename", "CrawlRenameArgs", "void", false);
    command!("crawls.move", "CrawlMoveArgs", "CountResult", true);
    command!("crawls.lock", "IdsArgs", "void", false);
    command!("crawls.unlock", "IdsArgs", "void", false);
    command!("crawls.duplicate", "IdsArgs", "CountResult", true);
    command!("crawls.delete", "IdsArgs", "CountResult", true);
    command!("crawls.import", "CrawlsImportArgs", "ImportResult", true);
    command!("crawls.export", "CrawlsExportArgs", "CountResult", true);
    command!("crawls.reveal", "IdsArgs", "void", false);
    command!("crawls.copyIds", "IdsArgs", "void", false);
}

/// Führt eine Aufbewahrungsrunde aus (mit injizierter Uhr testbar).
///
/// Läuft auf der Wartungsspur (M2-N31): Schreibaufträge des Nutzers (Konfiguration, Segmente, View-Cache) warten nicht
/// hinter ihr, auch nicht direkt nach dem Start. Andere Verwaltungsaufträge (Crawl-Liste, Löschen, Verschieben …)
/// bleiben mit ihr serialisiert.
pub async fn run_retention(app: &App) -> Result<usize, CmdError> {
    retention_round(&RetentionInputs::of(app, None)).await
}

/// Alles, was eine Aufbewahrungsrunde braucht, ohne die `App` (OUT-229).
///
/// Die Hintergrundaufgaben ([`start_retention`], [`on_settings_changed`]) stufen die `App` nie hoch, auch nicht für einen
/// synchronen Abschnitt: So ist der Abbau durch ihren Besitzer immer der letzte, er schließt die Wartungsspur (danach
/// nimmt sie nichts mehr an) und wartet auf den laufenden Auftrag, bevor der Besitzer Verzeichnisse entfernt.
/// Verwaltungszustand und Sitzungen sind nur schwach gehalten: Mit dem Abbau fällt `ManagementState` und bricht die
/// stündliche Aufgabe ab (auch mitten in ihrer Wartezeit).
///
/// Was eine Runde löscht, liest sie erst nach Gate und Register-Sperre aus dem dann geltenden Stand: Richtlinie,
/// Höchstzahl und Speicherort aus dem Einstellungsspeicher selbst (derselbe, aus dem `settings_snapshot` liest; keine
/// Kopie, deren Stand von der Reihenfolge gleichzeitiger Änderungen abhinge), geöffnete Sitzungen und „jetzt“. Sperren und Zustände der Crawls liest der Auftrag selbst aus den Dateien.
struct RetentionInputs {
    state: std::sync::Weak<ManagementState>,
    settings: std::sync::Weak<crate::settings_store::SettingsStore>,
    sessions: std::sync::Weak<crate::runtime::sessions::SessionRegistry>,
    clock: Arc<dyn os_model::Clock>,
    /// Ort von Register und Index (`paths.crawls`); fest je App, wird immer gelistet.
    root: PathBuf,
    lane: crate::write_queue::MaintenanceLane,
    /// Speicherort beim Auslösen (Einstellungsänderung): kommt zusätzlich zum dann geltenden ins Register (CRAWL-124).
    /// Wirkt nie auf das Löschen.
    location: Option<PathBuf>,
}

impl RetentionInputs {
    fn of(app: &App, location: Option<PathBuf>) -> RetentionInputs {
        RetentionInputs {
            state: Arc::downgrade(&app.ext::<ManagementState>()),
            settings: Arc::downgrade(&app.settings_shared()),
            sessions: Arc::downgrade(&app.sessions_shared()),
            clock: Arc::clone(&app.config().clock),
            root: app.config().paths.crawls.clone(),
            lane: app.write_queue().maintenance_lane(),
            location,
        }
    }
}

/// Speicherort nach den Einstellungen; ohne eigenen: der Stammordner.
fn location_in(settings: &AppSettings, root: &Path) -> PathBuf {
    settings
        .storage
        .crawls_dir
        .clone()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| root.to_path_buf())
}

/// Jede automatische Löschung wird geloggt: Name, Kennung, Alter (OUT-229).
fn log_deletion(d: &registry::RetentionDeletion) {
    tracing::info!(
        crawl_id = %d.id,
        name = %d.name,
        age_days = d.age_days,
        "Crawl durch Aufbewahrung gelöscht"
    );
}

/// Eine Aufbewahrungsrunde: Speicherorte im Register vermerken (CRAWL-124) und nach OUT-229 löschen.
async fn retention_round(inputs: &RetentionInputs) -> Result<usize, CmdError> {
    let gone = || internal("Aufbewahrung", "App abgebaut");
    let (gate, registry) = {
        let state = inputs.state.upgrade().ok_or_else(gone)?;
        (state.gate.clone(), state.registry.clone())
    };
    let _guard = gate.lock_owned().await;
    let _registry = registry.write_owned().await;
    // Ab hier der geltende Stand (nicht der beim Auslösen).
    let all = inputs.settings.upgrade().ok_or_else(gone)?.get();
    let mut locations = vec![location_in(&all, &inputs.root)];
    if let Some(at_trigger) = &inputs.location {
        if !locations.contains(at_trigger) {
            locations.push(at_trigger.clone());
        }
    }
    let settings = all.retention;
    let nothing_to_do = settings.policy == RetentionPolicy::Never && settings.keep_last.is_none();
    if nothing_to_do && locations.iter().all(|l| *l == inputs.root) {
        // Nichts zu löschen und kein Ort zu vermerken: Der Stammordner wird immer gelistet (CRAWL-124); ein
        // abweichender Speicherort läuft weiter durch die Runde und kommt so ins Register. Register und Index entstehen
        // mit der ersten Verwaltungsaktion, nicht im Hintergrund jedes Starts; die Liste ohne Register (CLI, MCP) fasst
        // Dateien mit gleicher Kennung zusammen wie die mit Register.
        return Ok(0);
    }
    let days = match settings.policy {
        RetentionPolicy::Never => None,
        RetentionPolicy::OneWeek => Some(7),
        RetentionPolicy::OneMonth => Some(30),
        RetentionPolicy::ThreeMonths => Some(90),
        RetentionPolicy::SixMonths => Some(180),
        RetentionPolicy::OneYear => Some(365),
        RetentionPolicy::Custom => Some(settings.custom_days),
    };
    let open: HashSet<CrawlId> = inputs
        .sessions
        .upgrade()
        .ok_or_else(gone)?
        .all()
        .iter()
        .filter_map(|s| s.key.0.parse().ok())
        .collect();
    let now = inputs.clock.now();
    let root = inputs.root.clone();
    let deletions = inputs
        .lane
        .enqueue(move || {
            let mut manager = Manager::open(&root).map_err(|e| store_error(&e))?;
            for dir in &locations {
                manager.add_location(dir).map_err(|e| store_error(&e))?;
            }
            manager
                .retain_with(days, settings.keep_last, now, &open, log_deletion)
                .map_err(|e| store_error(&e))
        })
        .await?;
    Ok(deletions.len())
}

/// Start sofort und anschließend mindestens einmal pro Stunde, ohne die App am Leben zu halten.
pub fn start_retention(app: &App) {
    app.ext::<ManagementState>()
        .update_retention_settings(app.settings_snapshot());
    let weak = app.downgrade();
    let inputs = RetentionInputs::of(app, None);
    let task = app.handle().spawn(async move {
        while weak.is_alive() {
            if let Err(e) = retention_round(&inputs).await {
                if weak.is_alive() {
                    tracing::warn!(error=?e,"Aufbewahrung fehlgeschlagen");
                }
            }
            if !weak.is_alive() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        }
    });
    *app.ext::<ManagementState>()
        .retention_task
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(task);
}

/// Neue Richtlinie/Speicherorte sofort anwenden; ein Speicherortwechsel kopiert keine Crawls.
///
/// Die Runde löscht nach dem Stand, der gilt, wenn sie Gate und Register bekommt; festgehalten wird nur der Speicherort
/// dieser Änderung, damit er auch bei einem schnellen weiteren Wechsel ins Register kommt (CRAWL-124).
pub fn on_settings_changed(app: &App) {
    let current = app.settings_snapshot();
    let location = location_in(&current, &app.config().paths.crawls);
    if !app
        .ext::<ManagementState>()
        .update_retention_settings(current)
    {
        return;
    }
    let weak = app.downgrade();
    let inputs = RetentionInputs::of(app, Some(location));
    app.handle().spawn(async move {
        if let Err(e) = retention_round(&inputs).await {
            if weak.is_alive() {
                tracing::warn!(error=?e,"Aufbewahrung nach Einstellungsänderung fehlgeschlagen");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: OUT-229
    #[test]
    fn retention_reacts_to_policy_and_storage_changes_but_ignores_other_settings() {
        let state = ManagementState::default();
        let mut snapshot = AppSettings::default();
        assert!(state.update_retention_settings(snapshot.clone()));
        assert!(!state.update_retention_settings(snapshot.clone()));
        snapshot.retention.policy = RetentionPolicy::OneWeek;
        assert!(state.update_retention_settings(snapshot.clone()));
        snapshot.general.notifications = !snapshot.general.notifications;
        assert!(!state.update_retention_settings(snapshot.clone()));
        snapshot.appearance.zoom_pct = 125;
        assert!(!state.update_retention_settings(snapshot.clone()));
        snapshot.storage.crawls_dir = Some("external-crawls".into());
        assert!(state.update_retention_settings(snapshot.clone()));
        assert!(!state.update_retention_settings(snapshot.clone()));
        snapshot.retention.policy = RetentionPolicy::Never;
        assert!(state.update_retention_settings(snapshot));
    }
}

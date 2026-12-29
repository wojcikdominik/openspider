//! Prüfung aller Argumente vor dem ersten Netzzugriff (OUT-203) und Aufbau des Ablaufplans.
//!
//! Hier läuft nichts im Netz: Quelle, Konfiguration (Datei → `--set` → Validierung), Namen der Exporte,
//! Format, Listen- und Crawl-Dateien sowie der Ausgabeordner werden geprüft. Jeder Fehler ist ein
//! Aufruffehler (Exit-Code 2); die Meldungen nennen den Namen und – wo möglich – einen Vorschlag.

use os_sched::tasks::model::DEFAULT_MAX_PAUSE_H;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use os_engine::list_input::{self, ListCounts};
use os_export::output::{self, OutputMode};
use os_export::Format;
use os_model::{CrawlConfig, CrawlId, LoadedConfig, SetError, SystemClock};
use os_store::paths::AppPaths;
use os_store::{registry, CrawlFile, OpenMode};

use crate::ai::action_plan::PlanFormat;
use crate::args::RunArgs;
use crate::exit::CliError;
use crate::registry::{self as names, Kind, Resolved};
use crate::reporter::Reporter;
use crate::targets::TargetEnv;

/// Woher der Lauf seine Daten nimmt.
#[derive(Debug)]
pub enum Source {
    /// Spider-Modus ab einer Start-URL.
    Spider {
        /// Normalisierte Start-URL (mit Schema).
        start_url: String,
    },
    /// Listenmodus.
    List {
        /// Eingabezeilen bzw. -URLs in Reihenfolge.
        items: Vec<String>,
        /// Original spelling of corrected standalone inputs, indexed by upload position.
        originals: Vec<(u64, String)>,
        /// Bezeichnung der Quelle (Dateiname bzw. Host der Sitemap).
        label: String,
    },
    /// Gespeicherter Crawl.
    Load {
        /// Pfad der Crawl-Datei.
        path: PathBuf,
    },
}

/// Zusätzliche Exportoptionen geplanter Aufgaben (OUT-007, OUT-012, OUT-075): Die Exporte laufen als
/// Stapel gegen einen gemeinsamen Lesestand; unbekannte Exportnamen sind dann Warnungen statt Fehler.
#[derive(Debug, Clone, Copy, Default)]
pub struct BatchSettings {
    /// Tabellen als Blätter einer Arbeitsmappe (nur XLSX).
    pub single_workbook: bool,
    /// Leere Exporte auslassen.
    pub skip_empty: bool,
}

/// Ablaufplan nach der Validierung.
#[derive(Debug)]
pub struct Plan {
    /// Optional API credential view supplied by a scheduled host (default None).
    pub api_secrets: Option<os_integrations::crawl_glue::SecretSnapshot>,
    /// Require every requested API; default false.
    pub require_apis: bool,
    pub header_labels: std::collections::BTreeMap<String, String>,
    /// Auto-Vergleich nach erfolgreichem Abschluss (OUT-152).
    pub compare_with_previous: bool,
    /// Explicit comparison partner, resolved before any execution.
    pub explicit_previous: Option<PathBuf>,
    /// Invocation-specific mapping and element selection for an explicit comparison.
    pub explicit_compare_config: Option<os_model::CompareConfig>,
    /// Stapelmodus der Exporte (geplante Aufgaben); `None` = einzeln wie auf der Kommandozeile.
    pub batch: Option<BatchSettings>,
    /// Decrypted credentials, held only for this process.
    pub auth: crate::auth::AuthSession,
    /// XML exports requested after a successful crawl.
    pub create_sitemap: bool,
    pub create_images_sitemap: bool,
    /// Legacy binary output, generated from the common table stream.
    pub xls: bool,
    /// Validated Google target; local staging uses CSV.
    pub google: Option<crate::google::GoogleTarget>,
    /// Optionaler Segmentkontext; ohne Flag bleibt der Export ungefiltert.
    pub segment: Option<String>,
    /// Quelle.
    pub source: Source,
    /// Wirksame Konfiguration (bei `Load` ohne `--resume` die gespeicherte).
    pub config: CrawlConfig,
    /// Beim Fortsetzen: Konfiguration, die der Aufruf ändert (sonst `None` = gespeicherte behalten).
    pub resume_config: Option<CrawlConfig>,
    /// Exporte in Aufrufreihenfolge (Tabs, Bulk, Reports), ohne Duplikate.
    pub exports: Vec<Resolved>,
    /// Normalisierte Auswahl für den Crawl-Path-Export (OUT-023).
    pub crawl_path_urls: Vec<String>,
    /// Ausgabeformat.
    pub format: Format,
    /// Vorbereiteter Ausgabeordner (nur wenn Dateien entstehen).
    pub output: Option<PathBuf>,
    /// `--save-crawl`.
    pub save_crawl: bool,
    /// `--no-store`.
    pub no_store: bool,
    /// `--resume`.
    pub resume: bool,
    /// `--max-pause-h` (OUT-286); `None` = unbegrenzt.
    pub max_pause: Option<std::time::Duration>,
    /// `--fail-on-start-error`.
    pub fail_on_start_error: bool,
    /// `--strict`.
    pub strict: bool,
    /// Projektname.
    pub project: String,
    /// Crawl-Name.
    pub name: String,
    /// Speicherorte der Anwendung.
    pub paths: AppPaths,
    /// Zielschutz des Aufrufs (OUT-275): aus Schalter und Umgebung, nie aus der Konfiguration.
    pub protection: crate::targets::Protection,
    /// Sendeauftrag an evnxt (CLOUD-015).
    pub evnxt: Option<crate::evnxt::SendRequest>,
    /// KI-Auftrag des Aufrufs (AI-022); `None` ohne KI-Optionen.
    pub ai: Option<crate::ai::AiPlan>,
    /// Maßnahmenplan der KI-Zusammenfassung in diesem Format schreiben (`--save-report "AI:Action Plan"`); steht nicht
    /// in `exports`.
    pub action_plan: Option<PlanFormat>,
    /// Gespeicherte Abfrage für `--export-query`.
    pub export_query: Option<crate::ai::query::ExportQuery>,
    /// Testschnittstelle des Zielschutzes (OUT-275 „Testfixture“). [`build`] und alle anderen Bauwege setzen
    /// `None`; kein Argument, keine Umgebungsvariable und keine Konfigurationsdatei erreicht das Feld. Nur
    /// Rust-Tests hängen hier ein Testnetz an (Quelltextprüfung in `tests/zielschutz_cli.rs`).
    pub test_network: Option<os_fetch::guard::TestNetwork>,
}

fn set_error(e: &SetError) -> CliError {
    let mut msg = e.to_string();
    if let SetError::UnknownKey {
        suggestion: None, ..
    } = e
    {
        msg.push_str(" – die setzbaren Schlüssel listet `openspider --help set`");
    }
    CliError::usage(msg)
}

/// Werte von `--export-format` für Tabellen (OUT-195).
const TABLE_FORMATS: &str = "csv, xls, xlsx, gsheet";

/// Format der Tabellen, dazu das des Maßnahmenplans, wenn `--export-format` eines nennt (OUT-194). Die beiden Listen
/// überschneiden sich nicht: Was für die eine Art nicht gilt, lässt sie bei ihrem Standard.
fn parse_format(args: &RunArgs) -> Result<(Format, Option<PlanFormat>), CliError> {
    let Some(raw) = args.export_format.as_deref() else {
        return Ok((Format::Csv, None));
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "csv" | "xls" | "gsheet" => Ok((Format::Csv, None)),
        "xlsx" => Ok((Format::Xlsx, None)),
        other => match PlanFormat::parse(other) {
            Some(format) => Ok((Format::Csv, Some(format))),
            None => Err(CliError::usage(format!(
                "unbekanntes Exportformat '{other}' – gültig: {TABLE_FORMATS}; nur für den Report '{}': {}",
                names::ACTION_PLAN,
                PlanFormat::NAMES
            ))),
        },
    }
}

/// Konfiguration: Datei laden → `--set` (und `--max-urls`) → `--resolve` → Validierung.
/// Warnungen aus Datei und Validierung gehen als Warnungen nach stderr.
fn build_config(
    mut loaded: LoadedConfig,
    args: &RunArgs,
    list_mode: bool,
    rep: &Reporter,
) -> Result<CrawlConfig, CliError> {
    for w in &loaded.warnings {
        rep.warn(format!("Konfiguration: {w}"));
    }
    if list_mode {
        // Listenmodus: robots.txt ignorieren, Tiefe 0 (CRAWL-028); `--set` kann es wieder ändern.
        loaded.config = list_input::list_config(loaded.config);
    }
    for assignment in &args.set {
        loaded
            .config
            .apply_set(assignment)
            .map_err(|e| set_error(&e))?;
    }
    if let Some(n) = &args.max_urls {
        loaded
            .config
            .set_value("limits.max_urls", n)
            .map_err(|e| set_error(&e))?;
    }
    for rule in &args.resolve {
        os_fetch::resolve::ResolveRule::parse(rule).map_err(CliError::usage)?;
        loaded.config.network.resolve.push(rule.clone());
    }
    for issue in os_engine::config_check::validate(&loaded.config) {
        if issue.code == "custom-js-network" {
            rep.warn(format!("Konfiguration: {issue}"));
        }
    }
    // UI-151: unbekannte Issue-Kennungen werden übergangen, das Laden geht weiter.
    for mut issue in os_analyze::issues::override_warnings(&loaded.config) {
        (issue.line, issue.column) = loaded.location(&issue.path).unzip();
        rep.warn(format!("Konfiguration: {issue}"));
    }
    // OUT-201 / INTEG-017: apply selections before validating and before creating a crawl.
    apply_api_options(&mut loaded.config, args)?;
    let report = loaded.validate();
    for w in &report.warnings {
        rep.warn(format!("Konfiguration: {w}"));
    }
    if !report.errors.is_empty() {
        let lines: Vec<String> = report
            .errors
            .iter()
            .map(|e| format!("Konfiguration: {e}"))
            .collect();
        return Err(CliError::usage(lines.join("\n")));
    }
    Ok(loaded.config)
}

fn load_config_file(path: &Path) -> Result<LoadedConfig, CliError> {
    CrawlConfig::load_file(path).map_err(|e| CliError::usage(format!("Konfigurationsdatei: {e}")))
}

/// Standardprofil des Einstellungsordners (OUT-220), falls vorhanden.
fn default_profile(paths: &AppPaths) -> Result<LoadedConfig, CliError> {
    CrawlConfig::load_default(&paths.settings)
        .map_err(|e| CliError::usage(format!("Standardprofil: {e}")))
}

/// Hinweis zu einer Start-URL mit Zugangsdaten (CRAWL-001, Klarstellung 29.12.2026).
const CREDENTIALS_REMOVED: &str =
    "Zugangsdaten aus der Start-URL entfernt; Anmeldungen gehören in die Konfiguration \
     (Authentifizierung) oder in ein Profil für --auth-config";

fn host_of(url: &str) -> String {
    os_url::parse_start_url(url)
        .ok()
        .and_then(|n| n.url.host_str().map(str::to_string))
        .unwrap_or_else(|| url.to_string())
}

fn is_http_url(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Liest `--crawl-list`/`--crawl-sitemap`: Dateien als Zeilen bzw. Zellen, URLs unverändert (Sitemaps ruft
/// die Engine ab).
/// Eine Sitemap-Adresse als Quelle verliert ihre Zugangsdaten wie eine Start-URL (CRAWL-001); Einträge in Dateien bleiben.
fn read_list_sources(
    sources: &[String],
    rep: &Reporter,
) -> Result<(Vec<String>, String), CliError> {
    let mut items = Vec::new();
    let mut label: Option<String> = None;
    let mut credentials_removed = false;
    for source in sources {
        let source = source.trim();
        if is_http_url(source) {
            label.get_or_insert_with(|| host_of(source));
            let clean = os_url::start_text_without_credentials(source);
            credentials_removed |= clean.is_some();
            items.push(clean.unwrap_or_else(|| source.to_string()));
            continue;
        }
        let path = Path::new(source);
        if !path.is_file() {
            return Err(CliError::usage(format!(
                "Listenquelle '{}' nicht gefunden (Datei oder http(s)-URL einer Sitemap erwartet)",
                os_fetch::redact::url(source)
            )));
        }
        label.get_or_insert_with(|| file_label(path));
        let read = list_input::read_items(path)
            .map_err(|e| CliError::usage(format!("Listenquelle '{source}' nicht lesbar: {e}")))?;
        items.extend(read);
    }
    if credentials_removed {
        rep.warn(CREDENTIALS_REMOVED);
    }
    Ok((items, label.unwrap_or_else(|| "Liste".to_string())))
}

fn list_counter_line(c: &ListCounts) -> String {
    format!(
        "Liste: Gelesen {}, Ungültig {}, Ignorierte Zeilen {}, Duplikate entfernt {}, \
         Durch Exclude/Include entfernt {}, Sitemap-Dateien {}, Zu crawlen {}",
        c.read,
        c.invalid,
        c.ignored_lines,
        c.duplicates,
        c.excluded + c.not_included,
        c.sitemaps,
        c.to_crawl
    )
}

/// Pfad des Crawls zu `--load-crawl` (Pfad oder ID).
fn locate(arg: &str, paths: &AppPaths) -> Result<PathBuf, CliError> {
    let candidate = Path::new(arg);
    if candidate.is_file() {
        Ok(candidate.to_path_buf())
    } else if let Ok(id) = CrawlId::from_str(arg.trim()) {
        registry::find(&paths.crawls, &id).ok_or_else(|| {
            CliError::usage(format!(
                "Crawl mit der ID {id} nicht gefunden – `openspider --list-crawls` zeigt die vorhandenen Crawls"
            ))
        })
    } else {
        Err(CliError::usage(format!(
            "'{arg}' ist weder eine Crawl-Datei noch eine Crawl-ID – \
             `openspider --list-crawls` zeigt die vorhandenen Crawls"
        )))
    }
}

/// Öffnet den Crawl zu `--load-crawl` (Pfad oder ID) und liefert Pfad und gespeicherte Konfiguration.
fn open_loaded(arg: &str, paths: &AppPaths) -> Result<(PathBuf, CrawlConfig), CliError> {
    let path = locate(arg, paths)?;
    let file = CrawlFile::open(&path, OpenMode::ReadWrite)
        .map_err(|e| CliError::usage(format!("Crawl-Datei nicht ladbar: {e}")))?;
    let config = file
        .config()
        .map_err(|e| CliError::usage(format!("Crawl-Datei nicht ladbar: {e}")))?;
    Ok((path, config))
}

fn output_mode(args: &RunArgs, rep: &Reporter) -> OutputMode {
    match (args.timestamped_output, args.overwrite) {
        (true, true) => {
            rep.warn(
                "--timestamped-output und --overwrite zusammen angegeben – \
                 --timestamped-output hat Vorrang",
            );
            OutputMode::Timestamped
        }
        (true, false) => OutputMode::Timestamped,
        (false, true) => OutputMode::Overwrite,
        (false, false) => OutputMode::RequireEmpty,
    }
}

/// Konfiguration, gegen die Exportnamen aufgelöst werden: Enthält der geladene Crawl Alt-Text-Vorschläge, gilt der Filter
/// `Images:AI Alt Text Suggestions` als vorhanden, auch wenn sein Profil sie nicht einschaltet (08 AI-073).
fn config_for_names(
    args: &RunArgs,
    paths: &AppPaths,
    config: &CrawlConfig,
) -> Result<CrawlConfig, CliError> {
    let mut named = config.clone();
    if let Some(arg) = &args.load_crawl {
        let (path, _) = open_loaded(arg, paths)?;
        let file = CrawlFile::open(&path, OpenMode::ReadOnly)
            .map_err(|e| CliError::usage(e.to_string()))?;
        if os_analyze::tabs::ai_suggestions::alt_active(config, Some(&file)) {
            named.ai.enabled = true;
            named.ai.suggestions.alt = true;
        }
    }
    Ok(named)
}

fn resolve_exports(
    args: &RunArgs,
    cfg: &os_model::CrawlConfig,
    preview: os_ai::PreviewSwitch,
    lenient: Option<&Reporter>,
) -> Result<Vec<Resolved>, CliError> {
    let mut exports: Vec<Resolved> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for (kind, lists) in [
        (Kind::Tab, &args.export_tabs),
        (Kind::Bulk, &args.bulk_export),
        (Kind::Report, &args.save_report),
    ] {
        for list in lists {
            for name in names::split_list(list) {
                match names::resolve_in(kind, &name, cfg, preview) {
                    Ok(resolved) => {
                        if !exports.iter().any(|e| e.key() == resolved.key()) {
                            exports.push(resolved);
                        }
                    }
                    Err(unknown) => match lenient {
                        // Vorlage aus einer neueren Version: Warnung, die übrigen Exporte laufen (OUT-075).
                        Some(rep) => rep.warn(format!(
                            "Export übersprungen – {}",
                            names::unknown_message(kind, &unknown)
                        )),
                        None => problems.push(names::unknown_message(kind, &unknown)),
                    },
                }
            }
        }
    }
    if problems.is_empty() {
        Ok(exports)
    } else {
        Err(CliError::usage(problems.join("\n")))
    }
}

/// Prüft alle Argumente und bereitet den Lauf vor. Kein Netzzugriff. Den Zielschutz (OUT-275) liest der Plan
/// aus der Umgebung des Prozesses.
pub fn build(args: &RunArgs, paths: AppPaths, rep: &Reporter) -> Result<Plan, CliError> {
    build_with_env(args, paths, rep, &TargetEnv::process())
}

/// Wie [`build`] mit eingespeister Umgebung des Zielschutzes (Tests ohne Änderung der Prozessumgebung).
pub fn build_with_env(
    args: &RunArgs,
    paths: AppPaths,
    rep: &Reporter,
    env: &TargetEnv,
) -> Result<Plan, CliError> {
    checked(build_impl(args, paths, rep, None, None, &SystemClock, env))
}

/// Vergleichs-Unterfilter (OUT-151) nur mit Vergleich und nicht am Tab „Change Detection“ (OUT-203).
fn checked(plan: Result<Plan, CliError>) -> Result<Plan, CliError> {
    let plan = plan?;
    let comparison = plan.compare_with_previous || plan.explicit_previous.is_some();
    // Ohne gespeichertes HTML entstünde kein einziges Dokument (OUT-289). Ein geladener Crawl kann HTML enthalten, auch wenn
    // sein Profil es heute nicht mehr speichert; darüber entscheidet der Export an der Datei.
    // Gerendertes HTML entsteht nur mit JavaScript-Rendering.
    let extraction = &plan.config.extraction;
    let rendered = extraction.store_rendered_html
        && plan.config.rendering.mode == os_model::RenderingMode::JavaScript;
    if !matches!(plan.source, Source::Load { .. })
        && !(extraction.store_html || rendered)
        && plan.exports.iter().any(
            |e| matches!(e, Resolved::Bulk(name) if name == os_export::catalog::bulk_web::MARKDOWN),
        )
    {
        return Err(CliError::usage(format!(
            "'{}' braucht gespeichertes HTML: „HTML speichern“ im Profil einschalten oder --set extraction.store_html=true angeben; „Gerendertes HTML speichern“ genügt nur mit JavaScript-Rendering (OUT-289)",
            os_export::catalog::bulk_web::MARKDOWN
        )));
    }
    for item in &plan.exports {
        if let Resolved::CompareTab { tab, filter, class } = item {
            let name = format!("{tab}:{filter}:{}", class.as_str());
            if tab == os_analyze::compare::CHANGE_DETECTION_TAB {
                return Err(CliError::usage(format!(
                    "'{name}': Change Detection hat keine Unterfilter Added/New/Removed/Missing (TECH-307)"
                )));
            }
            if !comparison {
                return Err(CliError::usage(format!(
                    "'{name}': Unterfilter nur im Vergleich – --crawl-comparison <id1> <id2> oder --project-name <Name> --compare-with-previous (OUT-151)"
                )));
            }
        }
    }
    Ok(plan)
}

/// Wie [`build`] für geplante Aufgaben: Exporte als Stapel mit den Optionen aus `batch`, unbekannte
/// Exportnamen werden zu Warnungen.
pub fn build_for_task(
    args: &RunArgs,
    paths: AppPaths,
    rep: &Reporter,
    batch: BatchSettings,
) -> Result<Plan, CliError> {
    checked(build_impl(
        args,
        paths,
        rep,
        Some(batch),
        None,
        &SystemClock,
        &TargetEnv::process(),
    ))
}

/// Task execution keeps its injected secret backend, including machine-bound auth profiles.
pub fn build_for_task_with_secrets(
    args: &RunArgs,
    paths: AppPaths,
    rep: &Reporter,
    batch: BatchSettings,
    secrets: &dyn os_fetch::SecretStore,
) -> Result<Plan, CliError> {
    build_for_task_with_clock(args, paths, rep, batch, secrets, &SystemClock)
}

/// Scheduling uses its own clock for imported cookie expiry as well as task timestamps.
pub fn build_for_task_with_clock(
    args: &RunArgs,
    paths: AppPaths,
    rep: &Reporter,
    batch: BatchSettings,
    secrets: &dyn os_fetch::SecretStore,
    clock: &dyn os_model::Clock,
) -> Result<Plan, CliError> {
    // Geplante Läufe bekommen den Zielschutz nur aus der Umgebung ihres Prozesses (OUT-275, Entscheidung 6).
    checked(build_impl(
        args,
        paths,
        rep,
        Some(batch),
        Some(secrets),
        clock,
        &TargetEnv::process(),
    ))
}

fn build_impl(
    args: &RunArgs,
    paths: AppPaths,
    rep: &Reporter,
    batch: Option<BatchSettings>,
    secrets: Option<&dyn os_fetch::SecretStore>,
    clock: &dyn os_model::Clock,
    env: &TargetEnv,
) -> Result<Plan, CliError> {
    if args.use_google_analytics.is_some() {
        return Err(CliError::usage("--use-google-analytics (Universal Analytics) wird nicht mehr unterstützt; --use-google-analytics-4 verwenden"));
    }
    // OUT-203, OUT-200 (Plan M4 E-2 b, M4-F02): Kennzahlen von `--export-custom-summary` vor dem Crawl prüfen; ohne
    // Schalter „KI (Vorschau)“ gelten KI-Kennzahlen als unbekannt.
    let preview = names::preview_in(&paths);
    if let Some(list) = &args.export_custom_summary {
        let problems: Vec<String> = names::split_list(list)
            .iter()
            .filter_map(|metric| names::resolve_metric(metric, preview).err())
            .map(|unknown| names::unknown_metric_message(&unknown))
            .collect();
        if !problems.is_empty() {
            return Err(CliError::usage(problems.join("\n")));
        }
    }
    let unsupported = args.unsupported();
    if !unsupported.is_empty() {
        return Err(CliError::usage(format!(
            "{} wird in dieser Version noch nicht unterstützt",
            unsupported.join(", ")
        )));
    }
    let ai = crate::ai::Request::parse(args, preview)?;
    if args.export_query.is_some() && !preview.is_on() {
        return Err(CliError::usage(
            "--export-query: Die KI-Funktionen sind in den Einstellungen ausgeschaltet (Schalter „KI“)",
        ));
    }
    if let (Some(arg), false) = (&args.load_crawl, args.resume) {
        if ai.as_ref().is_some_and(|ai| ai.may_send()) {
            crate::ai::refuse_interrupted(&locate(arg, &paths)?)?;
        }
    }

    let evnxt = crate::evnxt::request(args)?;
    let compare_with_previous = match args.project_crawl_comparison.as_ref() {
        None => args.compare_with_previous,
        Some(None) => true,
        Some(Some(value)) if value.eq_ignore_ascii_case("true") => true,
        Some(Some(value)) if value.eq_ignore_ascii_case("false") && !args.compare_with_previous => false,
        _ => return Err(CliError::usage("--project-crawl-comparison: gültige Werte true oder false; widersprüchliche Angaben. Syntax: --project-name \"MeinProjekt\" --project-crawl-comparison true")),
    };
    if compare_with_previous
        && args
            .project_name
            .as_ref()
            .is_none_or(|p| p.trim().is_empty())
    {
        return Err(CliError::usage(
            "Projektname fehlt: --project-name <Name> --project-crawl-comparison true",
        ));
    }
    if compare_with_previous && args.no_store {
        return Err(CliError::usage("Auto comparison requires a stored crawl"));
    }
    if let Some(ids) = &args.crawl_comparison {
        if ids.len() != 2
            || args.crawl.is_some()
            || !args.crawl_list.is_empty()
            || !args.crawl_sitemap.is_empty()
            || args.load_crawl.is_some()
            || args.resume
            || args.no_store
            || compare_with_previous
        {
            return Err(CliError::usage("--crawl-comparison erwartet zwei Crawls und schließt andere Quellen und Auto-Vergleich aus"));
        }
        let mut sides = Vec::new();
        for id in ids {
            let (path, _) = open_loaded(id, &paths)?;
            let file = CrawlFile::open(&path, OpenMode::ReadOnly)
                .map_err(|e| CliError::usage(e.to_string()))?;
            let meta = file.meta().map_err(|e| CliError::usage(e.to_string()))?;
            sides.push((meta.started_at, meta.crawl_id, path));
        }
        if sides[0].1 == sides[1].1 {
            return Err(CliError::usage(
                "Vergleich mit sich selbst ist nicht erlaubt",
            ));
        }
        sides.sort_by_key(|(at, id, _)| (*at, id.to_string()));
        let comparison_config = args
            .config
            .as_ref()
            .map(|path| {
                let loaded = load_config_file(path)?;
                build_config(loaded, args, false, rep).map(|cfg| cfg.compare)
            })
            .transpose()?;
        let mut effective = args.clone();
        effective.config = None;
        effective.crawl_comparison = None;
        effective.load_crawl = Some(sides[1].2.to_string_lossy().into_owned());
        let mut plan = build_impl(&effective, paths, rep, batch, secrets, clock, env)?;
        plan.explicit_previous = Some(sides[0].2.clone());
        plan.explicit_compare_config = comparison_config;
        return Ok(plan);
    }
    // OUT-275: Zielschutz nur aus Schalter und Umgebung dieses Aufrufs (ungültige Werte → Exit-Code 2).
    let protection = crate::targets::from_invocation(args, env, rep)?;
    let (format, plan_format) = parse_format(args)?;
    let xls = args
        .export_format
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("xls"));
    let mut google = crate::google::validate(args, &paths)?;

    // Quelle
    let list_sources: Vec<String> = args
        .crawl_list
        .iter()
        .chain(args.crawl_sitemap.iter())
        .cloned()
        .collect();
    let source_count = usize::from(args.crawl.is_some())
        + usize::from(!list_sources.is_empty())
        + usize::from(args.load_crawl.is_some());
    if source_count == 0 {
        return Err(CliError::usage(
            "keine Quelle angegeben: --crawl <url>, --crawl-list <quelle> oder --load-crawl \
             <datei|id> (Hilfe: openspider --help)",
        ));
    }
    if source_count > 1 {
        return Err(CliError::usage(
            "--crawl, --crawl-list/--crawl-sitemap und --load-crawl schließen sich gegenseitig aus",
        ));
    }
    if args.resume && args.load_crawl.is_none() {
        return Err(CliError::usage("--resume braucht --load-crawl <datei|id>"));
    }
    if args.no_store && args.load_crawl.is_some() {
        return Err(CliError::usage(
            "--no-store gilt nur für neue Crawls; ein geladener Crawl wird nie gelöscht",
        ));
    }

    let has_overrides = args.config.is_some()
        || !args.set.is_empty()
        || args.max_urls.is_some()
        || !args.resolve.is_empty();

    // AI-013, AI-022: Ein Budget steht im Profil, wenn dort oder über `--set` eine Grenze genannt ist.
    let mut budget_known = args.set.iter().any(|a| a.trim().starts_with("ai.budget."));
    let names_budget = |loaded: &LoadedConfig| {
        ["crawl", "unlimited", "areas"]
            .iter()
            .any(|key| loaded.location(&format!("ai.budget.{key}")).is_some())
    };
    let (source, mut config, mut resume_config, project_default_name) =
        if let Some(arg) = &args.load_crawl {
            let (path, stored) = open_loaded(arg, &paths)?;
            budget_known |= crate::ai::budget_in_file(&path);
            let mut resume_config = None;
            let mut config = stored.clone();
            if has_overrides {
                if args.resume {
                    let base = match &args.config {
                        Some(file) => load_config_file(file)?,
                        None => LoadedConfig::from_config(stored),
                    };
                    let cfg = build_config(base, args, false, rep)?;
                    config = cfg.clone();
                    resume_config = Some(cfg);
                } else {
                    rep.warn(
                    "--config, --set, --max-urls und --resolve wirken nur beim Crawlen oder mit \
                     --resume; die gespeicherte Konfiguration des Crawls bleibt maßgeblich",
                );
                }
            }
            (Source::Load { path }, config, resume_config, None)
        } else {
            let list_mode = args.crawl.is_none();
            let base = match &args.config {
                Some(file) => load_config_file(file)?,
                None => default_profile(&paths)?,
            };
            budget_known |= names_budget(&base);
            let mut config = build_config(base, args, list_mode, rep)?;
            if let Some(url) = &args.crawl {
                if !url.contains("://") {
                    rep.info(format!(
                        "Hinweis: URL ohne Schema – 'http://' wird ergänzt ({})",
                        os_fetch::redact::url(url)
                    ));
                }
                let start = os_url::parse_crawl_start(url).map_err(|e| {
                    CliError::usage(format!(
                        "ungültige Start-URL '{}': {e}",
                        os_fetch::redact::url(url)
                    ))
                })?;
                if start.credentials_removed {
                    rep.warn(CREDENTIALS_REMOVED);
                }
                let name = host_of(url);
                (
                    Source::Spider {
                        start_url: start.url.encoded,
                    },
                    config,
                    None,
                    Some(name),
                )
            } else {
                let (mut items, label) = read_list_sources(&list_sources, rep)?;
                let originals = crate::upload::prepare(&mut items);
                let plan = list_input::plan(&items, &config)
                    .map_err(|e| CliError::usage(format!("Liste nicht auswertbar: {e}")))?;
                rep.info(list_counter_line(&plan.counts));
                if plan.counts.read == 0 && plan.counts.sitemaps == 0 {
                    return Err(CliError::usage(
                    "Leere Liste: keine einzige URL gefunden (erwartet: http(s)-URLs, eine Sitemap \
                     oder eine Datei mit URLs)",
                ));
                }
                config.mode = os_model::CrawlMode::List;
                (
                    Source::List {
                        items,
                        originals,
                        label: label.clone(),
                    },
                    config,
                    None,
                    Some(label),
                )
            }
        };

    if evnxt.is_some() {
        if matches!(source, Source::Spider { .. }) {
            crate::evnxt::store_sources(&mut config, &args.set, rep)?;
        } else if args.resume && !(config.extraction.store_html && config.extraction.http_headers) {
            // Nachträglich eingeschaltet fehlten beide für die schon gecrawlten Seiten; das Audit wäre stillschweigend lückenhaft.
            rep.info(
                "Hinweis: Dieser Crawl speichert Quelltext und Antwort-Header nicht vollständig; für evnxt neu crawlen",
            );
        }
    }

    let ai = ai
        .map(|ai| ai.resolve(&mut config, budget_known, args.require_apis, rep))
        .transpose()?;
    if args.resume && ai.is_some() {
        resume_config = Some(config.clone());
    }
    let export_query = args
        .export_query
        .as_deref()
        .map(|name| {
            // Bei einem geladenen Crawl gilt `--config` sonst nicht; seine Abfragen stehen trotzdem zur Wahl.
            let profile = match &args.config {
                Some(file) if args.load_crawl.is_some() => Some(load_config_file(file)?.config),
                _ => None,
            };
            let configs: Vec<&CrawlConfig> = profile.iter().chain([&config]).collect();
            let loaded = match &source {
                Source::Load { path } => Some(path.as_path()),
                _ => None,
            };
            crate::ai::query::resolve(name, &configs, loaded)
        })
        .transpose()?;

    let task_mode = batch.is_some();
    let mut effective = args.clone();
    let mut batch = batch;
    if let Some(preset) = args.export_preset.as_deref() {
        let candidate = Path::new(preset);
        let path = if candidate.is_file() {
            candidate.to_path_buf()
        } else {
            if candidate.components().count() != 1 || preset.contains(['/', '\\']) || preset == ".."
            {
                return Err(CliError::usage("Export-Preset nicht gefunden"));
            }
            paths
                .settings
                .join("export-presets")
                .join(format!("{preset}.ospreset"))
        };
        let preset = os_export::types::ExportPreset::load(&path)
            .map_err(|e| CliError::usage(format!("Export-Preset: {e}")))?;
        batch = Some(BatchSettings {
            single_workbook: preset.single_workbook,
            skip_empty: preset.skip_empty,
        });
        for item in preset.items {
            let name = item.name.replace(',', "\\,");
            match item.kind.to_ascii_lowercase().as_str() {
                "tab" | "view" => effective.export_tabs.push(name),
                "bulk" => effective.bulk_export.push(name),
                "report" => effective.save_report.push(name),
                other => {
                    return Err(CliError::usage(format!(
                        "Unbekannte Exportart im Preset: {other}"
                    )))
                }
            }
        }
    }
    if args.single_workbook || args.skip_empty_exports {
        let settings = batch.get_or_insert_with(BatchSettings::default);
        settings.single_workbook |= args.single_workbook;
        settings.skip_empty |= args.skip_empty_exports;
    }
    let named = config_for_names(args, &paths, &config)?;
    let mut exports = resolve_exports(
        &effective,
        &named,
        preview,
        args.export_preset
            .is_some()
            .then_some(rep)
            .or_else(|| batch.is_some().then_some(rep)),
    )?;
    let crawl_path_urls = args
        .export_crawl_path
        .iter()
        .flat_map(|arg| arg.split(','))
        .map(|raw| {
            os_url::parse_start_url(raw)
                .map(|url| url.encoded)
                .map_err(|e| CliError::usage(format!("--export-crawl-path: {e}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Explicit CLI names always fail before a crawl, including when a preset is used.
    if !task_mode {
        resolve_exports(args, &named, preview, None)?;
    }
    let is_action_plan =
        |e: &Resolved| matches!(e, Resolved::Report(name) if name == names::ACTION_PLAN);
    let action_plan = exports
        .iter()
        .any(is_action_plan)
        .then(|| plan_format.unwrap_or_default());
    if let Some(format) = plan_format {
        let (name, format) = (names::ACTION_PLAN, format.extension());
        if action_plan.is_none() {
            return Err(CliError::usage(format!(
                "--export-format {format} gilt nur für den Report '{name}' (--save-report \"{name}\"); \
                 andere Exporte: {TABLE_FORMATS}"
            )));
        }
        if exports.len() > 1 || !crawl_path_urls.is_empty() || export_query.is_some() {
            rep.info(format!(
                "Hinweis: --export-format {format} gilt nur für '{name}'; die übrigen Exporte werden als CSV geschrieben"
            ));
        }
    }
    if batch.is_some_and(|b| b.single_workbook) && xls {
        return Err(CliError::usage(
            "--single-workbook benötigt xlsx oder gsheet",
        ));
    }
    if let Some(segment) = args.segment.as_deref() {
        if segment != "all" && !config.segments.list.iter().any(|s| s.name == segment) {
            return Err(CliError::usage(format!("Unbekanntes Segment: {segment}")));
        }
    }
    if let Some(profile) = &args.auth_config {
        config
            .auth
            .profile_refs
            .push(profile.to_string_lossy().into_owned());
    }
    let auth = if matches!(source, Source::Load { .. }) && !args.resume {
        crate::auth::AuthSession::default()
    } else if let Some(secrets) = secrets {
        crate::auth::load_with_clock(
            &config,
            &paths,
            rep,
            secrets,
            std::env::var("OPENSPIDER_AUTH_PASSPHRASE").ok().as_deref(),
            clock,
        )?
    } else {
        crate::auth::load(&config, &paths, rep)?
    };
    if resume_config.is_some() || (args.resume && args.auth_config.is_some()) {
        resume_config = Some(config.clone());
    }
    if config.rendering.chromium_path.is_none() && std::env::var_os("OPENSPIDER_CHROMIUM").is_none()
    {
        config.rendering.chromium_path =
            crate::browser::installed(&paths).map(|p| p.to_string_lossy().into_owned());
        if resume_config.is_some() {
            resume_config = Some(config.clone());
        }
    }
    if config.rendering.mode == os_model::RenderingMode::JavaScript
        && (!matches!(source, Source::Load { .. }) || args.resume)
    {
        os_render::api::check_available(&os_render::LaunchOpts {
            chromium_path: config.rendering.chromium_path.as_ref().map(Into::into),
            ..Default::default()
        })
        .map_err(|e| {
            CliError::usage(format!(
                "JavaScript-Rendering: {e}; Chromium installieren: openspider --install-browser"
            ))
        })?;
    }

    // AI-107: Ohne Chromium kein PDF; das steht vor einem Lauf fest, der Zeit und Geld kostet.
    if action_plan == Some(PlanFormat::Pdf)
        && ai
            .as_ref()
            .is_some_and(|ai| ai.tasks.contains(&crate::ai::AiTask::Audit))
    {
        crate::ai::action_plan::check_pdf(config.rendering.chromium_path.as_deref())
            .map_err(CliError::usage)?;
    }

    // OUT-275: Mit `block` lehnen Host-Auflösung mit Port, eigene Header `Host`/`X-Forwarded-Host` und ein wirksamer
    // Proxy den Crawl vor dem Start ab (auch beim Fortsetzen). Ein geladener Crawl ohne `--resume` ruft nichts ab.
    // OUT-275 (Klärung 7): Ein mit `block` begonnener Crawl wird nur mit `block` fortgesetzt (vor jedem Request).
    if let (Source::Load { path }, true) = (&source, args.resume) {
        crate::targets::check_resume(&protection, path)?;
    }
    if !matches!(source, Source::Load { .. }) || args.resume {
        crate::targets::check_before_crawl(&protection, &config, env)?;
    }

    // Ausgabeordner (nur, wenn Dateien entstehen)
    let output = if !exports.is_empty()
        || !crawl_path_urls.is_empty()
        || args.save_crawl
        || args.create_sitemap
        || args.create_images_sitemap
        || export_query.is_some()
    {
        let mode = output_mode(args, rep);
        let base = match &args.output_folder {
            Some(dir) => dir.clone(),
            None => std::env::current_dir()
                .map_err(|e| CliError::usage(format!("Arbeitsverzeichnis nicht lesbar: {e}")))?,
        };
        let dir = output::prepare(&base, mode, &SystemClock)
            .map_err(|e| CliError::usage(format!("Ausgabeordner: {e}")))?;
        Some(dir)
    } else {
        None
    };

    if args.timestamped_output {
        if let Some(target) = &mut google {
            target.timestamp = output
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().into_owned());
        }
    }

    // Plan M4 E1 (E-2 b, M4-F02): ohne Schalter „KI (Vorschau)“ der App-Einstellungen läuft der Crawl (auch als
    // geplante Aufgabe) ohne KI-Schritte; eingeschränkt wird die Laufkopie, nicht das gespeicherte Profil.
    preview.restrict(&mut config);
    if let Some(resume) = resume_config.as_mut() {
        preview.restrict(resume);
    }

    let project = args
        .project_name
        .clone()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| "Default".to_string());
    let name = args
        .task_name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .or(project_default_name)
        .unwrap_or_default();

    exports.retain(|e| !is_action_plan(e));

    Ok(Plan {
        api_secrets: None,
        require_apis: args.require_apis,
        header_labels: crate::column_headers::labels(args.column_headers.as_deref(), &paths)?,
        auth,
        create_sitemap: args.create_sitemap,
        create_images_sitemap: args.create_images_sitemap,
        xls,
        google,
        compare_with_previous,
        explicit_previous: None,
        explicit_compare_config: None,
        batch,
        segment: args.segment.clone(),
        source,
        config,
        resume_config,
        exports,
        crawl_path_urls,
        format,
        output,
        save_crawl: args.save_crawl,
        no_store: args.no_store,
        resume: args.resume,
        max_pause: match args.max_pause_h.unwrap_or(DEFAULT_MAX_PAUSE_H) {
            0 => None,
            hours => Some(std::time::Duration::from_secs(u64::from(hours) * 3600)),
        },
        fail_on_start_error: args.fail_on_start_error,
        strict: args.strict,
        project,
        name,
        paths,
        protection,
        evnxt,
        ai,
        action_plan,
        export_query,
        test_network: None,
    })
}

fn apply_api_options(cfg: &mut CrawlConfig, args: &RunArgs) -> Result<(), CliError> {
    for (flag, values, count) in [
        (
            "--use-google-analytics-4",
            args.use_google_analytics_4.as_deref(),
            4,
        ),
        (
            "--use-google-search-console",
            args.use_google_search_console.as_deref(),
            2,
        ),
    ] {
        if let Some(values) = values {
            if values.len() != count || values.iter().any(|s| s.trim().is_empty()) {
                return Err(CliError::usage(format!(
                    "{flag}: {count} nicht leere Werte für Konto und Property erforderlich"
                )));
            }
        }
    }
    os_integrations::crawl_glue::configure_google(
        cfg,
        args.use_google_analytics_4.as_deref(),
        args.use_google_search_console.as_deref(),
    )
    .map_err(|e| CliError::usage(e.to_string()))?;
    cfg.api.psi.enabled |= args.use_pagespeed;
    cfg.api.ahrefs.enabled |= args.use_ahrefs;
    cfg.api.majestic.enabled |= args.use_majestic;
    cfg.api.moz.enabled |= args.use_mozscape;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rep() -> std::sync::Arc<Reporter> {
        Reporter::new(false)
    }

    /// Datenordner der Tests; Testumgebung (05 UI-004, Nachtrag K4-19): ohne eigene `settings.toml` mit Schalter „KI“
    /// aus, sofern ein Test nichts anderes verlangt (der Standard der Einstellung ist ab 1.1 „an“).
    fn paths(dir: &Path) -> AppPaths {
        let paths = os_store::paths::app_paths_with_home(Some(dir.as_os_str()));
        if !os_model::settings::AppSettings::path_in(&paths.settings).exists() {
            let mut off = os_model::settings::AppSettings::default();
            off.ai_app.preview_enabled = false;
            off.save(&paths.settings).unwrap();
        }
        paths
    }

    fn args(list: &[&str]) -> RunArgs {
        use clap::Parser;
        let mut full = vec!["openspider"];
        full.extend_from_slice(list);
        crate::args::Cli::try_parse_from(full).unwrap().run
    }

    // spec: OUT-289
    // spec: OUT-203
    #[test]
    fn markdown_export_is_refused_only_if_the_profile_stores_no_html_at_all() {
        const ORIGINAL: &str = "extraction.store_html=true";
        const RENDERED: &str = "extraction.store_rendered_html=true";
        const JAVASCRIPT: &str = "rendering.mode=javascript";
        for (settings, accepted) in [
            (&[][..], false),
            (&[JAVASCRIPT], false),
            // Ohne Rendering entsteht kein gerendertes HTML; das meldet schon die Prüfung des Profils.
            (&[RENDERED], false),
            (&[RENDERED, JAVASCRIPT], true),
            (&[ORIGINAL], true),
            (&[ORIGINAL, RENDERED, JAVASCRIPT], true),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let out = dir.path().join("out");
            std::fs::create_dir(&out).unwrap();
            let mut list = vec!["--crawl", "http://site.test/", "--bulk-export"];
            list.extend([
                os_export::catalog::bulk_web::MARKDOWN,
                "--output-folder",
                out.to_str().unwrap(),
            ]);
            for setting in settings {
                list.extend(["--set", *setting]);
            }
            match build(&args(&list), paths(dir.path()), &rep()) {
                Ok(_) => assert!(accepted, "{settings:?}"),
                Err(err) => {
                    assert!(!accepted, "{settings:?}: {}", err.message);
                    assert_eq!(err.exit, crate::exit::Exit::Usage);
                    let key = if settings.contains(&RENDERED) {
                        "extraction.store_rendered_html"
                    } else {
                        "extraction.store_html"
                    };
                    assert!(err.message.contains(key), "{settings:?}: {}", err.message);
                }
            }
        }
    }

    // spec: OUT-186
    #[test]
    fn set_overrides_the_config_file_and_an_unknown_key_suggests_the_closest() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.osconfig");
        std::fs::write(&file, "[speed]\nthreads = 5\n").unwrap();
        let cfg_path = file.to_string_lossy().into_owned();

        let plan = build(
            &args(&[
                "--crawl",
                "http://site.test/",
                "--config",
                &cfg_path,
                "--set",
                "threads=10",
            ]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap();
        assert_eq!(plan.config.speed.threads, 10);

        let err = build(
            &args(&["--crawl", "http://site.test/", "--set", "threadz=1"]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap_err();
        assert_eq!(err.exit, crate::exit::Exit::Usage);
        assert!(err.message.contains("threads"), "{}", err.message);

        let err = build(
            &args(&["--crawl", "http://site.test/", "--set", "threads=abc"]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap_err();
        assert!(
            err.message.contains("ungültiger Wert für threads"),
            "{}",
            err.message
        );
    }

    // spec: OUT-186
    #[test]
    fn max_urls_is_a_short_form_of_the_limit_key() {
        let dir = tempfile::tempdir().unwrap();
        let plan = build(
            &args(&["--crawl", "http://site.test/", "--max-urls", "7"]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap();
        assert_eq!(plan.config.limits.max_urls, 7);
    }

    // spec: OUT-182, OUT-191
    #[test]
    fn spider_defaults_project_and_name_from_the_host() {
        let dir = tempfile::tempdir().unwrap();
        let plan = build(
            &args(&["--crawl", "Site.Test/start"]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap();
        assert_eq!(plan.project, "Default");
        assert_eq!(plan.name, "site.test");
        let Source::Spider { start_url } = &plan.source else {
            panic!("Spider erwartet");
        };
        assert_eq!(start_url, "http://site.test/start");
    }

    // Gilt auch für geplante Aufgaben: Sie starten über denselben Plan.
    // spec: CRAWL-001, OUT-225
    #[test]
    fn credentials_in_the_start_url_are_removed_with_one_warning() {
        let dir = tempfile::tempdir().unwrap();
        let rep = rep();
        let args = args(&["--crawl", "https://nutzer:geheim-001@site.test/a"]);
        let plan = build(&args, paths(dir.path()), &rep).unwrap();
        let Source::Spider { start_url } = &plan.source else {
            panic!("Spider erwartet");
        };
        assert_eq!(start_url, "https://site.test/a");
        assert_eq!(plan.name, "site.test");
        let warnings = rep.warning_messages();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("entfernt") && !warnings[0].contains("geheim"));
    }

    // spec: CRAWL-001, OUT-225
    #[test]
    fn a_sitemap_source_loses_its_credentials_and_a_list_entry_keeps_them() {
        let dir = tempfile::tempdir().unwrap();
        let entry = "https://n:k@site.test/b".to_string();
        let list = dir.path().join("liste.txt");
        std::fs::write(&list, &entry).unwrap();
        let rep = rep();
        let sources = [
            "https://nutzer:geheim-001@site.test/sitemap.xml".to_string(),
            list.to_string_lossy().into_owned(),
        ];
        let (items, label) = read_list_sources(&sources, &rep).unwrap();
        assert_eq!(items, ["https://site.test/sitemap.xml".to_string(), entry]);
        assert_eq!(label, "site.test");
        assert_eq!(rep.warning_messages(), [CREDENTIALS_REMOVED]);
        let error = read_list_sources(&["nutzer:geheim-001@site.test".into()], &rep).unwrap_err();
        assert!(!error.message.contains("geheim"), "{}", error.message);
    }

    // spec: OUT-182
    #[test]
    fn an_invalid_start_url_is_a_usage_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = build(&args(&["--crawl", "ftp://x"]), paths(dir.path()), &rep()).unwrap_err();
        assert_eq!(err.exit, crate::exit::Exit::Usage);
    }

    // spec: OUT-183
    #[test]
    fn an_empty_list_is_a_usage_error() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("leer.txt");
        std::fs::write(&list, "# nichts\n\n").unwrap();
        let err = build(
            &args(&["--crawl-list", &list.to_string_lossy()]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap_err();
        assert!(err.message.contains("Leere Liste"), "{}", err.message);
    }

    // spec: OUT-183
    #[test]
    fn list_mode_uses_the_list_defaults_and_the_file_name() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("urls.txt");
        std::fs::write(&list, "http://site.test/a\nhttp://site.test/b\n").unwrap();
        let plan = build(
            &args(&["--crawl-list", &list.to_string_lossy()]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap();
        assert_eq!(plan.name, "urls.txt");
        assert_eq!(plan.config.limits.max_depth, Some(0));
        assert_eq!(plan.config.robots.mode, os_model::RobotsMode::Ignore);
    }

    // spec: OUT-195
    #[test]
    fn unsupported_and_unknown_formats_are_usage_errors() {
        let dir = tempfile::tempdir().unwrap();
        for (format, needle) in [("gsheet", "gsheet"), ("pdf", "csv, xls, xlsx, gsheet")] {
            let err = build(
                &args(&["--crawl", "http://site.test/", "--export-format", format]),
                paths(dir.path()),
                &rep(),
            )
            .unwrap_err();
            assert_eq!(err.exit, crate::exit::Exit::Usage);
            assert!(err.message.contains(needle), "{format}: {}", err.message);
        }
    }

    // spec: OUT-192
    #[test]
    fn duplicate_exports_are_resolved_once() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let plan = build(
            &args(&[
                "--crawl",
                "http://site.test/",
                "--export-tabs",
                "Internal:All, internal : all",
                "--output-folder",
                &out.to_string_lossy(),
            ]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap();
        assert_eq!(plan.exports.len(), 1);
    }

    // spec: OUT-190
    #[test]
    fn a_non_empty_output_folder_without_overwrite_is_rejected_before_the_crawl() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("alt.csv"), "x").unwrap();
        let base = [
            "--crawl",
            "http://site.test/",
            "--export-tabs",
            "Internal:All",
            "--output-folder",
        ];
        let out_arg = out.to_string_lossy().into_owned();
        let mut argv: Vec<&str> = base.to_vec();
        argv.push(&out_arg);
        let err = build(&args(&argv), paths(dir.path()), &rep()).unwrap_err();
        assert_eq!(err.exit, crate::exit::Exit::Usage);
        argv.push("--overwrite");
        assert!(build(&args(&argv), paths(dir.path()), &rep()).is_ok());
    }

    #[test]
    fn sources_are_mutually_exclusive_and_required() {
        let dir = tempfile::tempdir().unwrap();
        let none = build(&args(&[]), paths(dir.path()), &rep()).unwrap_err();
        assert!(none.message.contains("keine Quelle"));
        let both = build(
            &args(&["--crawl", "http://a.test/", "--load-crawl", "x"]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap_err();
        assert!(both.message.contains("schließen sich"));
        let resume = build(
            &args(&["--crawl", "http://a.test/", "--resume"]),
            paths(dir.path()),
            &rep(),
        )
        .unwrap_err();
        assert!(resume.message.contains("--resume"));
    }

    // spec: OUT-203
    // OS-Festlegung Schalter „KI (Vorschau)“ (Plan M4 E-2 b, Nutzerentscheidung 23.11.2026; M4-F02). Fixture:
    // Datenordner ohne `settings.toml` (Schalter aus) bzw. mit `ai_app.preview_enabled = true` (an). Aus: jeder
    // ausdrücklich genannte KI-Name ist ein Aufruffehler (Exit-Code 2) mit der Meldung für einen unbekannten Namen, ohne
    // KI-Namen in Vorschlag oder Liste; an: derselbe Name wird angenommen.
    #[test]
    fn ai_names_are_unknown_only_while_the_preview_switch_is_off() {
        use os_ai::PreviewSwitch;
        let ai = |n: &String| {
            names::shows_name(PreviewSwitch::ON, n) && !names::shows_name(PreviewSwitch::OFF, n)
        };
        let first = |list: Vec<String>| {
            list.into_iter()
                .find(|n| ai(n))
                .expect("KI-Name im Register")
        };
        let cases = [
            (
                "--export-tabs",
                first(names::names_with(Kind::Tab, PreviewSwitch::ON)),
                "unknown export",
            ),
            (
                "--bulk-export",
                first(names::names_with(Kind::Bulk, PreviewSwitch::ON)),
                "unknown export",
            ),
            (
                "--save-report",
                first(names::names_with(Kind::Report, PreviewSwitch::ON)),
                "unknown report",
            ),
            (
                "--export-custom-summary",
                first(names::metric_names_with(PreviewSwitch::ON)),
                "unknown metric",
            ),
        ];
        let off = tempfile::tempdir().unwrap();
        let on = tempfile::tempdir().unwrap();
        let mut settings = os_model::settings::AppSettings::default();
        settings.ai_app.preview_enabled = true;
        settings.save(&paths(on.path()).settings).unwrap();
        assert_eq!(names::preview_in(&paths(off.path())), PreviewSwitch::OFF);
        assert_eq!(names::preview_in(&paths(on.path())), PreviewSwitch::ON);

        for (flag, name, message) in cases {
            let out_dir = tempfile::tempdir().unwrap();
            let out = out_dir.path().join("out").to_string_lossy().into_owned();
            let call = [
                "--crawl",
                "http://site.test/",
                "--output-folder",
                &out,
                flag,
                &name,
            ];
            let err = build(&args(&call), paths(off.path()), &rep()).unwrap_err();
            assert_eq!(err.exit.code(), 2, "{flag} {name}");
            assert!(
                err.message.starts_with(&format!("{message} '{name}'")),
                "{flag}: {}",
                err.message
            );
            let rest = err.message.replace(&format!("'{name}'"), "''");
            for tab in names::ai_tab_ids() {
                assert!(
                    !rest.contains(&format!("{tab}:")),
                    "{flag}: {}",
                    err.message
                );
                assert!(
                    !rest.lines().any(|l| l.trim() == tab),
                    "{flag}: {}",
                    err.message
                );
            }

            let accepted = build(&args(&call), paths(on.path()), &rep());
            if flag == "--export-custom-summary" {
                // Die Option selbst ist in dieser Version noch nicht unterstützt (OUT-200, P2); die Kennzahl gilt als
                // bekannt, also keine Meldung für einen unbekannten Namen.
                let err = accepted.unwrap_err();
                assert!(!err.message.contains("unknown metric"), "{}", err.message);
                assert!(
                    err.message.contains("noch nicht unterstützt"),
                    "{}",
                    err.message
                );
            } else {
                let plan = accepted.unwrap_or_else(|e| panic!("{flag} {name}: {}", e.message));
                assert_eq!(plan.exports.len(), 1, "{flag} {name}");
            }
        }

        // Eine Nicht-KI-Kennzahl ist mit und ohne Schalter bekannt (Groß-/Kleinschreibung egal).
        let known = names::metric_names_with(PreviewSwitch::OFF);
        assert!(!known.is_empty());
        assert_eq!(
            names::resolve_metric(&known[0].to_uppercase(), PreviewSwitch::OFF),
            Ok(known[0].clone())
        );
    }
}

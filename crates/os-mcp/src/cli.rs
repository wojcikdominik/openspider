//! Kommandozeile `openspider mcp` (und der schlanke Starter `openspider-mcp` für die Prozess-Tests).
//!
//! Ablauf von [`run`]: Schalter prüfen (Widerspruch `--read-only`/`--allow` → Exit 2) → `mcp.toml` lesen
//! → Freigaben auflösen → Server auf stdin/stdout starten. `--print-config <client>` gibt stattdessen die
//! Client-Konfiguration aus und beendet sich. Exit-Codes: 0 normales Ende, 1 Laufzeitfehler, 2 Aufruffehler.

use std::io::Write;
use std::path::PathBuf;

use os_store::paths::{app_paths, AppPaths};

use crate::error::McpError;
use crate::permissions::{class_name, Permissions};
use crate::print_config::{self, Client};
use crate::server::McpServer;
use crate::settings::{self, McpSettings};
use crate::tool::{Tool, ToolContext};
use crate::{tools, transport};

/// Argumente von `openspider mcp`.
#[derive(Debug, Clone, Default, clap::Args)]
pub struct McpArgs {
    /// Ordner mit *.ospider-Dateien; keine Registry nötig (Standard: Crawl-Ordner der Anwendung).
    #[arg(long, value_name = "ORDNER")]
    pub crawl_dir: Option<PathBuf>,

    /// Internal disposable SQL sandbox process.
    #[arg(long, hide = true)]
    pub sql_worker: bool,

    /// Streamable HTTP on IPv4/IPv6 loopback instead of STDIO (token in the secret store).
    #[arg(long, hide = true)]
    pub http: bool,

    /// Loopback HTTP port (0 selects a free port).
    #[arg(long, requires = "http", hide = true)]
    pub port: Option<u16>,

    /// Freigegebene Werkzeugklassen (read, crawl, write, cost), kommagetrennt.
    #[arg(long, value_delimiter = ',', value_name = "KLASSEN")]
    pub allow: Vec<String>,

    /// Nur lesende Werkzeuge (überstimmt die Einstellungsdatei).
    #[arg(long)]
    pub read_only: bool,

    /// Gibt die Konfiguration für einen MCP-Client aus und beendet sich.
    #[arg(
        long,
        value_name = "CLIENT",
        value_parser = ["claude-desktop", "claude-code", "codex", "cursor"]
    )]
    pub print_config: Option<String>,
}

/// Startet den MCP-Server (bzw. gibt mit `--print-config` die Konfiguration aus); liefert den Exit-Code.
pub fn run(args: McpArgs) -> i32 {
    match execute(args) {
        Ok(()) => 0,
        Err(e) => {
            // Das Logging ist hier ggf. noch nicht eingerichtet; die Meldung muss auf jeden Fall nach stderr.
            let mut err = std::io::stderr().lock();
            let _ = writeln!(err, "openspider mcp: {e}");
            e.exit_code()
        }
    }
}

fn execute(args: McpArgs) -> Result<(), McpError> {
    if args.sql_worker {
        return os_store::readonly_sql::worker_main(Some(os_analyze::issues::hits))
            .map_err(McpError::Transport);
    }
    check_switches(&args)?;
    if let Some(name) = &args.print_config {
        return print_config_command(name, &args);
    }
    let paths = app_paths();
    // OUT-275 (Klärung 3): Die Umgebung des Prozesses bindet `openspider mcp`, nicht den MCP-Server der App.
    let process_env = |name: &str| std::env::var_os(name);
    let targets = TargetEnv::read(&process_env)?;
    for hint in &targets.hints {
        let _ = writeln!(std::io::stderr(), "openspider mcp: Hinweis: {hint}");
    }
    // 05 UI-004, Nachtrag 29.11.2026 (K4-89): KI-Tabs, -Spalten, -Exporte und -Issues folgen dem Schalter zum Zeitpunkt
    // des Aufrufs, in beide Richtungen; nichts wird beim Start festgelegt (SCHALTER-N3, Befund B1). Die Werkzeugliste
    // hängt nicht am Schalter (PLUGIN-N1, K4-104).
    let settings_dir = paths.settings.clone();
    let server = build_server_with_targets(
        &args,
        &paths,
        tools::offered_live(),
        std::sync::Arc::new(move || preview_in(&settings_dir)),
        &targets,
    )?;
    transport::init_logging();
    log_start(&server, &args, &paths);
    run_blocking(
        server,
        args.http,
        args.port
            .or(settings::load(&settings::path_in(&paths))?.http.port),
    )
}

/// Baut den Server: liest `mcp.toml` aus `paths.settings`, löst die Freigaben auf (`--read-only` überstimmt
/// die Datei, `--allow` erweitert sie) und legt die Aufrufumgebung an.
///
/// # Errors
/// [`McpError::Usage`] bei widersprüchlichen oder unbekannten Schaltern, [`McpError::Settings`]/[`McpError::Io`]
/// bei unlesbarer `mcp.toml`.
///
/// **Nur für Tests und Einbettungen ohne Schalter:** ohne Schalterquelle zeigen die Werkzeuge alle Tabs; ausgelieferte
/// Server nutzen [`build_server_with_switch`] (Wächtertest `os-mcp/tests/ai_preview_tools_sources.rs`).
pub fn build_server(
    args: &McpArgs,
    paths: &AppPaths,
    tools: Vec<Box<dyn Tool>>,
) -> Result<McpServer, McpError> {
    build_server_with_switch(
        args,
        paths,
        tools,
        std::sync::Arc::new(|| os_ai::PreviewSwitch::ON),
    )
}

/// Schalter „KI“ aus `settings.toml` im Einstellungsordner: fehlende Datei → Standard (an; aus, wenn nur
/// `settings.toml.broken` daliegt, SCHALTER-N2); unlesbare Datei → aus (SCHALTER-N1).
fn preview_in(settings_dir: &std::path::Path) -> os_ai::PreviewSwitch {
    os_model::settings::AppSettings::load(settings_dir)
        .map(|s| os_ai::PreviewSwitch::from_settings(&s))
        .unwrap_or(os_ai::PreviewSwitch::OFF)
}

/// Wie [`build_server`]; `ai_preview` liefert den Schalter „KI (Vorschau)“ für die Tab-Listen der Werkzeuge
/// ([`ToolContext::ai_preview`]; 05 UI-004, Nachtrag 29.11.2026, K4-89). [`build_server`] setzt „an“.
///
/// # Errors
/// Wie [`build_server`].
pub fn build_server_with_switch(
    args: &McpArgs,
    paths: &AppPaths,
    tools: Vec<Box<dyn Tool>>,
    ai_preview: std::sync::Arc<dyn Fn() -> os_ai::PreviewSwitch + Send + Sync>,
) -> Result<McpServer, McpError> {
    build_server_with_targets(args, paths, tools, ai_preview, &TargetEnv::default())
}

/// Zielschutz aus der Umgebung von `openspider mcp` (OUT-275, AGENT-020, Klärung 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TargetEnv {
    /// `OPENSPIDER_PRIVATE_TARGETS`; `None` = nicht gesetzt.
    pub private_targets: Option<os_fetch::guard::PrivateTargets>,
    /// Hinweise für stderr beim Start.
    pub hints: Vec<String>,
}

impl TargetEnv {
    /// Liest `OPENSPIDER_PRIVATE_TARGETS` über `env` (Prozessumgebung oder im Test eingespeist).
    /// `OPENSPIDER_ALLOW_PRIVATE_HOSTS` wertet `openspider mcp` nicht aus; ist sie gesetzt, gibt es einen Hinweis.
    ///
    /// # Errors
    /// [`McpError::Usage`] (Exit-Code 2), wenn die Variable einen anderen Wert als `block` oder `allow` hat
    /// (auch leer): Ein Schreibfehler schaltet den Schutz nie stillschweigend ab.
    pub fn read(env: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Result<Self, McpError> {
        use os_fetch::guard::{PrivateTargets, ALLOW_PRIVATE_HOSTS_ENV, PRIVATE_TARGETS_ENV};
        let private_targets = match env(PRIVATE_TARGETS_ENV) {
            None => None,
            Some(raw) => Some(
                raw.to_str()
                    .and_then(PrivateTargets::parse_exact)
                    .ok_or_else(|| {
                        McpError::Usage(format!(
                            "{PRIVATE_TARGETS_ENV}={:?} ist ungültig – erlaubt sind nur block und allow",
                            raw.to_string_lossy()
                        ))
                    })?,
            ),
        };
        let mut hints = Vec::new();
        if env(ALLOW_PRIVATE_HOSTS_ENV).is_some() {
            hints.push(format!(
                "{ALLOW_PRIVATE_HOSTS_ENV} wird von openspider mcp nicht ausgewertet; MCP-Crawls haben keine \
                 Positivliste"
            ));
        }
        Ok(TargetEnv {
            private_targets,
            hints,
        })
    }

    /// Wendet die Umgebung auf die Einstellungen an: `block` erzwingt den Zielschutz unabhängig von
    /// `allow_private_targets` in `mcp.toml`; `allow` und „nicht gesetzt“ ändern nichts.
    pub fn apply(&self, settings: &mut McpSettings) {
        if self.private_targets == Some(os_fetch::guard::PrivateTargets::Block) {
            settings.allow_private_targets = false;
        }
    }
}

/// Wie [`build_server_with_switch`]; dazu der Zielschutz aus der Umgebung ([`TargetEnv`], nur `openspider mcp`).
///
/// # Errors
/// Wie [`build_server`].
pub fn build_server_with_targets(
    args: &McpArgs,
    paths: &AppPaths,
    tools: Vec<Box<dyn Tool>>,
    ai_preview: std::sync::Arc<dyn Fn() -> os_ai::PreviewSwitch + Send + Sync>,
    targets: &TargetEnv,
) -> Result<McpServer, McpError> {
    check_switches(args)?;
    let mut settings = settings::load(&settings::path_in(paths))?;
    targets.apply(&mut settings);
    let permissions = Permissions::resolve(&args.allow, args.read_only, &settings)?;
    let crawl_dir = args
        .crawl_dir
        .clone()
        .unwrap_or_else(|| paths.crawls.clone());
    let mut ctx = ToolContext::for_server(crawl_dir, ai_preview);
    ctx.settings_dir = paths.settings.clone();
    ctx.settings = settings;
    Ok(McpServer::new(tools, permissions, ctx))
}

/// Meldet Widersprüche und unbekannte Klassen in den Schaltern, bevor irgendeine Datei gelesen wird.
fn check_switches(args: &McpArgs) -> Result<(), McpError> {
    Permissions::resolve(&args.allow, args.read_only, &McpSettings::default()).map(|_| ())
}

fn log_start(server: &McpServer, args: &McpArgs, paths: &AppPaths) {
    let classes: Vec<&str> = server
        .permissions()
        .classes()
        .iter()
        .map(|c| class_name(*c))
        .collect();
    let crawl_dir = args.crawl_dir.as_ref().unwrap_or(&paths.crawls);
    if !crawl_dir.is_dir() {
        tracing::warn!(dir = %crawl_dir.display(), "Crawl-Ordner existiert nicht");
    }
    tracing::info!(
        classes = ?classes,
        tools = server.exposed_tool_names().len(),
        crawl_dir = %crawl_dir.display(),
        transport = if args.http { "HTTP" } else { "STDIO" },
        "openspider mcp gestartet"
    );
}

/// Führt den Server auf einem eigenen Thread mit eigener Laufzeit aus (so auch aus einer bestehenden
/// Laufzeit heraus aufrufbar).
fn run_blocking(server: McpServer, http: bool, port: Option<u16>) -> Result<(), McpError> {
    let worker = std::thread::Builder::new()
        .name("openspider-mcp".into())
        .spawn(move || -> Result<(), McpError> {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .map_err(|e| McpError::Transport(format!("Laufzeit nicht startbar: {e}")))?;
            rt.block_on(async move {
                if http {
                    let token =
                        crate::http::TokenStore::open(os_fetch::secrets::secret_store_from_env())?;
                    let listener =
                        crate::http::HttpServer::bind(server, port.unwrap_or(0), token).await?;
                    tracing::info!(port = listener.port(), "MCP HTTP ready on loopback");
                    tokio::signal::ctrl_c()
                        .await
                        .map_err(|e| McpError::Transport(e.to_string()))?;
                    listener.stop().await;
                    Ok(())
                } else {
                    transport::serve_stdio(server).await
                }
            })
        })
        .map_err(|e| McpError::Transport(format!("Thread nicht startbar: {e}")))?;
    worker
        .join()
        .map_err(|_| McpError::Transport("Server-Thread abgestürzt".into()))?
}

/// Argumente, mit denen der Client den Server startet: `mcp` (außer beim Starter `openspider-mcp`) und die
/// angegebenen Schalter (`--crawl-dir`, `--read-only`, `--allow`).
pub fn launch_args(args: &McpArgs, with_subcommand: bool) -> Vec<String> {
    let mut out = Vec::new();
    if with_subcommand {
        out.push("mcp".to_string());
    }
    if let Some(dir) = &args.crawl_dir {
        out.push("--crawl-dir".into());
        out.push(print_config::path_string(dir));
    }
    if args.read_only {
        out.push("--read-only".into());
    }
    let allow: Vec<&str> = args
        .allow
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .collect();
    if !allow.is_empty() {
        out.push("--allow".into());
        out.push(allow.join(","));
    }
    out
}

fn print_config_command(name: &str, args: &McpArgs) -> Result<(), McpError> {
    let client = Client::parse(name)
        .ok_or_else(|| McpError::Usage(format!("--print-config: unbekannter Client \"{name}\"")))?;
    let exe = print_config::current_exe_absolute()?;
    let is_starter = exe.file_stem().is_some_and(|stem| stem == "openspider-mcp");
    let text = print_config::render(
        client,
        &print_config::path_string(&exe),
        &launch_args(args, !is_starter),
    )?;
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|e| McpError::io("stdout", e))?;
    let _ = writeln!(std::io::stderr(), "{}", client.placement_hint());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Wrapper {
        #[command(flatten)]
        args: McpArgs,
    }

    fn parse(argv: &[&str]) -> McpArgs {
        Wrapper::try_parse_from(std::iter::once("t").chain(argv.iter().copied()))
            .unwrap()
            .args
    }

    // spec: AGENT-001 [M2]
    #[test]
    fn internal_http_flags_are_hidden_and_client_launches_use_stdio() {
        use clap::CommandFactory;
        let help = Wrapper::command().render_long_help().to_string();
        assert!(!help.contains("--http"));
        assert!(!help.contains("--port"));
        let args = parse(&["--http", "--port", "4567", "--allow", "read"]);
        assert_eq!(launch_args(&args, true), ["mcp", "--allow", "read"]);
    }

    // spec: AGENT-001
    #[test]
    fn allow_takes_comma_separated_and_repeated_values() {
        let a = parse(&["--allow", "crawl,write", "--allow", "cost"]);
        assert_eq!(a.allow, ["crawl", "write", "cost"]);
        assert!(!a.read_only);
        assert!(parse(&["--read-only"]).read_only);
    }

    // spec: AGENT-001
    #[test]
    fn print_config_accepts_only_the_four_clients() {
        for c in ["claude-desktop", "claude-code", "codex", "cursor"] {
            assert_eq!(
                parse(&["--print-config", c]).print_config.as_deref(),
                Some(c)
            );
        }
        assert!(Wrapper::try_parse_from(["t", "--print-config", "vscode"]).is_err());
    }

    // spec: AGENT-001
    #[test]
    fn launch_args_carry_the_given_switches() {
        assert_eq!(launch_args(&McpArgs::default(), true), ["mcp"]);
        assert!(launch_args(&McpArgs::default(), false).is_empty());
        let a = parse(&[
            "--crawl-dir",
            "/tmp/c",
            "--allow",
            "crawl,write",
            "--read-only",
        ]);
        assert_eq!(
            launch_args(&a, true),
            [
                "mcp",
                "--crawl-dir",
                "/tmp/c",
                "--read-only",
                "--allow",
                "crawl,write"
            ]
        );
    }

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<std::ffi::OsString> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.into())
    }

    // spec: OUT-275
    // spec: AGENT-020
    // Klärungen 3 und 4: `OPENSPIDER_PRIVATE_TARGETS` nur `block`/`allow`, sonst Exit-Code 2 beim Start;
    // `OPENSPIDER_ALLOW_PRIVATE_HOSTS` wird nicht ausgewertet, aber mit Hinweis gemeldet.
    #[test]
    fn target_environment_values_and_hint() {
        use os_fetch::guard::PrivateTargets;
        let none = TargetEnv::read(&env_of(&[])).unwrap();
        assert_eq!(none, TargetEnv::default());
        let block = TargetEnv::read(&env_of(&[("OPENSPIDER_PRIVATE_TARGETS", "block")])).unwrap();
        assert_eq!(block.private_targets, Some(PrivateTargets::Block));
        assert!(block.hints.is_empty());
        let allow = TargetEnv::read(&env_of(&[("OPENSPIDER_PRIVATE_TARGETS", "allow")])).unwrap();
        assert_eq!(allow.private_targets, Some(PrivateTargets::Allow));
        for wrong in ["Block", "1", "on", "", "blokc"] {
            let err =
                TargetEnv::read(&env_of(&[("OPENSPIDER_PRIVATE_TARGETS", wrong)])).unwrap_err();
            assert_eq!(err.exit_code(), 2, "{wrong:?}");
            assert!(
                err.to_string().contains("OPENSPIDER_PRIVATE_TARGETS"),
                "{err}"
            );
        }
        let hosts =
            TargetEnv::read(&env_of(&[("OPENSPIDER_ALLOW_PRIVATE_HOSTS", "eigen.test")])).unwrap();
        assert_eq!(hosts.private_targets, None);
        assert_eq!(hosts.hints.len(), 1);
        assert!(hosts.hints[0].contains("OPENSPIDER_ALLOW_PRIVATE_HOSTS"));
        assert!(!hosts.hints[0].contains("eigen.test"));
    }

    // spec: OUT-275
    // spec: AGENT-020
    // `OPENSPIDER_PRIVATE_TARGETS=block` gilt unabhängig von `allow_private_targets = true` in `mcp.toml`;
    // `allow` und „nicht gesetzt“ lassen die Einstellung wie sie ist.
    #[test]
    fn block_in_the_environment_overrides_allow_private_targets() {
        let home = tempfile::tempdir().unwrap();
        let paths = os_store::paths::app_paths_with_home(Some(home.path().as_os_str()));
        std::fs::create_dir_all(&paths.settings).unwrap();
        std::fs::write(settings::path_in(&paths), "allow_private_targets = true\n").unwrap();
        let args = parse(&["--allow", "read,crawl"]);
        let build = |env: &[(&str, &str)]| {
            let targets = TargetEnv::read(&env_of(env)).unwrap();
            build_server_with_targets(
                &args,
                &paths,
                Vec::new(),
                std::sync::Arc::new(|| os_ai::PreviewSwitch::OFF),
                &targets,
            )
            .unwrap()
            .permissions()
            .domains()
            .allows_private_targets()
        };
        assert!(!build(&[("OPENSPIDER_PRIVATE_TARGETS", "block")]));
        assert!(build(&[("OPENSPIDER_PRIVATE_TARGETS", "allow")]));
        assert!(build(&[]));
        // Der Weg ohne Umgebung (Tests, Einbettungen) bleibt unverändert.
        assert!(build_server(&args, &paths, Vec::new())
            .unwrap()
            .permissions()
            .domains()
            .allows_private_targets());
    }

    // spec: AGENT-001
    #[test]
    fn run_reports_the_contradiction_with_exit_code_two() {
        let code = run(McpArgs {
            allow: vec!["crawl".into()],
            read_only: true,
            ..McpArgs::default()
        });
        assert_eq!(code, 2);
    }
}

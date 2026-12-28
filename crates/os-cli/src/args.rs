//! Kommandozeilen-Syntax (OUT-180 ff.): zum Referenzprodukt kompatible Flags plus markierte OS-Erweiterungen.
//!
//! Optionen, die die Referenz kennt, die diese Version aber noch nicht umsetzt (Google-Anbindung,
//! Vergleiche, API-Integrationen …), sind trotzdem deklariert: Sie erscheinen in `--help`, und ein Aufruf
//! endet mit Exit-Code 2 und einer klaren Meldung statt mit „unbekannte Option“.

use std::path::PathBuf;

use clap::{CommandFactory, Parser, Subcommand};

/// Version laut `--version`: `<semver> (<git-hash>, <os>-<arch>)` (vom Build-Skript).
pub const VERSION: &str = env!("OS_CLI_VERSION");

/// OpenSpider – Open-Source-SEO-Crawler.
#[derive(Debug, Parser)]
#[command(
    name = "openspider",
    version = VERSION,
    about,
    disable_help_flag = true,
    next_display_order = None
)]
pub struct Cli {
    /// Unterbefehl (ohne Unterbefehl gelten die Optionen des Headless-Betriebs).
    #[command(subcommand)]
    pub command: Option<Sub>,

    /// Optionen des Headless-Betriebs.
    #[command(flatten)]
    pub run: RunArgs,
}

/// Unterbefehle von `openspider`.
#[derive(Debug, Subcommand)]
pub enum Sub {
    /// Startet den MCP-Server (STDIO) für KI-Agenten.
    Mcp(os_mcp::cli::McpArgs),
}

/// Optionen des Headless-Betriebs.
#[derive(Debug, Clone, Default, clap::Args)]
#[command(group = clap::ArgGroup::new("manage").multiple(false).conflicts_with_all([
    "crawl", "crawl_list", "crawl_sitemap", "crawl_google_sheet", "load_crawl", "run_task", "list_crawls",
    "convert_config", "crawl_comparison"
]))]
pub struct RunArgs {
    // STUB(M4-C01): Ausführung ab M4-C01; in 1.1 in der Hilfe ausgeblendet (K4-106).
    /// Die im Profil eingeschalteten KI-Prompts nach dem Crawl ausführen.
    #[arg(long, help_heading = "KI")]
    pub use_ai: bool,

    /// Embeddings berechnen und semantisch auswerten (Einstellungen aus dem Profil).
    #[arg(long, help_heading = "KI")]
    pub use_embeddings: bool,

    /// KI-Aufgaben nach dem Crawl, mit Komma getrennt: decisions, suggest-title, suggest-meta, suggest-h1, suggest-alt,
    /// audit-summary.
    #[arg(long, help_heading = "KI", value_name = "LISTE")]
    pub ai_tasks: Option<String>,

    /// Nur diese Fragen stellen (IDs, mit Komma getrennt); sie müssen im Profil nicht aktiv sein.
    #[arg(long, help_heading = "KI", value_name = "IDS")]
    pub ai_questions: Option<String>,

    /// Einwilligung für diesen Lauf: Seiteninhalte gehen an die gewählten KI-Anbieter.
    #[arg(long, help_heading = "KI")]
    pub ai_consent: bool,

    /// KI-Aufgaben nur auf einer Stichprobe ausführen (5 bis 500 Seiten, ohne Zahl 25).
    #[arg(
        long,
        help_heading = "KI",
        value_name = "ANZAHL",
        num_args = 0..=1,
        default_missing_value = "25"
    )]
    pub ai_sample: Option<u16>,

    /// Startwert der Stichprobe; derselbe Wert ergibt dieselben Seiten (Standard 0).
    #[arg(long, help_heading = "KI", value_name = "ZAHL")]
    pub ai_sample_seed: Option<u64>,

    /// Stichprobe nach Segmenten schichten: jedes Segment ist vertreten.
    #[arg(long, help_heading = "KI")]
    pub ai_sample_by_segment: bool,

    /// Budget aller bezahlten Dienste für diesen Crawl in USD, z. B. 5 oder 0.01.
    #[arg(long, help_heading = "KI", value_name = "USD")]
    pub api_budget: Option<String>,

    /// Teilbudget der KI-Funktionen in USD.
    #[arg(long, help_heading = "KI", value_name = "USD")]
    pub ai_budget: Option<String>,

    /// Ergebnis einer gespeicherten Abfrage exportieren; sendet nichts an KI-Anbieter.
    #[arg(long, help_heading = "KI", value_name = "NAME")]
    pub export_query: Option<String>,

    /// Sammelaufträge der KI-Anbieter: auto oder off; on ist noch nicht verfügbar.
    #[arg(long, help_heading = "KI", value_name = "MODUS", value_parser = ["auto", "on", "off"])]
    pub ai_batch: Option<String>,

    /// KI-Antworten aus einer anderen Crawl-Datei übernehmen; unveränderte Seiten kosten dann nichts.
    #[arg(long, help_heading = "KI", value_name = "DATEI")]
    pub ai_reuse_cache: Option<PathBuf>,

    /// Prüft manuell auf Updates.
    #[arg(long, conflicts_with_all = ["run_task", "uninstall_cleanup", "crawl", "crawl_list", "load_crawl"])]
    pub check_update: bool,
    /// Installer-Hook: entfernt OS-Aufgabenregistrierungen, erhält Benutzerdaten.
    #[arg(long, hide = true, conflicts_with_all = ["run_task", "crawl", "crawl_list", "load_crawl"])]
    pub uninstall_cleanup: bool,

    // OUT-240
    /// Protokollformat.
    #[arg(long, value_parser = ["text", "json"])]
    pub log_format: Option<String>,
    // OUT-241
    /// Protokollstufe.
    #[arg(long, value_parser = ["error", "warn", "info", "debug", "trace"])]
    pub log_level: Option<String>,
    // OUT-244
    /// Diagnoseordner.
    #[arg(long, value_name = "ORDNER")]
    pub diagnostics: Option<PathBuf>,

    /// Zeigt die Hilfe; `--help export-tabs|bulk-export|save-report|export-custom-summary|set` listet die
    /// gültigen Namen der Kategorie (mit `--json` maschinenlesbar).
    #[arg(
        short = 'h',
        long,
        value_name = "THEMA",
        num_args = 0..=1,
        help_heading = "Allgemein"
    )]
    pub help: Option<Option<String>>,

    // ---- Aufgaben -----------------------------------------------------------------------------
    // OUT-209
    /// Führt eine geplante Aufgabe aus (Einstieg des OS-Planers): lädt `schedules/<ID>.ostask`,
    /// crawlt, exportiert und schreibt Laufhistorie und Lauf-Log.
    #[arg(long, value_name = "ID", help_heading = "Aufgaben")]
    pub run_task: Option<String>,

    // OUT-166
    /// [OS-Erweiterung] Trägt alle OpenSpider-Aufgaben beim Betriebssystem-Planer aus (Deinstallation);
    /// die Aufgabendateien bleiben erhalten.
    #[arg(long, help_heading = "Aufgaben")]
    pub unregister_tasks: bool,

    // OUT-207
    /// Installiert die stabile Chromium-Komponente für Headless-Rendering.
    #[arg(long, help_heading = "Konfiguration")]
    pub install_browser: bool,

    // ---- Quelle -------------------------------------------------------------------------------
    /// Crawlt eine Website ab der URL (Spider-Modus); ohne Schema wird `http://` ergänzt.
    #[arg(long, value_name = "URL", help_heading = "Quelle")]
    pub crawl: Option<String>,

    /// Crawlt eine URL-Liste: Datei (.txt, .csv, .xlsx), XML-Sitemap (URL oder Datei, auch Index); mehrfach
    /// angebbar.
    #[arg(long, value_name = "QUELLE", help_heading = "Quelle")]
    pub crawl_list: Vec<String>,

    /// Öffnet einen gespeicherten Crawl (Pfad zur `.ospider`-Datei oder Crawl-ID) für Exporte ohne
    /// erneutes Crawlen.
    #[arg(long, value_name = "DATEI|ID", help_heading = "Quelle")]
    pub load_crawl: Option<String>,

    /// Listet alle Crawls der Crawl-Verwaltung (mit `--json` als JSON-Array, `--project-name` filtert).
    #[arg(long, help_heading = "Quelle")]
    pub list_crawls: bool,

    // ---- Verwaltung (OUT-287) -----------------------------------------------------------------
    /// [OS-Erweiterung] Löscht gespeicherte Crawls; ohne `--yes` nur nach Rückfrage am Terminal.
    #[arg(
        long,
        value_name = "ID[,ID…]",
        value_delimiter = ',',
        num_args = 1,
        help_heading = "Verwaltung",
        group = "manage"
    )]
    pub delete_crawl: Vec<String>,

    /// [OS-Erweiterung] Benennt einen gespeicherten Crawl um.
    #[arg(long, num_args = 2, value_names = ["ID", "NAME"], help_heading = "Verwaltung", group = "manage")]
    pub rename_crawl: Option<Vec<String>>,

    /// [OS-Erweiterung] Ordnet gespeicherte Crawls einem anderen Projekt zu (mit `--to-project`).
    #[arg(
        long,
        value_name = "ID[,ID…]",
        value_delimiter = ',',
        num_args = 1,
        help_heading = "Verwaltung",
        group = "manage",
        requires = "to_project"
    )]
    pub move_crawl: Vec<String>,

    /// [OS-Erweiterung] Vorhandenes Zielprojekt für `--move-crawl`; `""` entfernt die Zuordnung.
    #[arg(
        long,
        value_name = "NAME",
        help_heading = "Verwaltung",
        requires = "move_crawl"
    )]
    pub to_project: Option<String>,

    /// [OS-Erweiterung] Legt ein Projekt an.
    #[arg(
        long,
        value_name = "NAME",
        help_heading = "Verwaltung",
        group = "manage"
    )]
    pub create_project: Option<String>,

    /// [OS-Erweiterung] Benennt ein Projekt um.
    #[arg(long, num_args = 2, value_names = ["ALT", "NEU"], help_heading = "Verwaltung", group = "manage")]
    pub rename_project: Option<Vec<String>>,

    /// [OS-Erweiterung] Löscht ein leeres Projekt; mit `--with-crawls` auch eines mit Crawls.
    #[arg(
        long,
        value_name = "NAME",
        help_heading = "Verwaltung",
        group = "manage"
    )]
    pub delete_project: Option<String>,

    /// [OS-Erweiterung] Löscht mit `--delete-project` auch alle Crawls des Projekts.
    #[arg(long, help_heading = "Verwaltung", requires = "delete_project")]
    pub with_crawls: bool,

    /// [OS-Erweiterung] Listet alle Projekte: Name, Anzahl der Crawls, Größe, gesperrt.
    #[arg(long, help_heading = "Verwaltung", group = "manage")]
    pub list_projects: bool,

    /// [OS-Erweiterung] Löscht ohne Rückfrage (für Skripte).
    #[arg(long, help_heading = "Verwaltung", requires = "manage")]
    pub yes: bool,

    /// [noch nicht unterstützt] Crawlt eine Google-Tabelle: `<Konto> <Tabellen-URL>`.
    #[arg(long, num_args = 0.., value_name = "KONTO URL", help_heading = "Quelle")]
    pub crawl_google_sheet: Option<Vec<String>>,

    /// Verbundenes Google-Konto für Drive und Sheets.
    #[arg(long, value_name = "KONTO", help_heading = "Quelle")]
    pub google_drive_account: Option<String>,

    // ---- Konfiguration ------------------------------------------------------------------------
    /// Gespeicherte Crawl-Konfiguration (`.osconfig` oder `.osconfig.json`; das Format erkennt der Inhalt).
    #[arg(long, value_name = "DATEI", help_heading = "Konfiguration")]
    pub config: Option<PathBuf>,

    // OUT-288
    /// [OS-Erweiterung] Wandelt ein Konfigurationsprofil um: Endet die Ausgabe auf `.json`, entsteht JSON, sonst TOML.
    /// Kein Crawl; eine vorhandene Ausgabe wird nur mit `--overwrite` ersetzt.
    #[arg(
        long,
        num_args = 2,
        value_names = ["EINGABE", "AUSGABE"],
        help_heading = "Konfiguration",
        conflicts_with_all = ["config", "run_task", "crawl", "crawl_list", "crawl_sitemap", "load_crawl", "list_crawls", "crawl_comparison"]
    )]
    pub convert_config: Option<Vec<PathBuf>>,

    /// Verschlüsseltes Authentifizierungsprofil (.osauth); Passphrase über OPENSPIDER_AUTH_PASSPHRASE.
    #[arg(long, value_name = "DATEI", help_heading = "Konfiguration")]
    pub auth_config: Option<PathBuf>,

    /// Wirkungslos: das Binary läuft immer ohne Oberfläche (Kompatibilität).
    #[arg(long, help_heading = "Konfiguration")]
    pub headless: bool,

    /// Projektname in der Crawl-Verwaltung (Standard: `Default`).
    #[arg(long, value_name = "NAME", help_heading = "Konfiguration")]
    pub project_name: Option<String>,

    /// Name des Crawls in der Crawl-Verwaltung (Standard: Host der Start-URL bzw. Name der Listendatei).
    #[arg(long, value_name = "NAME", help_heading = "Konfiguration")]
    pub task_name: Option<String>,

    // ---- Vergleich ----------------------------------------------------------------------------
    /// Vergleicht zwei gespeicherte Crawls (Current nach Crawl-Datum).
    #[arg(long, num_args = 2, value_name = "ID1 ID2", help_heading = "Vergleich")]
    pub crawl_comparison: Option<Vec<String>>,

    /// Vergleicht mit dem vorherigen erfolgreichen Crawl des Projekts.
    #[arg(long, num_args = 0..=1, value_name = "true|false", help_heading = "Vergleich")]
    pub project_crawl_comparison: Option<Option<String>>,

    /// Alias für `--project-crawl-comparison true`.
    #[arg(long, help_heading = "Vergleich")]
    pub compare_with_previous: bool,

    // ---- APIs ---------------------------------------------------------------------------------
    /// Google Analytics 4.
    #[arg(
        long,
        num_args = 4,
        value_name = "KONTO ACCOUNT PROPERTY STROM",
        help_heading = "APIs"
    )]
    pub use_google_analytics_4: Option<Vec<String>>,

    /// Google Search Console.
    #[arg(
        long,
        num_args = 2,
        value_name = "KONTO WEBSITE",
        help_heading = "APIs"
    )]
    pub use_google_search_console: Option<Vec<String>>,

    /// Universal Analytics wird nicht mehr unterstützt.
    #[arg(long, num_args = 0.., help_heading = "APIs")]
    pub use_google_analytics: Option<Vec<String>>,

    /// PageSpeed Insights.
    #[arg(long, help_heading = "APIs")]
    pub use_pagespeed: bool,

    /// Ahrefs.
    #[arg(long, help_heading = "APIs")]
    pub use_ahrefs: bool,

    /// Majestic.
    #[arg(long, help_heading = "APIs")]
    pub use_majestic: bool,

    /// Moz.
    #[arg(long, help_heading = "APIs")]
    pub use_mozscape: bool,

    /// Angeforderte Integrationen werden verpflichtend.
    #[arg(long, help_heading = "APIs")]
    pub require_apis: bool,

    // ---- Exporte ------------------------------------------------------------------------------
    /// Beschränkt Exporte auf ein gespeichertes Segment; `all` exportiert zusätzlich jedes Segment einzeln.
    #[arg(long, value_name = "NAME|all", help_heading = "Exporte")]
    pub segment: Option<String>,

    /// Tab-Exporte `"Tab:Filter,…"` (z. B. `"Internal:All,Response Codes:Client Error (4xx)"`); Kommas im
    /// Namen mit `\,` maskieren. Im Vergleich wählt ein dritter Teil den Unterfilter: `"Internal:HTML:Missing"`
    /// (Added, New, Removed, Missing).
    // OUT-151
    #[arg(long, value_name = "TAB:FILTER,…", help_heading = "Exporte")]
    pub export_tabs: Vec<String>,

    /// Bulk-Exporte `"Menü:Eintrag,…"` (z. B. `"Links:All Inlinks"`).
    #[arg(long, value_name = "MENÜ:EINTRAG,…", help_heading = "Exporte")]
    pub bulk_export: Vec<String>,

    /// Reports `"Report,…"` (z. B. `"Crawl Overview,Redirects:Redirect Chains"`).
    #[arg(long, value_name = "REPORT,…", help_heading = "Exporte")]
    pub save_report: Vec<String>,

    /// Herkunftspfad der gewählten URLs als eine Datei in Auswahlreihenfolge exportieren.
    #[arg(long, value_name = "URL[,URL…]", help_heading = "Exporte")]
    pub export_crawl_path: Vec<String>,

    /// Format der Exporte: csv (Standard), xls, xlsx oder gsheet (verbundenes Google-Konto). Nur für den Report
    /// `AI:Action Plan`: md (Standard), html, pdf (braucht Chromium) oder docx; andere Exporte bleiben dabei CSV.
    #[arg(long, value_name = "FORMAT", help_heading = "Exporte")]
    pub export_format: Option<String>,

    /// Legt den Crawl zusätzlich als `crawl.ospider` im Ausgabeordner ab.
    #[arg(long, help_heading = "Exporte")]
    pub save_crawl: bool,

    /// Ausgabeordner (Standard: aktuelles Arbeitsverzeichnis); wird bei Bedarf angelegt.
    #[arg(long, value_name = "ORDNER", help_heading = "Exporte")]
    pub output_folder: Option<PathBuf>,

    /// Ersetzt gleichnamige Dateien im Ausgabeordner (sonst muss der Ordner leer sein).
    #[arg(long, help_heading = "Exporte")]
    pub overwrite: bool,

    /// Legt im Ausgabeordner einen Unterordner `YYYY-MM-DD_HH-MM-SS` an.
    #[arg(long, help_heading = "Exporte")]
    pub timestamped_output: bool,

    /// Listet alle Namen für `--export-tabs` und `--bulk-export` (mit `--json` maschinenlesbar).
    #[arg(long, help_heading = "Exporte")]
    pub list_exports: bool,

    /// Listet alle Namen für `--save-report` (mit `--json` maschinenlesbar).
    #[arg(long, help_heading = "Exporte")]
    pub list_reports: bool,

    /// Maschinenlesbare Ausgabe für `--list-crawls`, `--list-projects`, die Verwaltungsbefehle, `--list-exports`,
    /// `--list-reports` und `--help <thema>`.
    #[arg(long, help_heading = "Exporte")]
    pub json: bool,

    /// XML-Sitemap mit den Einstellungen des Crawl-Profils erzeugen.
    #[arg(long, help_heading = "Exporte")]
    pub create_sitemap: bool,

    /// Bilder-Sitemap mit den Einstellungen des Crawl-Profils erzeugen.
    #[arg(long, help_heading = "Exporte")]
    pub create_images_sitemap: bool,

    /// [noch nicht unterstützt] Abschlussmail senden.
    #[arg(long, value_name = "ADRESSE,…", help_heading = "Exporte")]
    pub email_on_complete: Option<String>,

    /// [noch nicht unterstützt] Looker-Studio-Export.
    #[arg(long, value_name = "METRIK,…", help_heading = "Exporte")]
    pub export_custom_summary: Option<String>,

    /// Multi-Export-Vorlage (.ospreset): Name im Profilordner oder Dateipfad.
    #[arg(long, value_name = "NAME|DATEI", help_heading = "Exporte")]
    pub export_preset: Option<String>,

    /// Tabellen als Blätter einer gemeinsamen Arbeitsmappe exportieren.
    #[arg(long, help_heading = "Exporte")]
    pub single_workbook: bool,

    /// Exporte ohne Datenzeilen überspringen.
    #[arg(long, help_heading = "Exporte")]
    pub skip_empty_exports: bool,

    /// Spaltenköpfe der englischen UI oder kanonische englische Namen.
    #[arg(long, value_parser = ["ui", "canonical"], help_heading = "Exporte")]
    pub column_headers: Option<String>,

    /// Fortschrittsformat auf stderr (Alias: --json-progress).
    #[arg(long, value_parser = ["text", "json"], help_heading = "Allgemein")]
    pub progress: Option<String>,

    /// Nur Fehler auf stderr ausgeben.
    #[arg(long, help_heading = "Allgemein")]
    pub quiet: bool,

    // INTEG-019
    /// API-Basis-URLs aus der Umgebung auch im Release freigeben.
    #[arg(long, help_heading = "APIs")]
    pub allow_api_override: bool,

    // ---- OS-Erweiterungen ---------------------------------------------------------------------
    /// [OS-Erweiterung] Host-Auflösung `host=ip[:port]` bzw. `*.domain=ip[:port]` statt DNS; mehrfach
    /// angebbar.
    #[arg(long, value_name = "HOST=IP[:PORT]", help_heading = "OS-Erweiterungen")]
    pub resolve: Vec<String>,

    /// [OS-Erweiterung] Überschreibt einen Konfigurationswert (`schlüssel=wert`), wirkt nach `--config`;
    /// mehrfach angebbar. Die setzbaren Schlüssel: `--help set`.
    #[arg(long, value_name = "SCHLÜSSEL=WERT", help_heading = "OS-Erweiterungen")]
    pub set: Vec<String>,

    /// [OS-Erweiterung] Kurzform für `--set limits.max_urls=<n>`.
    #[arg(long, value_name = "N", help_heading = "OS-Erweiterungen")]
    pub max_urls: Option<String>,

    /// [OS-Erweiterung] Wartet nach „Pausieren“ aus der App höchstens so viele Stunden auf „Fortsetzen“; danach endet der
    /// Lauf wie nach Strg+C (Exit-Code 130, der Crawl bleibt pausiert). Standard: 24, 0 = unbegrenzt.
    #[arg(
        long,
        value_name = "N",
        help_heading = "OS-Erweiterungen",
        conflicts_with = "run_task"
    )]
    pub max_pause_h: Option<u32>,

    /// [OS-Erweiterung] Setzt mit `--load-crawl` einen pausierten oder unterbrochenen Crawl fort.
    #[arg(long, help_heading = "OS-Erweiterungen")]
    pub resume: bool,

    /// [OS-Erweiterung] Kurzform für `--crawl-list <Sitemap-URL>`; mehrfach angebbar.
    #[arg(long, value_name = "URL", help_heading = "OS-Erweiterungen")]
    pub crawl_sitemap: Vec<String>,

    /// [OS-Erweiterung] Verwirft den Crawl nach dem Ende (außer mit `--save-crawl`).
    #[arg(long, help_heading = "OS-Erweiterungen")]
    pub no_store: bool,

    /// [OS-Erweiterung] Schreibt höchstens einmal je Sekunde eine JSON-Fortschrittszeile nach stderr.
    #[arg(long, help_heading = "OS-Erweiterungen")]
    pub json_progress: bool,

    /// [OS-Erweiterung] Start-URL nicht erreichbar → Exit-Code 3 statt Warnung.
    #[arg(long, help_heading = "OS-Erweiterungen")]
    pub fail_on_start_error: bool,

    /// [OS-Erweiterung] Warnungen führen zu Exit-Code 4.
    #[arg(long, help_heading = "OS-Erweiterungen")]
    pub strict: bool,

    // CLOUD-015
    /// [OS-Erweiterung] Sendet den Crawl nach dem Ende an diese Website in evnxt (ID oder Domain); mit `--load-crawl`
    /// einen gespeicherten Crawl. Ein neuer Crawl speichert dafür Quelltext und Antwort-Header. Schlüssel:
    /// OPENSPIDER_EVNXT_KEY oder der Schlüsselbund.
    #[arg(long, value_name = "WEBSITE", help_heading = "OS-Erweiterungen")]
    pub send_evnxt: Option<String>,

    // CLOUD-015
    /// [OS-Erweiterung] Willigt für diesen Aufruf ein, dass `--send-evnxt` Seitendaten, Quelltext samt der Links darin,
    /// ausgewählte Antwort-Header und Teile der Konfiguration an evnxt überträgt (sonst gilt die Einwilligung aus der App).
    #[arg(long, help_heading = "OS-Erweiterungen")]
    pub evnxt_consent: bool,

    // CLOUD-015
    /// [OS-Erweiterung] Sendet mit `--send-evnxt` auch einen Crawl, der mit Anmeldung lief, dessen Start-URL eine private
    /// Adresse hat oder in dessen Quelltext ein Cookie-Wert der Website oder der Wert eines eigenen Request-Headers steht.
    #[arg(long, help_heading = "OS-Erweiterungen")]
    pub accept_publish_warning: bool,

    // OUT-275
    /// [OS-Erweiterung] Zielschutz: `block` lehnt jedes Crawl-Ziel ab, das auf Loopback, ein privates Netz oder
    /// eine andere gesperrte Adresse auflöst (Status „Blocked (private target)“, keine Verbindung); Standard
    /// `allow`. Auch über OPENSPIDER_PRIVATE_TARGETS; verlangt eine der beiden Angaben `block`, gilt `block`.
    /// Nicht zusammen mit einem Proxy.
    #[arg(
        long,
        value_name = "block|allow",
        value_parser = ["block", "allow"],
        help_heading = "OS-Erweiterungen"
    )]
    pub private_targets: Option<String>,

    // OUT-275
    /// [OS-Erweiterung] Nimmt mit `--private-targets block` einen Hostnamen aus (`host` erlaubt die Ports 80
    /// und 443, `host:port` genau diesen Port; keine IP-Adressen, keine Platzhalter); mehrfach angebbar, auch
    /// über OPENSPIDER_ALLOW_PRIVATE_HOSTS (kommagetrennt).
    #[arg(long, value_name = "HOST[:PORT]", help_heading = "OS-Erweiterungen")]
    pub allow_private_host: Vec<String>,
}

/// Namen aller langen Optionen (für Vorschläge bei Tippfehlern).
/// Überschrift der KI-Optionen in der Gesamthilfe.
pub const AI_HELP_HEADING: &str = "KI";

/// Die Befehlsbeschreibung für die Gesamthilfe. Ist der Schalter „KI“ aus, sind die KI-Optionen (Überschrift „KI“,
/// AI-022/AI-023) ausgeblendet (05 UI-004); sie bleiben registriert und werden mit einem Hinweis auf den Schalter abgelehnt.
pub fn command_for(preview: os_ai::PreviewSwitch) -> clap::Command {
    let cmd = Cli::command();
    if preview.is_on() {
        return cmd;
    }
    let ai: Vec<String> = cmd
        .get_arguments()
        .filter(|a| a.get_help_heading() == Some(AI_HELP_HEADING))
        .map(|a| a.get_id().to_string())
        .collect();
    ai.into_iter()
        .fold(cmd, |cmd, id| cmd.mut_arg(id, |a| a.hide(true)))
}

pub fn long_option_names() -> Vec<String> {
    let mut names: Vec<String> = Cli::command()
        .get_arguments()
        .filter_map(|a| a.get_long().map(|l| format!("--{l}")))
        .collect();
    names.push("--version".to_string());
    names.sort();
    names.dedup();
    names
}

impl RunArgs {
    /// Die KI-Optionen eines Laufs, die der Aufruf enthält (Namen mit `--`, ohne `--export-query`).
    pub fn ai_options(&self) -> Vec<&'static str> {
        present([
            (self.use_ai, "--use-ai"),
            (self.use_embeddings, "--use-embeddings"),
            (self.ai_tasks.is_some(), "--ai-tasks"),
            (self.ai_questions.is_some(), "--ai-questions"),
            (self.ai_consent, "--ai-consent"),
            (self.ai_sample.is_some(), "--ai-sample"),
            (self.ai_sample_seed.is_some(), "--ai-sample-seed"),
            (self.ai_sample_by_segment, "--ai-sample-by-segment"),
            (self.api_budget.is_some(), "--api-budget"),
            (self.ai_budget.is_some(), "--ai-budget"),
            (self.ai_batch.is_some(), "--ai-batch"),
            (self.ai_reuse_cache.is_some(), "--ai-reuse-cache"),
        ])
    }

    /// Die noch nicht unterstützten Optionen, die der Aufruf enthält (Namen mit `--`).
    pub fn unsupported(&self) -> Vec<&'static str> {
        present([
            (self.crawl_google_sheet.is_some(), "--crawl-google-sheet"),
            (self.email_on_complete.is_some(), "--email-on-complete"),
            (
                self.export_custom_summary.is_some(),
                "--export-custom-summary",
            ),
        ])
    }
}

fn present<const N: usize>(checks: [(bool, &'static str); N]) -> Vec<&'static str> {
    checks
        .into_iter()
        .filter(|(present, _)| *present)
        .map(|(_, name)| name)
        .collect()
}

/// Windows-Fallstrick: `--output-folder "C:\out\"` – der Backslash vor dem schließenden Anführungszeichen
/// maskiert es, und der Pfad schluckt die Folgeargumente (`C:\out" --crawl x`). Erkennt das, schneidet den
/// Pfad vor dem Anführungszeichen ab und zerlegt den Rest wieder in Argumente (OUT-190).
///
/// Liefert die korrigierten Argumente und die Namen der betroffenen Optionen (für den Hinweis).
pub fn fix_trailing_backslash_quote(args: Vec<String>) -> (Vec<String>, Vec<String>) {
    let mut fixed = Vec::with_capacity(args.len());
    let mut touched = Vec::new();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let is_path_option = matches!(
            arg.as_str(),
            "--output-folder" | "--config" | "--auth-config" | "--load-crawl"
        );
        fixed.push(arg.clone());
        if !is_path_option {
            continue;
        }
        let Some(value) = iter.next() else {
            break;
        };
        match value.split_once('"') {
            Some((path, rest)) => {
                touched.push(arg);
                fixed.push(path.to_string());
                fixed.extend(split_rest(rest));
            }
            None => fixed.push(value),
        }
    }
    (fixed, touched)
}

/// Zerlegt den verschluckten Rest einer Kommandozeile an Leerraum; Anführungszeichen umschließen Wörter.
fn split_rest(rest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    for c in rest.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    out.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        out.push(current);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    // spec: OUT-190
    #[test]
    fn trailing_backslash_before_a_quote_is_repaired() {
        // Die Shell liefert `"C:\out\" --crawl x --overwrite` als EIN Argument `C:\out" --crawl x --overwrite`.
        let args = s(&["--output-folder", "C:\\out\" --crawl x --overwrite"]);
        let (fixed, touched) = fix_trailing_backslash_quote(args);
        assert_eq!(
            fixed,
            s(&["--output-folder", "C:\\out", "--crawl", "x", "--overwrite"])
        );
        assert_eq!(touched, s(&["--output-folder"]));
    }

    // spec: OUT-190
    #[test]
    fn well_formed_paths_stay_untouched() {
        let args = s(&[
            "--output-folder",
            "C:\\Users\\Jürgen\\SEO Reports",
            "--crawl",
            "x",
        ]);
        let (fixed, touched) = fix_trailing_backslash_quote(args.clone());
        assert_eq!(fixed, args);
        assert!(touched.is_empty());
    }

    // spec: OUT-190
    #[test]
    fn quoted_words_in_the_swallowed_rest_stay_together() {
        let args = s(&[
            "--output-folder",
            "D:\\a\" --export-tabs \"Internal:All, Page Titles:All\"",
        ]);
        let (fixed, _) = fix_trailing_backslash_quote(args);
        assert_eq!(
            fixed,
            s(&[
                "--output-folder",
                "D:\\a",
                "--export-tabs",
                "Internal:All, Page Titles:All"
            ])
        );
    }

    #[test]
    fn long_option_names_contain_the_documented_flags() {
        let names = long_option_names();
        for flag in [
            "--crawl",
            "--crawl-list",
            "--load-crawl",
            "--list-crawls",
            "--config",
            "--headless",
            "--save-crawl",
            "--output-folder",
            "--overwrite",
            "--timestamped-output",
            "--project-name",
            "--task-name",
            "--export-tabs",
            "--bulk-export",
            "--save-report",
            "--export-format",
            "--resolve",
            "--set",
            "--max-urls",
            "--resume",
            "--crawl-sitemap",
            "--no-store",
            "--json-progress",
            "--fail-on-start-error",
            "--strict",
            "--run-task",
            "--unregister-tasks",
            "--private-targets",
            "--allow-private-host",
            "--send-evnxt",
            "--evnxt-consent",
            "--accept-publish-warning",
        ] {
            assert!(names.contains(&flag.to_string()), "{flag} fehlt");
        }
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    // spec: AI-022
    // spec: UI-004 [M4]
    // Seit 1.2 (08 AI-022, Nachtrag 02.12.2026) zeigt der eingeschaltete Schalter die KI-Optionen; ausgeschaltet bleiben sie
    // verborgen, aber registriert (vorher, K4-106: in beiden Stellungen verborgen).
    #[test]
    fn ai_options_follow_the_switch_in_the_help() {
        let ai = [
            "--use-ai",
            "--use-embeddings",
            "--ai-tasks",
            "--ai-questions",
            "--ai-consent",
            "--ai-sample",
            "--ai-sample-seed",
            "--ai-sample-by-segment",
            "--api-budget",
            "--ai-budget",
            "--export-query",
            "--ai-batch",
            "--ai-reuse-cache",
        ];
        for preview in [os_ai::PreviewSwitch::OFF, os_ai::PreviewSwitch::ON] {
            let help = command_for(preview).render_long_help().to_string();
            for flag in ai {
                assert_eq!(help.contains(flag), preview.is_on(), "{flag}:\n{help}");
                assert!(long_option_names().contains(&flag.to_string()), "{flag}");
            }
            assert_eq!(help.contains("KI:"), preview.is_on(), "{help}");
            assert!(!help.contains("STUB"), "{help}");
            assert!(help.contains("--crawl"));
        }
    }
}

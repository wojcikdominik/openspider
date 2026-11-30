//! Unabhängige Abnahme M4-F02b (geplante Aufgaben, Lauf im Prozess über `os_cli::run_task::run_in`): Schalter
//! „KI (Vorschau)“ aus gilt für Exporte, Zeitreihe und Benachrichtigung geplanter Läufe (05 UI-004, Nachtrag
//! 29.11.2026, K4-89); eine schon gespeicherte Aufgabe mit KI-Kennzahl bricht nicht ab (06 OUT-212 [P2]).
//!
//! Der Schalter wird – wie beim echten `--run-task` – in den App-Einstellungen des Datenordners gelesen
//! (`OPENSPIDER_HOME`); die Tests dieses Binaries laufen deshalb nacheinander. Zeitreihe gegen einen Speicher statt
//! Google-Tabelle, Mail gegen den SMTP-Mock der Testsite. Fixture: `tests/fixtures/ai/f02b-acceptance/site/`
//! (Wurzelseite über `127.0.0.1`).
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_f02b_support;
mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use acceptance_f02b_support::*;
use os_analyze::analysis::CancelToken;
use os_cli::reporter::Reporter;
use os_cli::run_task::comparison_mail::ComparisonMailHooks;
use os_cli::run_task::{run_in, RunCtx, SeriesHooks, SeriesSink, TaskHooks, TaskRun};
use os_cli::signals::Signals;
use os_export::timeseries::CellValue;
use os_fetch::MemorySecretStore;
use os_model::SystemClock;
use os_sched::history::{RunRecord, RunResult};
use os_sched::mail::{Account, AccountStore, Auth, Tls};
use os_sched::tasks::{
    CrawlSpec, CustomSummary, Execution, ExportFormat, ExportOptions, Notify, Output, Schedule,
    Source, Task, TaskStore,
};
use os_testsite::mocks::smtp::{Config, SmtpMock};

/// `OPENSPIDER_HOME` ist prozessweit: ein Test nach dem anderen.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Planner {
    home: tempfile::TempDir,
    secrets: Arc<MemorySecretStore>,
}

impl Planner {
    fn new(on: bool) -> Planner {
        let home = tempfile::tempdir().unwrap();
        let mut s = os_model::settings::AppSettings::default();
        s.network.proxy.mode = os_model::ProxyMode::None;
        s.save(home.path()).unwrap();
        set_switch(home.path(), on);
        std::env::set_var("OPENSPIDER_HOME", home.path());
        std::env::set_var("OPENSPIDER_SECRET_STORE", "memory");
        let secrets = Arc::new(MemorySecretStore::new());
        // Verbundenes Konto für die Zeitreihe (Prüfung der Aufgabe), Kennwort des Mail-Kontos (unbenutzt).
        secrets.set("api/drive", r#"{"account":"work"}"#);
        secrets.set("mail/fixture", "unused");
        Planner { home, secrets }
    }

    /// SMTP-Konto `fixture` ohne Anmeldung gegen den Mock (die Aufgabe nennt es; versendet wird über den Hook).
    fn save_account(&self, mock: &SmtpMock) {
        AccountStore::new(self.home.path())
            .save(
                &Account {
                    id: "fixture".into(),
                    label: "Mock".into(),
                    host: "localhost".into(),
                    port: mock.addr.port(),
                    tls: Tls::None,
                    username: String::new(),
                    from: "crawler@site.test".into(),
                    auth: Auth::Password,
                    allow_insecure: true,
                    client_id: None,
                },
                None,
                &MemorySecretStore::new(),
            )
            .unwrap();
    }

    fn ctx(&self) -> RunCtx {
        RunCtx {
            paths: os_store::paths::app_paths_with_home(Some(self.home.path().as_os_str())),
            clock: Arc::new(SystemClock),
            secrets: self.secrets.clone(),
            run_id: None,
            manual: true,
            log_path: None,
            export_dir: self.home.path().join("exports"),
            json_progress: false,
            heartbeat: Duration::from_millis(200),
            poll: Duration::from_millis(50),
            timeout_scale: 1.0,
        }
    }

    async fn run(&self, task: &Task, hooks: &dyn TaskHooks) -> TaskRun {
        TaskStore::in_settings(&self.ctx().paths.settings)
            .save(task.clone())
            .unwrap();
        run_in(
            &self.ctx(),
            &task.id,
            hooks,
            Signals::manual(CancelToken::new()),
            Reporter::for_task(false),
        )
        .await
    }
}

fn task(url: &str, out: &Path, items: &[(&str, &str)]) -> Task {
    Task {
        id: "f02b".into(),
        name: "F02b".into(),
        project: "Shop".into(),
        description: String::new(),
        enabled: true,
        schedule: Schedule::Daily {
            time: "03:00".into(),
            from: None,
        },
        crawl: CrawlSpec {
            source: Source::Spider { url: url.into() },
            config: None,
            auth_profile: None,
            overrides: [("threads", "1"), ("robots.retries", "0")]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        },
        execution: Execution::default(),
        apis: Vec::new(),
        output: Output::default(),
        exports: Vec::new(),
        export_options: Some(ExportOptions {
            items: items
                .iter()
                .map(|(k, n)| (k.to_string(), n.to_string()))
                .collect(),
            format: ExportFormat::Csv,
            dir: out.to_string_lossy().into_owned(),
            single_workbook: false,
            skip_empty: false,
        }),
        preset: None,
        custom_summary: None,
        notify: Notify::default(),
    }
}

fn output_folder(run: &TaskRun) -> PathBuf {
    PathBuf::from(run.record.as_ref().unwrap().output_folder.clone().unwrap())
}

type Row = (Vec<String>, Vec<CellValue>);
type Table = (Vec<String>, Vec<Row>);

#[derive(Default)]
struct MemorySheets {
    tables: Mutex<BTreeMap<String, Table>>,
}

impl SeriesSink for MemorySheets {
    fn header(&self, table: &str) -> Result<Vec<String>, String> {
        Ok(self
            .tables
            .lock()
            .unwrap()
            .get(table)
            .map(|t| t.0.clone())
            .unwrap_or_default())
    }
    fn append(&self, table: &str, header: &[String], row: &[CellValue]) -> Result<(), String> {
        let mut tables = self.tables.lock().unwrap();
        let entry = tables.entry(table.to_string()).or_default();
        entry.0 = header.to_vec();
        entry.1.push((header.to_vec(), row.to_vec()));
        Ok(())
    }
}

impl MemorySheets {
    fn last(&self, column: &str) -> Option<CellValue> {
        let tables = self.tables.lock().unwrap();
        let (_, rows) = tables.values().next()?;
        let (header, cells) = rows.last()?;
        header
            .iter()
            .position(|h| h == column)
            .and_then(|i| cells.get(i).cloned())
    }
}

// spec: UI-004 [M4]
// spec: OUT-212 [P2]
// acceptance: independent
// K4-89 „geplante Aufgaben (Exporte, Zeitreihe)“: Schalter aus → die Zeitreihe misst keinen KI-Tab; eine schon
// gespeicherte Aufgabe mit der KI-Kennzahl `AI Search:All` bricht nicht ab: leere Zelle, Hinweis
// `metric 'AI Search:All' is no longer populated`, Laufhistorie „Completed with warnings“ (OUT-212 [P2]); der
// geplante Export „Crawl Overview“ nennt keinen KI-Tab. Schalter an → Zahl in der Zelle, „AI Search“ im Export.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn time_series_and_task_exports_follow_the_switch() {
    let _g = SERIAL.lock().await;
    let site = common::site("ai/f02b-acceptance/site").await;
    for on in [false, true] {
        let planner = Planner::new(on);
        let out = planner.home.path().join("out");
        let mut t = task(
            &format!("{}/", site.base_url()),
            &out,
            &[("report", "Crawl Overview")],
        );
        t.custom_summary = Some(CustomSummary {
            account: "work".into(),
            target: "F02b".into(),
            metrics: vec!["Internal:HTML".into(), "AI Search:All".into()],
        });
        let sheets = Arc::new(MemorySheets::default());
        let hooks = SeriesHooks {
            sink: sheets.clone(),
        };
        let run = planner.run(&t, &hooks).await;
        let record = run
            .record
            .clone()
            .unwrap_or_else(|| panic!("Lauf ohne Historie: {}", run.summary));
        assert!(
            matches!(
                record.result,
                RunResult::Completed | RunResult::CompletedWithWarnings
            ),
            "Schalter {on}: Lauf bricht nicht ab: {record:?}"
        );
        assert!(
            matches!(sheets.last("Internal:HTML"), Some(CellValue::Number(n)) if n > 0.0),
            "Schalter {on}: Internal:HTML gemessen"
        );
        let overview = std::fs::read_to_string(
            find_file(&output_folder(&run), "crawl_overview.csv").expect("crawl_overview.csv"),
        )
        .unwrap();
        let warned = record
            .warnings
            .iter()
            .any(|w| w == "metric 'AI Search:All' is no longer populated");
        if on {
            assert!(
                matches!(sheets.last("AI Search:All"), Some(CellValue::Number(n)) if n > 0.0),
                "Schalter an: KI-Kennzahl gemessen: {:?}",
                sheets.last("AI Search:All")
            );
            assert!(!warned, "Schalter an: kein Hinweis {:?}", record.warnings);
            assert!(
                overview.contains("AI Search"),
                "Schalter an: „AI Search“ im geplanten Export"
            );
        } else {
            assert!(
                matches!(sheets.last("AI Search:All"), Some(CellValue::Empty)),
                "Schalter aus: KI-Kennzahl leer (OUT-212 [P2]), ist {:?}",
                sheets.last("AI Search:All")
            );
            assert!(
                warned,
                "Schalter aus: Hinweis nach OUT-212 [P2]: {:?}",
                record.warnings
            );
            assert_eq!(
                record.result,
                RunResult::CompletedWithWarnings,
                "Schalter aus: „Completed with warnings“"
            );
            assert_no_ai("geplanter Export „Crawl Overview“, Schalter aus", &overview);
        }
    }
}

/// Stellt vor der Benachrichtigung den Schalter um (maßgeblich ist der Stand zum Zeitpunkt der Ausgabe) und gibt
/// dann an die Abschlussmail mit Auto-Vergleich weiter; alles andere wie die Standardumsetzung.
struct SwitchBeforeMail {
    inner: ComparisonMailHooks,
    home: PathBuf,
    on_at_mail: bool,
}

impl TaskHooks for SwitchBeforeMail {
    fn notify(&self, task: &Task, record: &RunRecord) -> Result<(), String> {
        set_switch(&self.home, self.on_at_mail);
        self.inner.notify(task, record)
    }
}

fn unfolded(data: &str) -> String {
    data.replace("=\r\n", "").replace("=\n", "")
}

fn add_page(site_dir: &Path, n: usize) {
    std::fs::write(
        site_dir.join(format!("neu{n}.html")),
        format!("<!doctype html><html><head><title>Neu {n}</title></head><body><h1>Neu {n}</h1></body></html>"),
    )
    .unwrap();
    let index = std::fs::read_to_string(site_dir.join("index.html")).unwrap();
    std::fs::write(
        site_dir.join("index.html"),
        index.replace(
            "</body>",
            &format!("<a href=\"/neu{n}.html\">Neu {n}</a></body>"),
        ),
    )
    .unwrap();
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), &target).unwrap();
        }
    }
}

// spec: UI-004 [M4]
// acceptance: independent
// K4-89 „geplante Aufgaben (Benachrichtigung)“: Abschlussmail mit Auto-Vergleich (Änderungstabelle, OUT-152). Der
// Crawl läuft bei Schalter an mit KI im Profil (`ai.enabled`); maßgeblich ist der Schalter zum Zeitpunkt der Ausgabe:
// an → die Mail nennt „AI Search“; aus → keine Zeile eines KI-Tabs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn completion_mail_with_auto_compare_follows_the_switch_at_send_time() {
    let _g = SERIAL.lock().await;
    let site_dir = tempfile::tempdir().unwrap();
    copy_dir(
        &repo_file("tests/fixtures/ai/f02b-acceptance/site"),
        site_dir.path(),
    );
    let site = os_testsite::TestSite::start_dir(site_dir.path(), 0)
        .await
        .unwrap();
    let mock = SmtpMock::start(Config {
        username: String::new(),
        ..Config::default()
    })
    .await
    .unwrap();
    let planner = Planner::new(true);
    planner.save_account(&mock);
    let mut profile = os_model::CrawlConfig::default();
    profile.ai.enabled = true;
    profile.save_default(&planner.ctx().paths.settings).unwrap();
    let out = planner.home.path().join("out");
    let mut t = task(&format!("{}/", site.base_url()), &out, &[]);
    t.execution.auto_compare = true;
    t.notify = Notify {
        on_success: true,
        on_failure: true,
        account: Some("fixture".into()),
        to: vec!["recipient@site.test".into()],
    };
    let hooks = |on_at_mail: bool| SwitchBeforeMail {
        inner: ComparisonMailHooks {
            crawls: planner.ctx().paths.crawls,
            sender: Arc::new(
                os_sched::mail::completion::SmtpCompletionSender::loopback(
                    mock.addr.port(),
                    "sender@site.test",
                )
                .unwrap(),
            ),
        },
        home: planner.home.path().to_path_buf(),
        on_at_mail,
    };
    // Lauf 1: Basis des Vergleichs.
    let run = planner.run(&t, &hooks(true)).await;
    assert!(
        run.record.as_ref().is_some_and(|r| r.crawl_id.is_some()),
        "Lauf 1 mit Crawl: {} {:?}",
        run.summary,
        run.record
    );
    let crawl = os_store::registry::list_crawls(&planner.ctx().paths.crawls)
        .unwrap()
        .into_iter()
        .next()
        .expect("Crawl in der Verwaltung");
    let cfg = os_store::CrawlFile::open(&crawl.path, os_store::OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    assert!(
        cfg.ai.enabled,
        "Vorbedingung: KI im Profil des Crawls aktiv"
    );

    // Lauf 2: eine Seite mehr, Schalter an bis zur Mail.
    add_page(site_dir.path(), 1);
    set_switch(planner.home.path(), true);
    let run = planner.run(&t, &hooks(true)).await;
    assert!(run.record.is_some(), "{} {:?}", run.summary, run.record);
    // Lauf 3: noch eine Seite, Crawl bei Schalter an, Mail bei Schalter aus.
    add_page(site_dir.path(), 2);
    set_switch(planner.home.path(), true);
    let run = planner.run(&t, &hooks(false)).await;
    assert!(run.record.is_some(), "{} {:?}", run.summary, run.record);

    let messages = mock.messages();
    assert!(
        messages.len() >= 2,
        "Abschlussmails der Läufe 2 und 3: {}",
        messages.len()
    );
    let on = unfolded(&messages[messages.len() - 2].data);
    assert!(
        on.contains("AI Search"),
        "Mail bei Schalter an nennt „AI Search“:\n{on}"
    );
    let off = unfolded(&messages[messages.len() - 1].data);
    assert_no_ai("Abschlussmail mit Auto-Vergleich, Schalter aus", &off);
}

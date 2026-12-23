//! Unabhängige Abnahme EV-06, App-Kern und Aufgaben: Anlegen und Prüfen, „Senden ausstehend“ aus einem geplanten Lauf,
//! „Erneut senden“, Aufgaben mit eigener Einwilligung (12-evnxt.md CLOUD-012, CLOUD-013, CLOUD-015, CLOUD-017).
//!
//! Der geplante Lauf ist der echte Lauf der Kommandozeile im Prozess (`os_cli::run_task::run_in`) mit simulierter Zeit.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_ev06_support;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use acceptance_ev06_support::*;
use os_app::commands::tasks::TasksState;
use os_cli::evnxt::{with_overrides, Overrides};
use os_cli::reporter::Reporter;
use os_cli::run_task::{run_in, RunCtx, TaskHooks, TaskRun};
use os_cli::signals::Signals;
use os_integrations::evnxt::{Environment, FlowClock};
use os_model::{CancelToken, Clock, SystemClock, Timestamp};
use os_sched::planner::{self, Backend};
use os_sched::tasks::model::EvnxtConsent;
use os_sched::tasks::TaskStore;
use os_testsite::mocks::evnxt::*;
use serde_json::{json, Value};

/// `OPENSPIDER_HOME` ist prozessweit: ein Test nach dem anderen.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Zeit, die beim Warten springt: zehn Minuten vergehen in Millisekunden.
#[derive(Default)]
struct Jumping(AtomicU64);
impl Clock for Jumping {
    fn now(&self) -> Timestamp {
        Timestamp::from_unix_millis(1_796_126_400_000 + self.0.load(Ordering::SeqCst) as i64)
    }
    fn monotonic(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::SeqCst))
    }
}
impl FlowClock for Jumping {
    fn sleep(&self, d: Duration) -> futures_util::future::BoxFuture<'static, ()> {
        self.0.fetch_add(d.as_millis() as u64, Ordering::SeqCst);
        Box::pin(tokio::time::sleep(Duration::from_millis(1)))
    }
}

struct NoHooks;
impl TaskHooks for NoHooks {}

async fn run(home: &Home, base: String, id: &str) -> TaskRun {
    std::env::set_var("OPENSPIDER_HOME", home.path());
    std::env::set_var("OPENSPIDER_SECRET_STORE", "memory");
    std::env::remove_var("OPENSPIDER_EVNXT_KEY");
    let ctx = RunCtx {
        paths: os_store::paths::app_paths_with_home(Some(home.path().as_os_str())),
        clock: Arc::new(SystemClock),
        secrets: home.secrets.clone(),
        run_id: None,
        manual: false,
        log_path: None,
        export_dir: home.path().join("exports"),
        json_progress: false,
        heartbeat: Duration::from_millis(200),
        poll: Duration::from_millis(50),
        timeout_scale: 1.0,
    };
    let overrides = Overrides {
        environment: Environment {
            clock: Arc::new(Jumping::default()),
            ..Environment::default()
        },
        base,
    };
    with_overrides(
        overrides,
        Box::pin(run_in(
            &ctx,
            id,
            &NoHooks,
            Signals::manual(CancelToken::new()),
            Reporter::for_task(false),
        )),
    )
    .await
}

fn definition(website: &str, accept: bool) -> Value {
    json!({
        "id": null, "name": "Nachtlauf", "project": null, "enabled": true,
        "schedule": {"kind": "daily", "time": "03:00"},
        "crawl": {"source": {"kind": "spider", "url": START}, "profile": null, "authProfile": null, "overrides": {}},
        "execution": {"headless": true, "runIfMissed": true, "autoCompare": false},
        "apis": [], "exports": [],
        "notify": {"onSuccess": false, "onFailure": false, "account": null, "to": []},
        "exportOptions": null, "exportPreset": null, "customSummary": null,
        "evnxt": {"website": website, "acceptPublishWarning": accept}
    })
}

struct Setup {
    site: os_testsite::TestSite,
    service: Service,
    home: Home,
    ui: Ui,
}
async fn setup() -> Setup {
    let (site, service, home) = (site().await, Service::start().await, Home::new());
    home.save_default(&config(&site, false));
    let ui = home.start(&service);
    ui.app.ext::<TasksState>().set_planner(planner::dry_run(
        Backend::Launchd,
        &home.path().join("planner"),
    ));
    ui.connect(KEY_GOOD).await;
    ui.agree().await;
    Setup {
        site,
        service,
        home,
        ui,
    }
}

impl Setup {
    async fn save(&self, def: Value) -> String {
        let info = self.ui.call("tasks.save", json!({ "task": def })).await;
        info["id"].as_str().unwrap().to_string()
    }
}

// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_is_checked_when_it_is_created() {
    let _s = SERIAL.lock().await;
    let s = setup().await;
    let issues = |def: Value| s.ui.call("tasks.validate", json!({ "task": def }));
    assert_eq!(issues(definition("example.org", false)).await, json!([]));

    let named = |v: &Value| v.to_string();
    let v = issues(definition(" ", false)).await;
    assert!(named(&v).contains("evnxt-website-missing"), "{v}");

    let mut list = definition("example.org", false);
    list["crawl"]["source"] = json!({"kind": "list", "path": "liste.txt"});
    let v = issues(list).await;
    assert!(named(&v).contains("evnxt-list-mode"), "{v}");
    for key in ["extraction.store_html", "extraction.http_headers"] {
        let mut off = definition("example.org", false);
        off["crawl"]["overrides"] = json!({ key: false });
        let v = issues(off).await;
        assert!(named(&v).contains("evnxt-source-off"), "{key}: {v}");
    }
    assert_eq!(s.service.writes(), 0);
}

// spec: CLOUD-015
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_task_shows_both_of_its_own_confirmations() {
    let _s = SERIAL.lock().await;
    let s = setup().await;
    let id = s.save(definition(SITE_EXAMPLE, true)).await;
    // Einwilligung der Aufgabe selbst, für einen Rechner ohne App.
    let store = TaskStore::in_settings(s.home.path());
    let mut task = store.get(&id).unwrap();
    task.output.evnxt.as_mut().unwrap().consent = Some(EvnxtConsent {
        account_id: ACCOUNT_GOOD.into(),
        content_version: os_integrations::evnxt::consent::CONTENT_VERSION,
    });
    store.save(task).unwrap();

    let def = s.ui.call("tasks.get", json!({ "id": id })).await;
    assert_eq!(def["evnxt"]["acceptPublishWarning"], true);
    // „Eine geplante Aufgabe speichert beide Angaben sichtbar in der Aufgabe.“
    assert!(
        def["evnxt"].to_string().to_lowercase().contains("consent"),
        "die eigene Einwilligung der Aufgabe ist nicht sichtbar: {}",
        def["evnxt"]
    );
}

// spec: CLOUD-015
// spec: CLOUD-017
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn saving_in_the_dialog_keeps_the_consent_of_the_task_and_withdrawing_names_it() {
    let _s = SERIAL.lock().await;
    let s = setup().await;
    let id = s.save(definition(SITE_EXAMPLE, true)).await;
    let store = TaskStore::in_settings(s.home.path());
    let mut task = store.get(&id).unwrap();
    task.output.evnxt.as_mut().unwrap().consent = Some(EvnxtConsent {
        account_id: ACCOUNT_GOOD.into(),
        content_version: os_integrations::evnxt::consent::CONTENT_VERSION,
    });
    store.save(task).unwrap();
    let mut def = s.ui.call("tasks.get", json!({ "id": id })).await;
    def["name"] = json!("Nachtlauf neu");
    s.save(def).await;
    assert!(store
        .get(&id)
        .unwrap()
        .output
        .evnxt
        .unwrap()
        .consent
        .is_some());
    let c = s.ui.call("evnxt.consentStatus", Value::Null).await;
    assert_eq!(c["ownConsentTasks"], json!(["Nachtlauf neu"]));
    // Das Zurücknehmen in der App wirkt nicht auf diese Aufgabe.
    s.ui.call("evnxt.consentWithdraw", Value::Null).await;
    let run = run(&s.home, s.service.server.base_url("evnxt"), &id).await;
    assert_eq!(run.exit.code(), 0, "{}", run.summary);
    assert_eq!(s.service.mock.uploads().len(), 1);
}

// spec: CLOUD-015
// spec: CLOUD-013
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_scheduled_run_sends_and_the_app_shows_it() {
    let _s = SERIAL.lock().await;
    let s = setup().await;
    let id = s.save(definition("example.org", false)).await;
    let run = run(&s.home, s.service.server.base_url("evnxt"), &id).await;
    assert_eq!(run.exit.code(), 0, "{}", run.summary);
    let rows =
        s.ui.call("tasks.history", json!({"id": id, "offset": 0, "limit": 10}))
            .await;
    assert_eq!(rows[0]["evnxt"]["state"], "sent", "{rows}");
    assert_eq!(rows[0]["evnxt"]["website"], SITE_EXAMPLE);
    assert!(rows[0]["evnxt"]["error"].is_null());
    assert!(!rows.to_string().contains(KEY_GOOD));
    let crawl = rows[0]["crawlId"].as_str().unwrap();
    s.ui.upload_until(crawl, SITE_EXAMPLE, "transferred").await;
    // Quelltext und Header sind gespeichert, obwohl das Profil beide aus hat.
    let file = files(&s.home.crawls())
        .into_iter()
        .find(|p| p.extension().is_some_and(|e| e == "ospider"))
        .unwrap();
    assert_eq!(manifest(&file, "html_stored").as_deref(), Some("1"));
    assert_eq!(
        manifest(&file, "response_headers_stored").as_deref(),
        Some("1")
    );
    assert!(!os_model::CrawlConfig::load_default(s.home.path())
        .map(|l| l.config.extraction.store_html)
        .unwrap_or(true));
}

// spec: CLOUD-015
// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_send_is_pending_in_the_app_and_can_be_sent_again_or_discarded() {
    let _s = SERIAL.lock().await;
    let s = setup().await;
    let id = s.save(definition("example.org", false)).await;
    let mut crawls = Vec::new();
    for _ in 0..2 {
        // Port 9: niemand hört zu.
        let run = run(&s.home, "http://127.0.0.1:9/evnxt".into(), &id).await;
        assert_eq!(run.exit.code(), 0, "wie ohne Senden: {}", run.summary);
        let record = run.record.unwrap();
        let sent = record.evnxt.unwrap();
        assert!(sent.error.is_some(), "{sent:?}");
        crawls.push(record.crawl_id.unwrap());
    }
    for crawl in &crawls {
        let all = s.ui.uploads(crawl).await;
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(all[0]["standing"], "pending");
        assert!(all[0]["pending"]["errorCode"].is_string());
        assert_eq!(all[0]["canDiscard"], true, "{all:?}");
    }
    assert_eq!(s.service.writes(), 0);
    s.ui.call(
        "evnxt.send",
        Ui::send_args(&crawls[0], ACCOUNT_GOOD, SITE_EXAMPLE),
    )
    .await;
    assert_eq!(s.ui.send_ended(&crawls[0]).await["state"], "sent");
    let all = s.ui.uploads(&crawls[0]).await;
    assert_eq!(all.len(), 1, "der Vermerk ist weg: {all:?}");
    assert!(all[0]["pending"].is_null(), "{all:?}");

    let website = s.ui.uploads(&crawls[1]).await[0]["websiteId"].clone();
    s.ui.call(
        "evnxt.discard",
        json!({"crawlId": crawls[1], "websiteId": website}),
    )
    .await;
    assert!(s.ui.uploads(&crawls[1]).await.is_empty());
    assert!(s.site.total_requests() > 0);
}

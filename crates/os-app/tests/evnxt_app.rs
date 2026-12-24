//! EV-04: evnxt in der App über die Befehle (12-evnxt.md), nur gegen den evnxt-Mock und mit Geheimnissen im Arbeitsspeicher.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "../../os-integrations/tests/evnxt_flow_support/mod.rs"]
mod flow;
#[path = "session_common.rs"]
mod session;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow::{Crawl, Setup};
use os_app::dto::{CmdError, QuitDecision};
use os_app::evnxt::TestService;
use os_app::runtime::hooks::DesktopActions;
use os_app::{App, AppConfig, CallCtx, ErrorCode};
use os_fetch::{MemorySecretStore, SecretStore};
use os_integrations::evnxt::Environment;
use os_testsite::mocks::evnxt::{self as mock, Endpoint, Scenario};
use serde_json::{json, Value};

#[derive(Default)]
struct Browser(Mutex<Vec<String>>);
impl DesktopActions for Browser {
    fn open_urls(&self, urls: &[String]) -> Result<(), CmdError> {
        self.0.lock().unwrap().extend_from_slice(urls);
        Ok(())
    }
    fn write_clipboard(&self, _: &str) -> Result<(), CmdError> {
        Ok(())
    }
    fn reveal_paths(&self, _: &[PathBuf]) -> Result<(), CmdError> {
        Ok(())
    }
}

struct Fixture {
    setup: Setup,
    secrets: Arc<MemorySecretStore>,
    home: PathBuf,
    app: App,
}

impl Fixture {
    async fn new() -> Self {
        let setup = Setup::new().await;
        let home = setup.dir.path().join("app");
        let secrets = Arc::new(MemorySecretStore::new());
        let app = start(&setup, &home, &secrets, &setup.server.base_url("evnxt"));
        std::fs::create_dir_all(&app.config().paths.crawls).unwrap();
        Self {
            setup,
            secrets,
            home,
            app,
        }
    }

    async fn connected() -> Self {
        let f = Self::new().await;
        f.connect(mock::KEY_GOOD).await.unwrap();
        f.consent().await;
        f
    }

    /// Beendet die App und startet sie auf denselben Daten neu.
    fn restart(&mut self) {
        self.app = start(
            &self.setup,
            &self.home,
            &self.secrets,
            &self.setup.server.base_url("evnxt"),
        );
    }

    async fn call(&self, name: &str, args: Value) -> Result<Value, CmdError> {
        self.app
            .dispatch(CallCtx::for_window("main"), name, args)
            .await
    }

    async fn ok(&self, name: &str, args: Value) -> Value {
        self.call(name, args)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }

    async fn connect(&self, key: &str) -> Result<Value, CmdError> {
        self.call("evnxt.connect", json!({ "key": key })).await
    }

    async fn consent(&self) {
        let status = self.ok("evnxt.consentStatus", Value::Null).await;
        self.ok(
            "evnxt.consentGrant",
            json!({"accountId": status["accountId"], "contentVersion": status["contentVersion"]}),
        )
        .await;
    }

    fn crawl(&self, seed: u64) -> Crawl {
        Crawl::new(
            &self.app.config().paths.crawls,
            seed,
            "https://example.org/",
        )
    }

    fn order(&self, crawl: &Crawl) -> Value {
        json!({"crawlId": crawl.id.to_string(), "accountId": flow::GOOD, "websiteId": mock::SITE_EXAMPLE, "confirmed": []})
    }

    async fn send(&self, crawl: &Crawl) -> Value {
        self.ok("evnxt.send", self.order(crawl)).await;
        self.ended(crawl).await
    }

    fn target(&self, crawl: &Crawl) -> Value {
        json!({"crawlId": crawl.id.to_string(), "websiteId": mock::SITE_EXAMPLE})
    }

    async fn sending(&self, crawl: &Crawl) -> Value {
        let id = crawl.id.to_string();
        self.ok("evnxt.sends", Value::Null)
            .await
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["crawlId"] == id.as_str())
            .cloned()
            .unwrap_or(Value::Null)
    }

    async fn when(&self, crawl: &Crawl, ready: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..3000 {
            let state = self.sending(crawl).await;
            if ready(&state) {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("Zustand nicht erreicht: {}", self.sending(crawl).await);
    }

    async fn ended(&self, crawl: &Crawl) -> Value {
        self.when(crawl, |s| s["state"] != "running").await
    }

    async fn upload(&self, crawl: &Crawl) -> Value {
        let id = crawl.id.to_string();
        self.ok("evnxt.uploads", Value::Null)
            .await
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["crawlId"] == id.as_str())
            .cloned()
            .unwrap_or(Value::Null)
    }

    async fn standing(&self, crawl: &Crawl, wanted: &str) -> Value {
        for _ in 0..3000 {
            let upload = self.upload(crawl).await;
            if upload["standing"] == wanted {
                return upload;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{wanted} nicht erreicht: {}", self.upload(crawl).await);
    }

    fn requests(&self) -> usize {
        self.setup.mock.requests().len()
    }

    /// Zwischendateien des Ablaufs.
    fn temp(&self) -> Vec<String> {
        let dir = self.app.config().paths.crawls.join(".evnxt").join("tmp");
        std::fs::read_dir(dir)
            .map(|d| {
                d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn assert_key_nowhere(&self, key: &str) {
        fn walk(dir: &Path, key: &[u8]) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, key);
                } else if let Ok(bytes) = std::fs::read(&path) {
                    assert!(
                        !bytes.windows(key.len()).any(|w| w == key),
                        "Schlüssel in {}",
                        path.display()
                    );
                }
            }
        }
        walk(&self.home, key.as_bytes());
    }
}

fn start(setup: &Setup, home: &Path, secrets: &Arc<MemorySecretStore>, base: &str) -> App {
    let environment = Environment {
        clock: setup.clock.clone(),
        free_space: Arc::new(|_: &Path| Ok(u64::MAX)),
        ..Environment::default()
    };
    let config = AppConfig::new(home)
        .with_clock(setup.clock.clone())
        .with_secrets(secrets.clone())
        .with_evnxt_test_service(TestService {
            base: base.into(),
            environment: Some(environment),
        });
    App::new(config).unwrap()
}

/// Ein Cookie der Website, dessen Wert im Quelltext steht: Der Vorgang hält mit einer Rückfrage an.
fn with_cookie_in_source(crawl: &Crawl) {
    let value = "a1b2c3d4e5f6a7b8c9d0";
    crawl.set_html(&format!(
        "<html><body>{value}{}</body></html>",
        flow::noise(9)
    ));
    crawl.edit(&format!(
        "INSERT INTO cookies (url_id, position, origin, name, value, secure, http_only, raw)
         VALUES (1, 0, 'http', 'sid', '{value}', 0, 0, 'sid={value}')"
    ));
}

// spec: CLOUD-001
// spec: CLOUD-003
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connecting_sends_one_request_and_shows_account_rights_and_quota() {
    let f = Fixture::new().await;
    let status = f.connect(mock::KEY_GOOD).await.unwrap();
    assert_eq!(f.requests(), 1);
    assert_eq!(status["state"], "connected");
    assert_eq!(status["account"]["name"], "Muster GmbH");
    assert_eq!(status["account"]["canSend"], true);
    assert_eq!(status["sessionOnly"], false);
    let quota = &status["websites"][0]["quota"];
    assert_eq!((&quota["used"], &quota["limit"]), (&json!(3), &json!(100)));
    assert_eq!(quota["unit"], "uploads_per_month");
    assert_eq!(quota["renewsAt"], "2026-12-31T23:00:00.000Z");
    assert!(!status.to_string().contains(mock::KEY_GOOD));
    // Ohne Angabe des Dienstes: keine Angabe statt 0.
    let status = f.connect(mock::KEY_OHNE_ANGABE).await.unwrap();
    assert_eq!(status["websites"][0]["quota"], Value::Null);
}

// spec: CLOUD-001
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_account_without_a_name_shows_its_id() {
    let f = Fixture::new().await;
    f.setup
        .mock
        .edit_account(flow::GOOD, |a| a.name = String::new());
    let status = f.connect(mock::KEY_GOOD).await.unwrap();
    assert_eq!(status["account"]["name"], mock::ACCOUNT_GOOD);
}

// spec: CLOUD-010
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missing_upload_limit_is_no_number_in_the_preview() {
    let f = Fixture::connected().await;
    let crawl = f.crawl(1);
    let id = json!({"crawlId": crawl.id.to_string()});
    let preview = f.ok("evnxt.prepare", id.clone()).await;
    assert_eq!(preview["maxBytes"], 100_000_000);
    // So liest der Client eine Grenze, die der Dienst nicht meldet.
    f.setup
        .mock
        .set_limits(os_model::evnxt::UploadLimits::UNREPORTED, flow::PART);
    let preview = f.ok("evnxt.prepare", id).await;
    assert_eq!(preview["maxBytes"], Value::Null);
}

// spec: CLOUD-010
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_preview_tells_crawled_from_found_addresses() {
    let f = Fixture::connected().await;
    let crawl = f.crawl(1);
    crawl.edit(
        "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length)
         VALUES (2, 'https://example.org/b', 'https://example.org/b', 'https://example.org', 1, 'discovered', 'link', 0, 21),
                (3, 'https://example.org/c', 'https://example.org/c', 'https://example.org', 1, 'discovered', 'link', 0, 21)",
    );
    let id = json!({"crawlId": crawl.id.to_string()});
    let preview = f.ok("evnxt.prepare", id).await;
    assert_eq!(
        (&preview["urlsCrawled"], &preview["urls"]),
        (&json!(1), &json!(3))
    );
}

// spec: CLOUD-001
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rejected_key_is_not_stored_and_the_error_never_shows_it() {
    let f = Fixture::new().await;
    let error = f.connect(mock::KEY_BAD).await.unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-unauthenticated");
    assert_eq!(error.args["status"], 401);
    let status = f.ok("evnxt.status", Value::Null).await;
    assert_eq!(status["state"], "error");
    assert_eq!(status["account"], Value::Null);
    assert_eq!(f.secrets.get("evnxt"), None);

    f.setup.mock.set_scenario(Scenario::EchoKey);
    let error = f.connect(mock::KEY_GOOD).await.unwrap_err();
    assert!(!format!("{error:?}").contains(mock::KEY_GOOD), "{error:?}");
    let error = f
        .call(
            "evnxt.connect",
            json!({"key": 5, "remember": mock::KEY_GOOD}),
        )
        .await
        .unwrap_err();
    assert!(!format!("{error:?}").contains(mock::KEY_GOOD));
    f.assert_key_nowhere(mock::KEY_GOOD);
}

// spec: CLOUD-002
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_connection_nothing_is_requested_and_nothing_is_created() {
    let f = Fixture::new().await;
    let crawl = f.crawl(1);
    for name in [
        "evnxt.status",
        "evnxt.uploads",
        "evnxt.sends",
        "evnxt.consentStatus",
    ] {
        f.ok(name, Value::Null).await;
    }
    f.ok("crawls.list", json!({"show": "all"})).await;
    f.ok(
        "crawl.open",
        json!({"kind": "id", "crawlId": crawl.id.to_string()}),
    )
    .await;
    let error = f.call("evnxt.send", f.order(&crawl)).await.unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-not-connected");
    let preview = f
        .ok("evnxt.prepare", json!({"crawlId": crawl.id.to_string()}))
        .await;
    assert_eq!(preview["account"], Value::Null);
    assert_eq!(
        preview["accountError"]["messageKey"],
        "err-evnxt-not-connected"
    );
    f.ok("mcp.start", json!({"port": 0})).await;
    f.ok("mcp.stop", Value::Null).await;
    assert!(matches!(f.app.request_quit().await, QuitDecision::Quit));
    assert_eq!(f.requests(), 0);
    assert!(!f.app.config().paths.crawls.join(".evnxt").exists());
}

// spec: CLOUD-002
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreachable_service_shows_an_error_only_after_an_action() {
    let mut f = Fixture::connected().await;
    let before = f.requests();
    f.app = start(&f.setup, &f.home, &f.secrets, "http://127.0.0.1:9/evnxt");
    let status = loop {
        let status = f.ok("evnxt.status", Value::Null).await;
        if status["state"] != "disconnected" {
            break status;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert_eq!(status["state"], "connected");
    assert_eq!(status["account"]["name"], "Muster GmbH");
    assert_eq!(status["websites"], Value::Null, "nicht gespeichert");
    let error = f.call("evnxt.refresh", Value::Null).await.unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-connection-failed");
    let status = f.ok("evnxt.status", Value::Null).await;
    assert_eq!(status["state"], "error");
    assert_eq!(status["account"]["name"], "Muster GmbH", "bleibt verbunden");
    assert_eq!(f.requests(), before);
}

// spec: CLOUD-001
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_read_only_key_cannot_send() {
    let f = Fixture::new().await;
    f.connect(mock::KEY_READONLY).await.unwrap();
    f.consent().await;
    let crawl = f.crawl(1);
    let mut order = f.order(&crawl);
    order["accountId"] = json!(mock::ACCOUNT_READONLY);
    let error = f.call("evnxt.send", order).await.unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-insufficient-scope");
    assert_eq!(f.requests(), 1);
    assert!(f.temp().is_empty());
}

// spec: CLOUD-010
// spec: CLOUD-013
// spec: CLOUD-014
// spec: CLOUD-017
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crawl_is_sent_after_consent_and_its_report_opens_in_the_browser() {
    let f = Fixture::new().await;
    let browser = Arc::new(Browser::default());
    f.app.set_desktop_actions(browser.clone());
    f.connect(mock::KEY_GOOD).await.unwrap();
    let crawl = f.crawl(1);
    let before = crawl.bytes();
    let overview = f.ok("evnxt.consentStatus", Value::Null).await;
    assert_eq!(overview["granted"], false);
    assert_eq!(overview["dataKinds"].as_array().unwrap().len(), 9);
    let id = json!({"crawlId": crawl.id.to_string()});
    let preview = f.ok("evnxt.prepare", id.clone()).await;
    assert_eq!(preview["notSendable"], Value::Null);
    assert_eq!(preview["preselected"], mock::SITE_EXAMPLE);
    assert_eq!(preview["websites"].as_array().unwrap().len(), 1);
    assert_eq!(preview["consentGranted"], false);
    let error = f.call("evnxt.send", f.order(&crawl)).await.unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-consent-missing");
    assert_eq!(f.setup.writes(), 0);

    f.consent().await;
    let end = f.send(&crawl).await;
    assert_eq!(end["state"], "sent", "{end}");
    let uploads = f.setup.mock.uploads();
    assert_eq!(uploads.len(), 1);
    assert_eq!(crawl.bytes(), before);
    assert!(f.temp().is_empty());
    // Nach dem Upload ist das Kontingent neu geholt.
    for _ in 0..500 {
        let status = f.ok("evnxt.status", Value::Null).await;
        if status["websites"][0]["quota"]["used"] == 4 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let status = f.ok("evnxt.status", Value::Null).await;
    assert_eq!(status["websites"][0]["quota"]["used"], 4);

    let upload_id = uploads[0].id.clone();
    f.setup
        .mock
        .set_report_url(&upload_id, "https://127.0.0.1/audits/1");
    f.setup.mock.set_state(&upload_id, "ready");
    let upload = f.standing(&crawl, "ready").await;
    assert_eq!(upload["hasReport"], true);
    assert_eq!(upload["pending"], Value::Null);
    f.ok("evnxt.openReport", f.target(&crawl)).await;
    assert_eq!(*browser.0.lock().unwrap(), ["https://127.0.0.1/audits/1"]);

    // Unverändert erneut gesendet: Verweis, nichts übertragen.
    let bytes = f.setup.mock.crawl_bytes();
    assert_eq!(f.send(&crawl).await["state"], "alreadyThere");
    assert_eq!(f.setup.mock.crawl_bytes(), bytes);
    f.assert_key_nowhere(mock::KEY_GOOD);
}

// spec: CLOUD-013
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_foreign_report_address_is_never_opened() {
    let f = Fixture::connected().await;
    let browser = Arc::new(Browser::default());
    f.app.set_desktop_actions(browser.clone());
    let crawl = f.crawl(1);
    f.send(&crawl).await;
    let id = f.setup.mock.uploads()[0].id.clone();
    f.setup
        .mock
        .set_report_url(&id, "https://127.0.0.1.example.test/");
    f.setup.mock.set_state(&id, "ready");
    let upload = f.standing(&crawl, "ready").await;
    assert_eq!(upload["hasReport"], false);
    let error = f
        .call("evnxt.openReport", f.target(&crawl))
        .await
        .unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-report-address-refused");
    assert!(browser.0.lock().unwrap().is_empty());
}

// spec: CLOUD-013
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_same_crawl_at_two_websites_has_two_entries() {
    let f = Fixture::connected().await;
    let browser = Arc::new(Browser::default());
    f.app.set_desktop_actions(browser.clone());
    let crawl = Crawl::new(&f.app.config().paths.crawls, 1, "https://shop.example.org/");
    let mut shop = f.order(&crawl);
    shop["websiteId"] = json!(mock::SITE_SHOP);
    assert_eq!(f.send(&crawl).await["state"], "sent");
    f.setup.mock.set_scenario(Scenario::QuotaExhausted);
    f.ok("evnxt.send", shop.clone()).await;
    assert_eq!(f.ended(&crawl).await["websiteId"], mock::SITE_SHOP);
    let rows = |all: Value| -> Vec<(Value, Value, Value)> {
        let mut rows: Vec<_> = all
            .as_array()
            .unwrap()
            .iter()
            .map(|u| {
                (
                    u["websiteId"].clone(),
                    u["standing"].clone(),
                    u["pending"]["errorCode"].clone(),
                )
            })
            .collect();
        rows.sort_by_key(|r| r.0.to_string());
        rows
    };
    let all = rows(f.ok("evnxt.uploads", Value::Null).await);
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(
        (&all[0].0, &all[0].2),
        (&json!(mock::SITE_EXAMPLE), &Value::Null)
    );
    assert_eq!(
        all[1],
        (
            json!(mock::SITE_SHOP),
            json!("pending"),
            json!("quota_exhausted")
        )
    );

    f.setup.mock.set_scenario(Scenario::Ok);
    f.ok("evnxt.send", shop).await;
    assert_eq!(f.ended(&crawl).await["state"], "sent");
    for (n, upload) in f.setup.mock.uploads().iter().enumerate() {
        f.setup
            .mock
            .set_report_url(&upload.id, &format!("https://127.0.0.1/audits/{n}"));
        f.setup.mock.set_state(&upload.id, "ready");
    }
    for _ in 0..3000 {
        let all = rows(f.ok("evnxt.uploads", Value::Null).await);
        assert_eq!(all.len(), 2, "{all:?}");
        if all.iter().all(|r| r.1 == "ready") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    for website in [mock::SITE_EXAMPLE, mock::SITE_SHOP] {
        let target = json!({"crawlId": crawl.id.to_string(), "websiteId": website});
        f.ok("evnxt.openReport", target).await;
    }
    let opened = browser.0.lock().unwrap();
    assert_eq!(opened.len(), 2);
    assert_ne!(opened[0], opened[1]);
}

// spec: CLOUD-013
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reason_and_message_of_the_service_arrive_separately() {
    let f = Fixture::connected().await;
    let crawl = f.crawl(1);
    f.send(&crawl).await;
    let id = f.setup.mock.uploads()[0].id.clone();
    f.setup
        .mock
        .set_failed(&id, "moon_phase", "Wrong moon phase");
    let upload = f.standing(&crawl, "failed").await;
    assert_eq!(upload["reason"], "moon_phase");
    assert_eq!(upload["message"], "Wrong moon phase");
    assert_eq!(upload["detail"], Value::Null);
}

// spec: CLOUD-011
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_configured_api_key_in_the_source_refuses_the_send() {
    let f = Fixture::connected().await;
    let secret = "ki-testschluessel-0815";
    f.secrets.set("ai.openai", secret);
    let crawl = f.crawl(1);
    crawl.set_html(&format!("<html><body>{secret}</body></html>"));
    let end = f.send(&crawl).await;
    assert_eq!(end["state"], "failed");
    assert_eq!(end["error"]["messageKey"], "err-evnxt-secrets-found");
    let finding = &end["error"]["args"]["findings"][0];
    assert_eq!(
        (&finding["table"], &finding["label"]),
        (&json!("page_html"), &json!("OpenAI"))
    );
    assert!(!end.to_string().contains(secret));
    assert_eq!(f.setup.writes(), 0);
    assert!(f.temp().is_empty());
}

// spec: CLOUD-010
// spec: CLOUD-015
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_send_stays_pending_until_it_succeeds_or_is_discarded() {
    let f = Fixture::connected().await;
    let (first, second) = (f.crawl(1), f.crawl(2));
    f.setup.mock.set_scenario(Scenario::QuotaExhausted);
    for crawl in [&first, &second] {
        let end = f.send(crawl).await;
        assert_eq!(end["error"]["messageKey"], "err-evnxt-quota-exhausted");
        let upload = f.upload(crawl).await;
        assert_eq!(
            upload["pending"]["errorCode"], "quota_exhausted",
            "{upload}"
        );
        assert_eq!(upload["canDiscard"], true);
    }
    assert_eq!(f.setup.mock.crawl_bytes(), 0);
    assert!(f.temp().is_empty());
    f.setup.mock.set_scenario(Scenario::Ok);
    assert_eq!(f.send(&first).await["state"], "sent");
    assert_eq!(f.upload(&first).await["pending"], Value::Null);
    f.ok("evnxt.discard", f.target(&second)).await;
    assert_eq!(f.upload(&second).await["pending"], Value::Null);
}

// spec: CLOUD-011
// spec: CLOUD-012
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_cookie_question_waits_blocks_a_second_send_and_a_no_cancels() {
    let f = Fixture::connected().await;
    let crawl = f.crawl(1);
    with_cookie_in_source(&crawl);
    let id = json!({"crawlId": crawl.id.to_string()});
    f.ok("evnxt.send", f.order(&crawl)).await;
    let asked = f
        .when(&crawl, |s| !s["question"].as_array().unwrap().is_empty())
        .await;
    assert_eq!(asked["question"][0]["kind"], "siteCookie");
    let tick = f.app.assemble_tick().and_then(|t| t.evnxt).unwrap();
    assert_eq!(tick.sends.len(), 1);
    let error = f.call("evnxt.send", f.order(&crawl)).await.unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-already-sending");
    let mut no = id.clone();
    no["send"] = json!(false);
    f.ok("evnxt.answer", no).await;
    assert_eq!(f.ended(&crawl).await["state"], "cancelled");
    assert_eq!(f.setup.writes(), 0);
    assert!(f.temp().is_empty());
    assert_eq!(f.upload(&crawl).await, Value::Null);

    f.ok("evnxt.send", f.order(&crawl)).await;
    f.when(&crawl, |s| !s["question"].as_array().unwrap().is_empty())
        .await;
    let mut yes = id;
    yes["send"] = json!(true);
    f.ok("evnxt.answer", yes).await;
    assert_eq!(f.ended(&crawl).await["state"], "sent");
}

// spec: CLOUD-011
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_harmless_own_header_in_the_source_is_asked_about_by_name() {
    let f = Fixture::connected().await;
    let crawl = Crawl::with_config(
        &f.app.config().paths.crawls,
        1,
        "https://example.org/",
        |config| {
            config.http.headers.push(os_model::HeaderEntry {
                name: "X-Env".into(),
                value: "staging1".into(),
                host: None,
            })
        },
    );
    crawl.set_html(&format!("<p>staging1{}</p>", flow::noise(3)));
    f.ok("evnxt.send", f.order(&crawl)).await;
    let asked = f
        .when(&crawl, |s| {
            s["state"] != "running" || !s["question"].as_array().unwrap().is_empty()
        })
        .await;
    let finding = &asked["question"][0];
    assert_eq!(
        (&finding["kind"], &finding["label"]),
        (&json!("ownHeader"), &json!("X-Env")),
        "{asked}"
    );
    assert!(!asked.to_string().contains("staging1"));
    f.ok(
        "evnxt.answer",
        json!({"crawlId": crawl.id.to_string(), "send": true}),
    )
    .await;
    assert_eq!(f.ended(&crawl).await["state"], "sent");
}

// spec: CLOUD-013
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleting_the_crawl_while_it_is_sent_removes_its_history() {
    let f = Fixture::connected().await;
    let crawl = f.crawl(1);
    with_cookie_in_source(&crawl);
    f.ok("evnxt.send", f.order(&crawl)).await;
    f.when(&crawl, |s| !s["question"].as_array().unwrap().is_empty())
        .await;
    let op = f
        .ok("crawls.delete", json!({"ids": [crawl.id.to_string()]}))
        .await;
    let end = f
        .app
        .ops()
        .wait(op["opId"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(end.error, None);
    f.ok(
        "evnxt.answer",
        json!({"crawlId": crawl.id.to_string(), "send": true}),
    )
    .await;
    assert_eq!(f.ended(&crawl).await["state"], "sent");
    assert_eq!(
        f.setup.mock.uploads().len(),
        1,
        "der Upload bleibt in evnxt"
    );
    assert_eq!(f.upload(&crawl).await, Value::Null);
}

// spec: CLOUD-001
// spec: CLOUD-012
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnecting_cancels_the_transfer_cleans_up_and_removes_the_key() {
    let f = Fixture::connected().await;
    let crawl = f.crawl(1);
    f.setup.mock.set_scenario(Scenario::StalledPart);
    f.ok("evnxt.send", f.order(&crawl)).await;
    f.when(&crawl, |s| s["phase"] == "transfer").await;
    f.ok("evnxt.disconnect", Value::Null).await;
    assert!(f.temp().is_empty());
    assert_eq!(f.setup.mock.uploads()[0].state, "aborted");
    assert_eq!(f.secrets.get("evnxt"), None);
    let status = f.ok("evnxt.status", Value::Null).await;
    assert_eq!(status["state"], "disconnected");
    assert_eq!(status["account"], Value::Null);
    let requests = f.requests();
    let error = f.call("evnxt.refresh", Value::Null).await.unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-not-connected");
    assert_eq!(f.requests(), requests);
    f.assert_key_nowhere(mock::KEY_GOOD);
}

// spec: CLOUD-017
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn withdrawing_the_consent_cancels_the_transfer() {
    let f = Fixture::connected().await;
    let crawl = f.crawl(1);
    f.setup.mock.set_scenario(Scenario::StalledPart);
    f.ok("evnxt.send", f.order(&crawl)).await;
    f.when(&crawl, |s| s["phase"] == "transfer").await;
    f.ok("evnxt.consentWithdraw", Value::Null).await;
    assert_ne!(f.ended(&crawl).await["state"], "sent");
    assert!(f.temp().is_empty());
    let error = f.call("evnxt.send", f.order(&crawl)).await.unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-consent-missing");
}

// spec: CLOUD-015
// spec: CLOUD-017
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tasks_with_their_own_valid_consent_are_named() {
    use os_sched::tasks::model::{EvnxtConsent, EvnxtSend};
    use os_sched::tasks::TaskStore;
    let f = Fixture::connected().await;
    let status = f.ok("evnxt.consentStatus", Value::Null).await;
    assert_eq!(status["ownConsentTasks"], json!([]));
    let version = u32::try_from(status["contentVersion"].as_u64().unwrap()).unwrap();
    let store = TaskStore::in_settings(&f.app.config().paths.settings);
    let template = TaskStore::read_file(
        &Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/out-m2-tasks/nightly.ostask"),
    )
    .unwrap();
    for (name, enabled, consent) in [
        ("Gültig", true, Some((flow::GOOD, version))),
        ("Aus", false, Some((flow::GOOD, version))),
        ("Anderes Konto", true, Some((mock::ACCOUNT_OTHER, version))),
        ("Alte Liste", true, Some((flow::GOOD, version + 1))),
        ("Ohne eigene", true, None),
    ] {
        let mut task = template.clone();
        task.id = String::new();
        task.name = name.into();
        task.enabled = enabled;
        task.output.evnxt = Some(EvnxtSend {
            website: mock::SITE_EXAMPLE.into(),
            accept_publish_warning: false,
            consent: consent.map(|(account, content_version)| EvnxtConsent {
                account_id: account.into(),
                content_version,
            }),
        });
        store.save(task).unwrap();
    }
    std::fs::write(store.dir().join("kaputt.ostask"), "kein TOML [").unwrap();
    let status = f.ok("evnxt.consentStatus", Value::Null).await;
    assert_eq!(status["ownConsentTasks"], json!(["Aus", "Gültig"]));
    f.ok("evnxt.disconnect", Value::Null).await;
    let status = f.ok("evnxt.consentStatus", Value::Null).await;
    assert_eq!(status["ownConsentTasks"], json!([]));
}

// spec: CLOUD-012
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quitting_during_the_transfer_keeps_it_resumable_after_the_restart() {
    let mut f = Fixture::connected().await;
    let crawl = f.crawl(1);
    f.setup.mock.set_scenario(Scenario::StalledPart);
    f.ok("evnxt.send", f.order(&crawl)).await;
    f.when(&crawl, |s| s["phase"] == "transfer").await;
    // Erst beenden, wenn der hängende Teil beim Dienst angekommen ist; sonst hinge erst der Teil nach dem Neustart.
    tokio::time::timeout(Duration::from_secs(20), async {
        while f.setup.mock.count(Endpoint::Part) == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("kein Teil beim Mock angekommen");
    assert!(matches!(f.app.request_quit().await, QuitDecision::Quit));
    f.restart();
    let upload = f.standing(&crawl, "halted").await;
    // Die gemerkte Verbindung ist nach dem Start ohne Zutun des Nutzers wieder da.
    let upload = if upload["ownAccount"] == true {
        upload
    } else {
        tokio::time::sleep(Duration::from_millis(500)).await;
        f.upload(&crawl).await
    };
    assert_eq!(upload["canResume"], true, "{upload}");
    f.ok("evnxt.resume", f.target(&crawl)).await;
    assert_eq!(f.ended(&crawl).await["state"], "sent");
    assert_eq!(f.setup.mock.count(Endpoint::Announce), 1, "derselbe Upload");
    assert!(f.temp().is_empty());
}

// spec: CLOUD-012
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_revoked_key_halts_and_only_the_same_account_resumes() {
    let f = Fixture::connected().await;
    let crawl = f.crawl(1);
    let id = f.target(&crawl);
    f.setup.mock.set_scenario(Scenario::RevokedMidway);
    let end = f.send(&crawl).await;
    assert_eq!(end["state"], "halted", "{end}");
    assert_eq!(end["halted"]["reason"], "keyInvalid");
    assert_eq!(end["halted"]["until"], Value::Null);
    f.setup.mock.set_scenario(Scenario::Ok);

    f.connect(mock::KEY_OTHER).await.unwrap();
    let requests = f.requests();
    let error = f.call("evnxt.resume", id.clone()).await.unwrap_err();
    assert_eq!(error.message_key, "err-evnxt-other-account");
    let upload = f.upload(&crawl).await;
    assert_eq!(
        (
            &upload["canResume"],
            &upload["canDiscard"],
            &upload["ownAccount"]
        ),
        (&json!(false), &json!(true), &json!(false))
    );
    assert_eq!(f.requests(), requests);

    f.connect(mock::KEY_GOOD_NEW).await.unwrap();
    f.ok("evnxt.resume", id).await;
    assert_eq!(f.ended(&crawl).await["state"], "sent");
    let parts = f.setup.parts_sent();
    let mut unique = parts.clone();
    unique.sort_unstable();
    unique.dedup();
    assert!(
        parts.len() <= unique.len() + 1,
        "höchstens der abgewiesene Teil doppelt: {parts:?}"
    );
}

async fn export(f: &Fixture, name: &str) -> String {
    let spec = json!({"kind": "tab", "tab": "Internal", "filter": "All", "search": null, "sort": [],
                      "segment": null, "compare": null});
    let view = loop {
        let view = f
            .ok("view.open", json!({"spec": spec, "columns": []}))
            .await;
        if view["state"] != "building" {
            break view;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let path = f.home.join(name);
    let op = session::operation(
        &f.app,
        "export.view",
        json!({"viewId": view["viewId"], "version": view["version"], "path": path, "format": "csv", "allColumns": true}),
    )
    .await;
    assert_eq!(op.error, None);
    std::fs::read_to_string(path).unwrap()
}

// spec: CLOUD-002
// spec: CLOUD-018
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cloud_crawl_stores_source_and_headers_for_this_crawl_only() {
    let f = Fixture::new().await;
    let site = os_testsite::TestSite::start_dir(session::fixture(), 0)
        .await
        .unwrap();
    let settings = f.app.config().paths.settings.clone();
    session::cfg().save_default(&settings).unwrap();
    let files = |dir: &Path| {
        let mut found: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "osconfig"))
            .map(|p| (p.clone(), std::fs::read(p).unwrap()))
            .collect();
        found.sort();
        found
    };
    let before = files(&settings);
    let preview = f.ok("evnxt.cloudCrawlPreview", json!({})).await;
    assert!(preview["changes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["path"] == "extraction.store_html" && c["from"] == false && c["to"] == true));
    let mut start = serde_json::to_value(session::request(site.url("/"))).unwrap();
    let stored = |app: &App| {
        let config = &app.sessions().current(&session::window()).unwrap().config;
        (config.extraction.store_html, config.extraction.http_headers)
    };
    start["cloudCrawl"] = json!(true);
    let cloud = f.ok("crawl.start", start.clone()).await;
    session::completed(&f.app).await;
    assert_eq!(stored(&f.app), (true, true));
    let preview = f
        .ok("evnxt.prepare", json!({"crawlId": cloud["crawlId"]}))
        .await;
    assert_eq!(preview["notSendable"], Value::Null, "{preview}");
    assert_eq!(preview["confirmations"], json!(["privateAddress"]));

    start["cloudCrawl"] = json!(false);
    let plain = f.ok("crawl.start", start.clone()).await;
    session::completed(&f.app).await;
    assert_eq!(stored(&f.app), (false, false));
    assert_eq!(files(&settings), before);
    let preview = f
        .ok("evnxt.prepare", json!({"crawlId": plain["crawlId"]}))
        .await;
    assert_eq!(preview["notSendable"], "sourceNotStored");
    assert_eq!(preview["offersRestart"], true);

    // „Als Cloud-Crawl neu starten…“ aus dem alten Crawl; die Vorschau ruft nichts ab.
    let requests = site.requests().len();
    let preview = f
        .ok(
            "evnxt.cloudCrawlPreview",
            json!({"configFromCrawl": plain["crawlId"]}),
        )
        .await;
    assert_eq!(preview["startUrl"], site.url("/"));
    assert_eq!(preview["scope"], "domain");
    assert_eq!(site.requests().len(), requests);

    start["source"] = json!({"kind": "list", "items": [site.url("/")], "label": "Liste"});
    start["cloudCrawl"] = json!(true);
    let error = f.call("crawl.start", start).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);

    // Crawl, Analyse und Export kommen ohne evnxt aus und liefern mit Verbindung dasselbe.
    let without = export(&f, "ohne.csv").await;
    assert_eq!(f.requests(), 0);
    f.connect(mock::KEY_GOOD).await.unwrap();
    assert_eq!(export(&f, "mit.csv").await, without);
    assert_eq!(f.requests(), 1);
}

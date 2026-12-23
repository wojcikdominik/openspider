//! Hilfen der unabhängigen Abnahmetests EV-06 (App-Kern „Cloud Crawl“, 12-evnxt.md), nur aus der Spec abgeleitet.
//!
//! Aufbau: eine App mit eigenem Datenordner und Schlüsselbund im Arbeitsspeicher, der abgenommene evnxt-Mock
//! (`os_testsite::mocks::evnxt`) und eine Fixture-Site, die unter `example.org` erreichbar ist (Host-Auflösung in der
//! Konfiguration, CRAWL-123). Wartezeiten des Sendeablaufs laufen über [`Time`]: Sie steht, bis der Test sie vorstellt.
// acceptance: independent
#![allow(dead_code, clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use os_app::dto::{CmdError, OpState, OpStatus, UiEvent};
use os_app::events::{EventSink, SinkClosed};
use os_app::evnxt::TestService;
use os_app::runtime::hooks::DesktopActions;
use os_app::{App, AppConfig, CallCtx, WindowId};
use os_fetch::MemorySecretStore;
use os_integrations::evnxt::{Environment, FlowClock};
use os_model::settings::AppSettings;
use os_model::{Clock, CrawlConfig, CrawlState, Timestamp};
use os_testsite::mocks::evnxt::{Endpoint, EvnxtMock};
use os_testsite::mocks::MockServer;
use os_testsite::{fixtures_root, SiteOptions, TestSite};
use serde_json::{json, Value};

pub const WAIT: Duration = Duration::from_secs(90);

/// Zeit des Sendeablaufs; steht, bis der Test sie vorstellt.
pub struct Time {
    base: i64,
    now: tokio::sync::watch::Sender<Duration>,
}

impl Time {
    pub fn new() -> Arc<Time> {
        Arc::new(Time {
            // 01.12.2026 12:00 UTC, vor den Zeitpunkten des Mocks.
            base: 1_796_126_400_000,
            now: tokio::sync::watch::channel(Duration::ZERO).0,
        })
    }
    /// Stellt die Uhr vor und lässt fällige Wartezeiten ablaufen.
    pub async fn advance(&self, by: Duration) {
        self.now.send_modify(|t| *t += by);
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

impl Clock for Time {
    fn now(&self) -> Timestamp {
        Timestamp::from_unix_millis(self.base + self.now.borrow().as_millis() as i64)
    }
    fn monotonic(&self) -> Duration {
        *self.now.borrow()
    }
}

impl FlowClock for Time {
    fn sleep(&self, d: Duration) -> futures_util::future::BoxFuture<'static, ()> {
        let mut rx = self.now.subscribe();
        let until = *self.now.borrow() + d;
        Box::pin(async move {
            let _ = rx.wait_for(|t| *t >= until).await;
        })
    }
}

/// Merkt sich geöffnete Adressen statt einen Browser zu starten.
#[derive(Default)]
pub struct Browser(Mutex<Vec<String>>);
impl Browser {
    pub fn opened(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}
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

/// Alle Ereignisse des Fensters als JSON-Text.
#[derive(Default)]
pub struct Events(Mutex<Vec<String>>);
impl Events {
    pub fn text(&self) -> String {
        self.0.lock().unwrap().join("\n")
    }
    pub fn count(&self) -> usize {
        self.0.lock().unwrap().len()
    }
    /// Endstand eines Vorgangs aus den Ticks.
    fn ended_operation(&self, id: &str) -> Option<OpStatus> {
        self.0.lock().unwrap().iter().rev().find_map(|text| {
            let UiEvent::Tick { tick } = serde_json::from_str(text).unwrap() else {
                return None;
            };
            tick.ops
                .into_iter()
                .find(|op| op.op_id == id && op.state != OpState::Running)
        })
    }
}
impl EventSink for Events {
    fn send(&self, ev: UiEvent) -> Result<(), SinkClosed> {
        self.0
            .lock()
            .unwrap()
            .push(serde_json::to_string(&ev).unwrap());
        Ok(())
    }
}

pub struct Service {
    pub mock: EvnxtMock,
    pub server: MockServer,
}

impl Service {
    pub async fn start() -> Service {
        let mock = EvnxtMock::default();
        let server = MockServer::start(vec![Arc::new(mock.clone())])
            .await
            .unwrap();
        Service { mock, server }
    }
    /// Anfragen, die etwas anlegen, übertragen, abschließen oder abbrechen.
    pub fn writes(&self) -> usize {
        self.mock
            .requests()
            .iter()
            .filter(|r| r.method != "GET")
            .count()
    }
    pub fn count(&self, e: Endpoint) -> usize {
        self.mock.count(e)
    }
}

/// Eine laufende App; `dir` und `secrets` überleben ihren Neustart.
pub struct Ui {
    pub app: App,
    pub browser: Arc<Browser>,
    pub events: Arc<Events>,
    pub time: Arc<Time>,
}

pub struct Home {
    pub dir: tempfile::TempDir,
    pub secrets: Arc<MemorySecretStore>,
}

impl Home {
    pub fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let mut s = AppSettings::default();
        s.general.language = os_model::UiLanguage::De;
        s.ai_app.preview_enabled = false;
        s.network.proxy.mode = os_model::ProxyMode::None;
        s.logging.level = "debug".into();
        s.save(dir.path()).unwrap();
        Home {
            dir,
            secrets: Arc::new(MemorySecretStore::new()),
        }
    }
    pub fn path(&self) -> &Path {
        self.dir.path()
    }
    pub fn crawls(&self) -> PathBuf {
        self.dir.path().join("crawls")
    }

    pub fn start(&self, service: &Service) -> Ui {
        self.start_at(service, Time::new())
    }
    pub fn start_at(&self, service: &Service, time: Arc<Time>) -> Ui {
        self.start_with(service, time.clone(), {
            Environment {
                clock: time,
                ..Environment::default()
            }
        })
    }

    pub fn start_with(&self, service: &Service, time: Arc<Time>, environment: Environment) -> Ui {
        let config = AppConfig::new(self.path())
            .with_secrets(self.secrets.clone())
            .with_evnxt_test_service(TestService {
                base: service.server.base_url("evnxt"),
                environment: Some(environment),
            });
        let app = App::new(config).expect("App startet");
        let browser = Arc::new(Browser::default());
        app.set_desktop_actions(browser.clone());
        let events = Arc::new(Events::default());
        app.subscribe(WindowId("main".into()), events.clone());
        Ui {
            app,
            browser,
            events,
            time,
        }
    }

    pub fn save_default(&self, cfg: &CrawlConfig) -> Vec<u8> {
        cfg.save_default(self.path()).unwrap();
        self.default_profile()
    }
    pub fn default_profile(&self) -> Vec<u8> {
        std::fs::read(self.path().join("default.osconfig")).unwrap()
    }

    /// Lokale Kopien und Zwischendateien des Sendens.
    pub fn packages(&self) -> Vec<PathBuf> {
        files(&self.crawls().join(".evnxt").join("tmp"))
    }
}

pub fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Dateien unter `dir` (auch in ZIP-Archiven), in denen `needle` steht.
pub fn containing(dir: &Path, needle: &str) -> Vec<String> {
    let has = |b: &[u8]| b.windows(needle.len()).any(|w| w == needle.as_bytes());
    let mut out = Vec::new();
    for p in files(dir) {
        let Ok(bytes) = std::fs::read(&p) else {
            continue;
        };
        if has(&bytes) {
            out.push(p.display().to_string());
        }
        if bytes.starts_with(b"PK") {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
            for i in 0..zip.len() {
                let mut f = zip.by_index(i).unwrap();
                let mut inner = Vec::new();
                f.read_to_end(&mut inner).unwrap();
                if has(&inner) {
                    out.push(format!("{}!{}", p.display(), i));
                }
            }
        }
    }
    out
}

pub fn ctx() -> CallCtx {
    CallCtx::for_window("main")
}

impl Ui {
    pub async fn try_call(&self, name: &str, args: Value) -> Result<Value, CmdError> {
        self.app.dispatch(ctx(), name, args).await
    }
    pub async fn call(&self, name: &str, args: Value) -> Value {
        self.try_call(name, args)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }
    /// Kommando mit Vorgang; wartet auf das Ende.
    pub async fn operation(&self, name: &str, args: Value) -> Value {
        let v = self.call(name, args).await;
        let id = v["opId"].as_str().expect("opId").to_string();
        // Ein schon beendeter Vorgang ist nach dem nächsten Tick vergessen; sein Ergebnis steht dann in diesem Tick.
        let kept = tokio::time::timeout(WAIT, self.app.ops().wait(&id))
            .await
            .expect("Vorgang endet");
        let status = match kept {
            Some(status) => status,
            None => {
                until("Ergebnis des Vorgangs im Tick", || {
                    self.events.ended_operation(&id).is_some()
                })
                .await;
                self.events.ended_operation(&id).unwrap()
            }
        };
        assert!(status.error.is_none(), "{name}: {:?}", status.error);
        status.result.unwrap_or(Value::Null)
    }

    pub async fn connect(&self, key: &str) -> Value {
        self.call("evnxt.connect", json!({ "key": key })).await
    }
    /// Stimmt für das verbundene Konto zu, wie es die Übersicht zeigt.
    pub async fn agree(&self) {
        let c = self.call("evnxt.consentStatus", Value::Null).await;
        self.call(
            "evnxt.consentGrant",
            json!({"accountId": c["accountId"], "contentVersion": c["contentVersion"]}),
        )
        .await;
    }

    pub async fn start_crawl(&self, args: Value) -> String {
        let r = self.call("crawl.start", args).await;
        r["crawlId"].as_str().unwrap().to_string()
    }
    /// Startet und wartet auf das Ende; Rückgabe Kennung und Datei.
    pub async fn crawl(&self, args: Value) -> (String, PathBuf) {
        let id = self.start_crawl(args).await;
        self.finished().await;
        let file = self
            .app
            .sessions()
            .current(&WindowId("main".into()))
            .unwrap()
            .path;
        (id, file)
    }
    /// Dupliziert einen geschlossenen Crawl („Duplizieren“ der Crawl-Verwaltung). Die Kopie war nie geöffnet, die App hat
    /// für sie keine Nacharbeit im Hintergrund.
    pub async fn untouched_copy(&self, crawl: &str) -> (String, PathBuf) {
        self.operation("crawls.duplicate", json!({ "ids": [crawl] }))
            .await;
        let all = self.call("crawls.list", json!({"show": "all"})).await;
        let copies: Vec<&Value> = all
            .as_array()
            .unwrap()
            .iter()
            .map(|row| &row["crawl"])
            .filter(|c| c["crawlId"] != crawl)
            .collect();
        assert_eq!(copies.len(), 1, "{all}");
        let text = |key: &str| copies[0][key].as_str().unwrap().to_string();
        (text("crawlId"), PathBuf::from(text("file")))
    }
    pub async fn finished(&self) {
        let t = Instant::now();
        loop {
            let _ = os_app::session::poll(&self.app).await;
            let state = self
                .app
                .sessions()
                .current(&WindowId("main".into()))
                .map(|s| s.state);
            if state == Some(CrawlState::Completed) {
                return;
            }
            assert!(t.elapsed() < WAIT, "Crawl endet nicht: {state:?}");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    pub async fn prepare(&self, crawl: &str) -> Value {
        self.call("evnxt.prepare", json!({ "crawlId": crawl }))
            .await
    }
    pub fn send_args(crawl: &str, account: &str, website: &str) -> Value {
        json!({"crawlId": crawl, "accountId": account, "websiteId": website, "confirmed": []})
    }
    pub async fn sends(&self) -> Vec<Value> {
        let v = self.call("evnxt.sends", Value::Null).await;
        v.as_array().unwrap().clone()
    }
    pub async fn uploads(&self, crawl: &str) -> Vec<Value> {
        let v = self.call("evnxt.uploads", Value::Null).await;
        v.as_array()
            .unwrap()
            .iter()
            .filter(|u| u["crawlId"] == crawl)
            .cloned()
            .collect()
    }
    /// Wartet, bis der Vorgang des Crawls die Bedingung erfüllt.
    pub async fn send_until(&self, crawl: &str, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            let sends = self.sends().await;
            if let Some(s) = sends.iter().find(|s| s["crawlId"] == crawl) {
                if ok(s) {
                    return s.clone();
                }
            }
            assert!(t.elapsed() < WAIT, "{what}: nicht eingetreten, {sends:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    pub async fn send_ended(&self, crawl: &str) -> Value {
        self.send_until(crawl, "Senden endet", |s| s["state"] != "running")
            .await
    }
    pub async fn upload_until(&self, crawl: &str, website: &str, standing: &str) -> Value {
        let t = Instant::now();
        loop {
            let all = self.uploads(crawl).await;
            if let Some(u) = all
                .iter()
                .find(|u| u["websiteId"] == website && u["standing"] == standing)
            {
                return u.clone();
            }
            assert!(t.elapsed() < WAIT, "Stand {standing}: {all:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    /// Stellt die Uhr schrittweise vor, bis der Vorgang `angehalten` meldet.
    pub async fn until_halted(&self, crawl: &str) -> Value {
        let t = Instant::now();
        loop {
            let sends = self.sends().await;
            if let Some(s) = sends.iter().find(|s| s["crawlId"] == crawl) {
                if s["halted"].is_object() {
                    return s.clone();
                }
                assert!(
                    s["state"] == "running",
                    "endet statt angehalten zu sein: {s}"
                );
            }
            assert!(t.elapsed() < WAIT, "nicht angehalten: {sends:?}");
            self.time.advance(Duration::from_secs(5)).await;
        }
    }
    /// Wartet nach einem Neustart, bis die gemerkte Verbindung übernommen und aufgeräumt ist.
    pub async fn settled(&self) {
        let t = Instant::now();
        loop {
            let s = self.call("evnxt.status", Value::Null).await;
            if s["account"].is_object() {
                break;
            }
            assert!(t.elapsed() < WAIT, "keine gemerkte Verbindung: {s}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    /// Lässt Abfragezeit vergehen, bis der Stand erreicht ist.
    pub async fn polled(&self, crawl: &str, website: &str, standing: &str) -> Value {
        for _ in 0..10 {
            self.time.advance(Duration::from_secs(31)).await;
            let all = self.uploads(crawl).await;
            if let Some(u) = all
                .iter()
                .find(|u| u["websiteId"] == website && u["standing"] == standing)
            {
                return u.clone();
            }
        }
        panic!(
            "Stand {standing} nicht erreicht: {:?}",
            self.uploads(crawl).await
        );
    }
    pub async fn quit(self) {
        os_app::quit::confirm(&self.app, true)
            .await
            .expect("Beenden gelingt");
    }
}

pub async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let t = Instant::now();
    while !ok() {
        assert!(t.elapsed() < WAIT, "{what}: nicht eingetreten");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Fehlercode (`args.code`) eines abgelehnten Befehls.
pub fn code(e: &CmdError) -> String {
    let v = serde_json::to_value(e).unwrap();
    v["args"]["code"].as_str().unwrap_or("").to_string()
}

pub async fn site() -> TestSite {
    site_in(fixtures_root().join("out-basic-site")).await
}
pub async fn site_in(dir: PathBuf) -> TestSite {
    TestSite::start_dir_with(
        dir,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .unwrap()
}

/// Konfiguration für die Fixture unter `example.org`; `sendable` speichert Quelltext und Antwort-Header.
pub fn config(site: &TestSite, sendable: bool) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.analysis.auto_at_end = false;
    c.speed.threads = 2;
    c.robots.retries = 0;
    c.extraction.store_html = sendable;
    c.extraction.http_headers = sendable;
    c.network.resolve = ["example.org", "*.example.org", "*.test"]
        .iter()
        .map(|h| format!("{h}=127.0.0.1:{}", site.port()))
        .collect();
    c
}

pub fn spider(url: &str) -> Value {
    json!({"source": {"kind": "spider", "url": url}, "scope": "domain"})
}
pub const START: &str = "http://example.org/";

/// Einbettung der wirksamen Werte in der Crawl-Datei.
pub fn embedded(file: &Path) -> CrawlConfig {
    os_store::CrawlFile::open(file, os_store::OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap()
}
pub fn manifest(file: &Path, key: &str) -> Option<String> {
    os_store::CrawlFile::open(file, os_store::OpenMode::ReadOnly)
        .unwrap()
        .conn()
        .query_row("SELECT value FROM q_manifest WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .unwrap()
}

/// Inhalt einer Crawl-Datei: Schema und alle Zeilen aller Tabellen, also auch Konfiguration, URLs, Links, HTML, Header und
/// Manifest (`q_manifest` liest `crawl_meta`). Neue Tabellen sind von selbst dabei. Ausgenommen ist nur, was die App nach dem
/// Ende bzw. Schließen eines Crawls selbst nachträgt und jederzeit neu bilden kann:
/// - Tabelle `view_cache`: Ansichts-Cache (Zähler der Seitenleiste, `n21:…`), verwerfbar und aus den übrigen Tabellen ableitbar;
/// - `crawl_meta.progress_snapshot`: letzte Fortschrittsanzeige des beendeten Crawls, steht nicht im Manifest.
pub fn content(file: &Path) -> BTreeMap<String, Vec<String>> {
    let f = os_store::CrawlFile::open(file, os_store::OpenMode::ReadOnly).unwrap();
    // Eine Transaktion: ein Stand, auch wenn die App nebenher schreibt.
    let tx = f.conn().unchecked_transaction().unwrap();
    let rows = |sql: &str| -> Vec<String> {
        let mut statement = tx.prepare(sql).unwrap();
        let columns = statement.column_count();
        let mut rows: Vec<String> = statement
            .query_map([], |r| {
                (0..columns)
                    .map(|i| r.get_ref(i).map(|v| format!("{v:?}")))
                    .collect::<Result<Vec<_>, _>>()
                    .map(|cells| cells.join("|"))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows.sort_unstable();
        rows
    };
    let schema = rows("SELECT type, name, tbl_name, sql FROM sqlite_master");
    let mut names = tx
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name <> 'view_cache'")
        .unwrap();
    let names: Vec<String> = names
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut out: BTreeMap<String, Vec<String>> = names
        .into_iter()
        .map(|table| {
            let only = match table.as_str() {
                "crawl_meta" => " WHERE key <> 'progress_snapshot'",
                _ => "",
            };
            let found = rows(&format!("SELECT * FROM \"{table}\"{only}"));
            (table, found)
        })
        .collect();
    out.insert("(Schema)".into(), schema);
    for table in ["crawl_config", "crawl_meta", "urls", "links"] {
        assert!(!out[table].is_empty(), "{table} ist leer");
    }
    out
}

/// Vergleicht zwei Stände von [`content`] und nennt Tabelle und erste abweichende Zeilen.
#[track_caller]
pub fn assert_same_content(
    before: &BTreeMap<String, Vec<String>>,
    after: &BTreeMap<String, Vec<String>>,
) {
    let short = |r: &String| r.chars().take(300).collect::<String>();
    for (table, old) in before {
        let new = after
            .get(table)
            .unwrap_or_else(|| panic!("{table} fehlt danach"));
        let gone: Vec<_> = old.iter().filter(|r| !new.contains(r)).map(short).collect();
        let added: Vec<_> = new.iter().filter(|r| !old.contains(r)).map(short).collect();
        assert!(
            old == new,
            "{table} geändert; vorher {gone:#?}, nachher {added:#?}"
        );
    }
    assert_eq!(before.len(), after.len(), "neue Tabelle");
}

/// Bringt das Senden nach `example.org` in den Zustand „die Hälfte ist bestätigt, die Verbindung ist weg“ und liefert die
/// bestätigten Teile.
pub async fn half_sent(r: &Ready) -> std::collections::BTreeSet<u32> {
    r.service.mock.set_limits(2_000_000_000, 1_024);
    r.service
        .mock
        .set_scenario(os_testsite::mocks::evnxt::Scenario::DropAfterHalf);
    r.ui.call(
        "evnxt.send",
        Ui::send_args(&r.crawl, "17", os_testsite::mocks::evnxt::SITE_EXAMPLE),
    )
    .await;
    r.ui.until_halted(&r.crawl).await;
    let uploads = r.service.mock.uploads();
    assert_eq!(uploads.len(), 1);
    let parts: std::collections::BTreeSet<u32> = uploads[0].parts.keys().copied().collect();
    assert!(!parts.is_empty(), "Voraussetzung: ein Teil ist bestätigt");
    assert_eq!(uploads[0].state, "announced");
    parts
}

/// Fertige Umgebung: Site, Dienst, App mit Konto `good`, Zustimmung und einem sendbaren Crawl.
pub struct Ready {
    pub site: TestSite,
    pub service: Service,
    pub home: Home,
    pub ui: Ui,
    pub crawl: String,
    pub file: PathBuf,
}

pub async fn ready() -> Ready {
    ready_for(START).await
}
pub async fn ready_for(start: &str) -> Ready {
    let site = site().await;
    let service = Service::start().await;
    let home = Home::new();
    home.save_default(&config(&site, true));
    let ui = home.start(&service);
    ui.connect(os_testsite::mocks::evnxt::KEY_GOOD).await;
    ui.agree().await;
    let (crawl, file) = ui.crawl(spider(start)).await;
    Ready {
        site,
        service,
        home,
        ui,
        crawl,
        file,
    }
}

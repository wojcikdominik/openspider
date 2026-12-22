//! Aufbau der Tests zum evnxt-Ablauf: Crawl-Datei, Mock, Uhr ohne echtes Warten.
#![allow(dead_code)]
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_fetch::MemorySecretStore;
use os_integrations::evnxt::{
    ConsentSource, Control, Environment, Evnxt, EvnxtConnection, EvnxtKey, FlowClock, Phase,
    ResumeOrder, SendError, SendOrder, SendOutcome, SendStatus,
};
use os_integrations::{ApiCtx, BoxFuture};
use os_model::{
    Clock, CrawlConfig, CrawlId, CrawlMode, IdSource, ManualClock, SeededIds, Timestamp,
};
use os_store::registry::evnxt::JournalEntry;
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use os_testsite::mocks::evnxt::{self as mock, Endpoint, EvnxtMock};
use os_testsite::mocks::MockServer;

pub const GOOD: &str = mock::ACCOUNT_GOOD;
/// Teilgröße; die Kopie hat damit deutlich mehr als vier Teile.
pub const PART: u64 = 8_000;

type Hook = Box<dyn FnMut(Duration) + Send>;

/// Uhr, deren Wartezeiten sofort vergehen. `on_sleep` läuft vor jeder Wartezeit.
pub struct TestClock {
    time: ManualClock,
    slept: Mutex<Vec<Duration>>,
    hook: Mutex<Option<Hook>>,
}

impl TestClock {
    pub fn on_sleep(&self, hook: impl FnMut(Duration) + Send + 'static) {
        *self.hook.lock().unwrap() = Some(Box::new(hook));
    }
    pub fn slept(&self) -> Vec<Duration> {
        self.slept.lock().unwrap().clone()
    }
    pub fn advance(&self, d: Duration) {
        self.time.advance(d);
    }
}

impl Clock for TestClock {
    fn now(&self) -> Timestamp {
        self.time.now()
    }
    fn monotonic(&self) -> Duration {
        self.time.monotonic()
    }
}

impl FlowClock for TestClock {
    fn sleep(&self, d: Duration) -> BoxFuture<'static, ()> {
        self.slept.lock().unwrap().push(d);
        if let Some(hook) = self.hook.lock().unwrap().as_mut() {
            hook(d);
        }
        self.time.advance(d);
        // Gibt anderen Aufgaben Gelegenheit, ohne die simulierte Dauer abzuwarten.
        Box::pin(tokio::time::sleep(Duration::from_millis(1)))
    }
}

pub fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

pub fn at(text: &str) -> Timestamp {
    Timestamp::from_db(text).unwrap()
}

pub struct Setup {
    pub mock: EvnxtMock,
    pub server: MockServer,
    pub clock: Arc<TestClock>,
    pub dir: tempfile::TempDir,
    pub evnxt: Evnxt,
}

impl Setup {
    pub async fn new() -> Self {
        Self::with(|env| env).await
    }

    pub async fn with(change: impl FnOnce(Environment) -> Environment) -> Self {
        let mock = EvnxtMock::default();
        mock.set_limits(100_000_000, PART);
        let clock = Arc::new(TestClock {
            time: ManualClock::new(at("2026-12-22T10:00:00Z")),
            slept: Mutex::default(),
            hook: Mutex::default(),
        });
        let dir = tempfile::tempdir().unwrap();
        let env = change(Environment {
            clock: clock.clone(),
            free_space: Arc::new(|_: &Path| Ok(u64::MAX)),
            ..Environment::default()
        });
        let evnxt = Evnxt::with_environment(dir.path(), env).unwrap();
        for account in [
            GOOD,
            mock::ACCOUNT_OTHER,
            mock::ACCOUNT_KLEIN,
            mock::ACCOUNT_READONLY,
        ] {
            evnxt.consent().grant(account, clock.now()).unwrap();
        }
        Self {
            server: MockServer::start(vec![Arc::new(mock.clone())])
                .await
                .unwrap(),
            mock,
            clock,
            dir,
            evnxt,
        }
    }

    /// Dieselbe Ablage aus einem anderen Prozess: eigene Verbindung, eigene Sperren, kein gemeinsamer Speicher.
    pub fn restarted(&self) -> Evnxt {
        self.restarted_at(self.dir.path())
    }

    pub fn restarted_at(&self, root: &Path) -> Evnxt {
        let env = Environment {
            clock: self.clock.clone(),
            free_space: Arc::new(|_: &Path| Ok(u64::MAX)),
            ..Environment::default()
        };
        Evnxt::with_environment(root, env).unwrap()
    }

    pub fn connect(&self, key: &str) -> EvnxtConnection {
        let ctx = ApiCtx {
            cfg: CrawlConfig::default(),
            secrets: Arc::new(MemorySecretStore::new()),
            network: Default::default(),
            allow_api_override: true,
            quota_ledger: None,
        };
        EvnxtConnection::with_base(
            &ctx,
            EvnxtKey::new(key).unwrap(),
            &self.server.base_url("evnxt"),
        )
        .unwrap()
    }

    pub fn crawl(&self, seed: u64) -> Crawl {
        Crawl::new(self.dir.path(), seed, "https://example.org/")
    }

    pub async fn send(&self, crawl: &Crawl) -> Result<SendOutcome, SendError> {
        self.send_with(crawl, &Control::default()).await
    }

    pub async fn send_with(
        &self,
        crawl: &Crawl,
        control: &Control,
    ) -> Result<SendOutcome, SendError> {
        self.evnxt
            .send(&self.connect(mock::KEY_GOOD), order(crawl), control)
            .await
    }

    pub async fn resume(&self, key: &str, crawl: &Crawl) -> Result<SendOutcome, SendError> {
        self.evnxt
            .resume(&self.connect(key), resume_order(crawl), &Control::default())
            .await
    }

    /// Dateien im Temp-Bereich.
    pub fn temp_files(&self) -> Vec<String> {
        let Ok(dir) = std::fs::read_dir(self.dir.path().join(".evnxt").join("tmp")) else {
            return Vec::new();
        };
        dir.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    pub fn entries(&self, crawl: &Crawl) -> Vec<JournalEntry> {
        self.evnxt.journal().for_crawl(&crawl.id).unwrap()
    }

    pub fn used(&self) -> u64 {
        self.mock.used(GOOD, mock::SITE_EXAMPLE).unwrap()
    }

    pub fn writes(&self) -> usize {
        self.mock
            .requests()
            .iter()
            .filter(|r| r.method != "GET")
            .count()
    }

    /// Nummern der Teile, die der Mock gesehen hat, in dieser Reihenfolge.
    pub fn parts_sent(&self) -> Vec<u32> {
        self.mock
            .requests()
            .iter()
            .filter(|r| r.endpoint == Endpoint::Part)
            .filter_map(|r| r.part)
            .collect()
    }

    pub fn ready(&self, id: &str) {
        self.mock.set_state(id, "ready");
    }
}

pub fn order(crawl: &Crawl) -> SendOrder {
    SendOrder {
        file: crawl.path.clone(),
        account_id: GOOD.into(),
        website_id: mock::SITE_EXAMPLE.into(),
        secrets: Vec::new(),
        confirmed: BTreeSet::new(),
        ask_about_cookies: false,
        consent: ConsentSource::Stored,
        wait_if_busy: false,
        max_halt: None,
    }
}

pub fn resume_order(crawl: &Crawl) -> ResumeOrder {
    ResumeOrder {
        crawl_id: crawl.id,
        website_id: mock::SITE_EXAMPLE.into(),
        consent: ConsentSource::Stored,
        max_halt: None,
        rebuild: None,
    }
}

/// Steuerung, die `act` bei jeder gemeldeten Änderung mit sich selbst aufruft.
pub fn watching(act: impl Fn(&Control, &SendStatus) + Send + Sync + 'static) -> Control {
    let slot: Arc<Mutex<Option<Control>>> = Arc::default();
    let inner = slot.clone();
    let control = Control::new(move |status| {
        let control = inner.lock().unwrap().clone();
        if let Some(control) = control {
            act(&control, status);
        }
    });
    *slot.lock().unwrap() = Some(control.clone());
    control
}

pub fn cancel_in(phase: Phase) -> Control {
    watching(move |control, status| {
        if status.phase == phase {
            control.cancel();
        }
    })
}

/// Abgeschlossener Crawl mit einer HTML-Seite, gespeichertem Quelltext und Antwort-Header.
pub struct Crawl {
    pub path: PathBuf,
    pub id: CrawlId,
}

impl Crawl {
    pub fn new(dir: &Path, seed: u64, start: &str) -> Self {
        Self::with_config(dir, seed, start, |_| {})
    }

    pub fn with_config(
        dir: &Path,
        seed: u64,
        start: &str,
        change: impl FnOnce(&mut CrawlConfig),
    ) -> Self {
        let created = at("2026-12-01T08:00:00Z");
        let id = SeededIds::new(seed).new_crawl_id(created);
        let mut config = CrawlConfig::default();
        config.extraction.store_html = true;
        config.extraction.http_headers = true;
        change(&mut config);
        let path = dir.join(format!("{id}.ospider"));
        let init = CrawlInit {
            crawl_id: id,
            mode: CrawlMode::Spider,
            start_url: Some(start.into()),
            list_source: None,
            project: String::new(),
            name: format!("Crawl {seed}"),
            config,
            created_at: created,
        };
        let file = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
        file.conn()
            .execute_batch(&format!(
                "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length,
                                   content_class, content_type, status_code, status, title_1)
                 VALUES (1, '{start}', '{start}', '{start}', 1, 'done', 'start', 0, 20, 'HTML', 'text/html', 200, 'OK', 'Titel');
                 INSERT INTO http_headers VALUES (1, 'response', 0, 'Content-Type', 'text/html');"
            ))
            .unwrap();
        for (key, value) in [
            ("started_at", "2026-12-01T08:00:00.000Z"),
            ("ended_at", "2026-12-01T08:10:00.000Z"),
            ("heartbeat_at", "2026-12-01T08:10:00.000Z"),
            ("end_reason", "queue_empty"),
            ("state", "Completed"),
        ] {
            file.set_meta(key, value).unwrap();
        }
        file.checkpoint_and_truncate().unwrap();
        drop(file);
        let crawl = Self { path, id };
        crawl.set_html(&noise(seed));
        crawl
    }

    pub fn set_html(&self, html: &str) {
        let hex: String = html.bytes().map(|b| format!("{b:02x}")).collect();
        self.edit(&format!(
            "INSERT OR REPLACE INTO page_html (url_id, encoding, body, compression, body_bytes, truncated)
             VALUES (1, 'UTF-8', X'{hex}', 'none', {}, 0)",
            html.len()
        ));
    }

    pub fn edit(&self, sql: &str) {
        let file = CrawlFile::open(&self.path, OpenMode::ReadWrite).unwrap();
        file.conn().execute_batch(sql).unwrap();
        file.checkpoint_and_truncate().unwrap();
    }

    pub fn set_meta(&self, key: &str, value: &str) {
        let file = CrawlFile::open(&self.path, OpenMode::ReadWrite).unwrap();
        file.set_meta(key, value).unwrap();
        file.checkpoint_and_truncate().unwrap();
    }

    pub fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.path).unwrap()
    }
}

/// Kaum packbarer Quelltext, damit die Kopie viele Teile hat.
pub fn noise(seed: u64) -> String {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut html = String::from("<html><body>");
    for _ in 0..6_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        html.push_str(&format!("{x:016x}"));
    }
    html.push_str("</body></html>");
    html
}

//! Eigener Testserver und Aufbau der unabhängigen Abnahmetests zum Sendeablauf (Kapitel 12). Der Server bildet Abschnitt F aus der
//! Spec nach, spricht HTTP/1.1 über einen einfachen Socket und hält jede Anfrage vollständig fest: Kopfzeilen und Rumpf lassen
//! sich so Feld für Feld prüfen. Er teilt keinen Code mit `os_testsite::mocks::evnxt`.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use os_fetch::MemorySecretStore;
use os_integrations::evnxt::{
    ConsentSource, Control, Environment, Evnxt, EvnxtConnection, EvnxtKey, FlowClock, Halt, Phase,
    ResumeOrder, SendError, SendOrder, SendOutcome, SendStatus,
};
use os_integrations::{ApiCtx, BoxFuture};
use os_model::time::{IdSource, SeededIds};
use os_model::{Clock, CrawlConfig, CrawlId, CrawlMode, Timestamp};
use os_store::share::{build_copy, CopyRequest};
use os_store::{CrawlFile, CrawlInit, StorageProfile};
use os_testsite::mocks::evnxt::sha256_hex;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

pub const KEY: &str = "evx-pruef-schluessel-7Qm4Zt9Lw2";
pub const KEY_NEW: &str = "evx-pruef-nachfolger-5Hc8Rn3Vb6";
pub const KEY_OTHER: &str = "evx-pruef-fremdkonto-1Xk6Dy0Pg4";
pub const ACCOUNT: &str = "konto-1";
pub const OTHER_ACCOUNT: &str = "konto-2";
pub const SITE: &str = "website-1";
pub const PART: u64 = 64 * 1024;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Kein Test hängt ewig: nach dieser echten Zeit gilt er als gescheitert.
pub async fn within<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(120), future)
        .await
        .expect("Vorgang endet nicht")
}

// ---------------------------------------------------------------------------------------------------------------
// Simulierte Zeit

type SleepHook = Box<dyn FnMut(Duration) + Send>;

struct Time {
    start: Timestamp,
    elapsed: Mutex<Duration>,
    hook: Mutex<Option<SleepHook>>,
}

/// Uhr, die beim Warten sofort vorspringt.
#[derive(Clone)]
pub struct SimClock(Arc<Time>);

impl SimClock {
    pub fn new() -> Self {
        Self(Arc::new(Time {
            start: Timestamp::from_db("2026-12-22T12:00:00.000Z").unwrap(),
            elapsed: Mutex::default(),
            hook: Mutex::default(),
        }))
    }
    pub fn advance(&self, by: Duration) {
        *lock(&self.0.elapsed) += by;
    }
    /// Wird bei jedem Warten aufgerufen.
    pub fn on_sleep(&self, hook: impl FnMut(Duration) + Send + 'static) {
        *lock(&self.0.hook) = Some(Box::new(hook));
    }
}

impl Clock for SimClock {
    fn now(&self) -> Timestamp {
        self.0.start.plus(self.monotonic())
    }
    fn monotonic(&self) -> Duration {
        *lock(&self.0.elapsed)
    }
}

impl FlowClock for SimClock {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let clock = self.clone();
        Box::pin(async move {
            let hook = lock(&clock.0.hook).take();
            if let Some(mut hook) = hook {
                hook(duration);
                lock(&clock.0.hook).get_or_insert(hook);
            }
            // Ein echter Umlauf, damit andere Aufgaben und ein Abbruch drankommen.
            tokio::time::sleep(Duration::from_millis(1)).await;
            clock.advance(duration);
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Testserver

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Ep {
    Account,
    Announce,
    Part,
    Status,
    Complete,
    Abort,
    Other,
}

/// Eine empfangene Anfrage.
#[derive(Debug, Clone)]
pub struct Seen {
    pub ep: Ep,
    pub method: String,
    pub path: String,
    /// Namen klein.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Upload- bzw. Website-Kennung aus dem Pfad.
    pub id: String,
    pub part: u32,
    /// Simulierte Zeit.
    pub at: Duration,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

/// Was der Server statt der normalen Antwort tut.
#[derive(Clone)]
pub enum Act {
    /// Verbindung ohne Wirkung und ohne Antwort beenden.
    DropBefore,
    /// Ausführen, aber die Antwort geht verloren.
    DropAfter,
    /// Vor der Ausführung anhalten, bis [`Server::release`].
    PauseBefore,
    /// Nach der Ausführung, vor der Antwort anhalten.
    PauseAfter,
    /// Feste Antwort: Status, Fehlercode, Felder, Kopfzeilen.
    Fail(u16, &'static str, Value, Vec<(&'static str, String)>),
    /// Vorgegebener JSON-Rumpf, unverändert.
    Raw(u16, String),
    /// Antwort eines Zwischensystems ohne JSON.
    Plain(u16),
    Redirect(u16, String),
    /// Ab jetzt nimmt der Dienst so lange (simuliert) keine Anfrage an.
    Outage(Duration),
    /// Schlüssel widerrufen; diese Anfrage erhält schon 401.
    Revoke,
    /// Der Upload ist verfallen.
    Expire,
    /// Der Dienst kennt den Upload nicht mehr.
    Vanish,
}

type Condition = Box<dyn Fn(usize, &Seen) -> bool + Send>;

struct Fault {
    when: Condition,
    times: usize,
    act: Act,
}

#[derive(Debug, Clone)]
pub struct Upload {
    pub id: String,
    pub account: String,
    pub website: String,
    pub idempotency: String,
    pub request: Value,
    pub state: String,
    pub parts: BTreeMap<u32, Vec<u8>>,
    pub removed: bool,
    pub report_url: Option<String>,
}

impl Upload {
    fn total(&self, part: u64) -> u32 {
        self.request["size_bytes"].as_u64().unwrap().div_ceil(part) as u32
    }
    pub fn file(&self) -> Vec<u8> {
        self.parts.values().flatten().copied().collect()
    }
    pub fn transferred(&self) -> bool {
        ["received", "processing", "ready", "failed"].contains(&self.state.as_str())
    }
    /// „Derselbe Crawl“ nach „Zählung im Einzelnen“.
    fn crawl(&self) -> (Value, Value, String) {
        let m = &self.request["manifest"];
        let second = m["started_at"].as_str().unwrap_or("")[..19].to_string();
        (m["crawl_id"].clone(), m["start_url"].clone(), second)
    }
}

#[derive(Clone)]
pub struct Site {
    pub id: String,
    pub domain: String,
    pub allowed: bool,
    pub quota: Option<(u64, u64)>,
}

pub struct Book {
    pub requests: Vec<Seen>,
    /// Zeitpunkte der Verbindungen während eines Ausfalls.
    pub refused: Vec<Duration>,
    faults: Vec<Fault>,
    pub uploads: Vec<Upload>,
    pub sites: Vec<Site>,
    pub other_sites: Vec<Site>,
    pub scopes: Vec<&'static str>,
    pub account_name: String,
    pub part_bytes: u64,
    pub max_bytes: u64,
    pub max_unpacked: u64,
    down_until: Duration,
    revoked: BTreeSet<String>,
    /// Zustände, die jede F4-Anfrage der Reihe nach setzt.
    pub script: VecDeque<String>,
    /// Verstöße gegen Abschnitt F in den Anfragen der App.
    pub violations: Vec<String>,
}

struct Shared {
    clock: SimClock,
    book: Mutex<Book>,
    paused: Notify,
    released: Notify,
}

#[derive(Clone)]
pub struct Server {
    shared: Arc<Shared>,
    pub base: String,
}

impl Server {
    pub async fn start(clock: SimClock) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let shared = Arc::new(Shared {
            clock,
            book: Mutex::new(Book {
                requests: vec![],
                refused: vec![],
                faults: vec![],
                uploads: vec![],
                sites: vec![Site {
                    id: SITE.into(),
                    domain: "example.org".into(),
                    allowed: true,
                    quota: Some((0, 10)),
                }],
                other_sites: vec![Site {
                    id: "website-fremd".into(),
                    domain: "example.org".into(),
                    allowed: true,
                    quota: None,
                }],
                scopes: vec!["crawl:read", "crawl:write"],
                account_name: "Prüfkonto".into(),
                part_bytes: PART,
                max_bytes: 1 << 40,
                max_unpacked: 1 << 40,
                down_until: Duration::ZERO,
                revoked: BTreeSet::new(),
                script: VecDeque::new(),
                violations: vec![],
            }),
            paused: Notify::new(),
            released: Notify::new(),
        });
        let accept = shared.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let shared = accept.clone();
                tokio::spawn(async move {
                    let _ = serve(&shared, stream).await;
                });
            }
        });
        Server { shared, base }
    }

    pub fn book(&self) -> MutexGuard<'_, Book> {
        lock(&self.shared.book)
    }

    /// `when` erhält die laufende Nummer der Anfrage (ab 0) und die Anfrage.
    pub fn fault(
        &self,
        times: usize,
        act: Act,
        when: impl Fn(usize, &Seen) -> bool + Send + 'static,
    ) {
        self.book().faults.push(Fault {
            when: Box::new(when),
            times,
            act,
        });
    }

    pub fn fault_at(&self, index: usize, act: Act) {
        let start = self.book().requests.len();
        self.fault(1, act, move |n, _| n == start + index);
    }

    pub fn fault_on(&self, ep: Ep, times: usize, act: Act) {
        self.fault(times, act, move |_, s| s.ep == ep);
    }

    pub fn clear_faults(&self) {
        self.book().faults.clear();
    }

    /// Wartet, bis eine Anfrage nach `PauseBefore` oder `PauseAfter` steht.
    pub async fn paused(&self) {
        within(self.shared.paused.notified()).await;
    }

    pub fn release(&self) {
        self.shared.released.notify_one();
    }

    pub fn count(&self, ep: Ep) -> usize {
        self.book().requests.iter().filter(|r| r.ep == ep).count()
    }

    pub fn seen(&self, ep: Ep) -> Vec<Seen> {
        self.book()
            .requests
            .iter()
            .filter(|r| r.ep == ep)
            .cloned()
            .collect()
    }

    pub fn total(&self) -> usize {
        self.book().requests.len()
    }

    /// Wie oft jeder Teil gesendet wurde.
    pub fn puts(&self) -> BTreeMap<(String, u32), usize> {
        let mut puts = BTreeMap::new();
        for r in self.seen(Ep::Part) {
            *puts.entry((r.id, r.part)).or_default() += 1;
        }
        puts
    }

    pub fn completed(&self) -> Vec<Upload> {
        self.book()
            .uploads
            .iter()
            .filter(|u| u.transferred())
            .cloned()
            .collect()
    }

    /// Verbrauch der Website nach „Zählung im Einzelnen“.
    pub fn used(&self) -> u64 {
        self.book().used(ACCOUNT, SITE)
    }

    pub fn used_at(&self, website: &str) -> u64 {
        self.book().used(ACCOUNT, website)
    }

    pub fn set_state(&self, id: &str, state: &str) {
        self.book().set_state(id, state);
    }

    pub fn revoke(&self, key: &str) {
        self.book().revoked.insert(key.into());
    }

    /// Alle Anfragen hielten sich an Abschnitt F, und der Schlüssel stand nur im vorgesehenen Header.
    pub fn assert_contract(&self) {
        let book = self.book();
        assert!(book.violations.is_empty(), "{:#?}", book.violations);
    }
}

impl Book {
    fn used(&self, account: &str, website: &str) -> u64 {
        let counted = self
            .uploads
            .iter()
            .filter(|u| u.account == account && u.website == website)
            .filter(|u| u.transferred() && u.state != "failed")
            .map(|u| format!("{:?}", u.crawl()))
            .collect::<BTreeSet<_>>()
            .len() as u64;
        let base = self
            .sites
            .iter()
            .find(|s| s.id == website)
            .and_then(|s| s.quota)
            .map_or(0, |q| q.0);
        base + counted
    }

    fn set_state(&mut self, id: &str, state: &str) {
        let i = self.uploads.iter().position(|u| u.id == id).unwrap();
        self.uploads[i].state = state.into();
        if state == "ready" {
            self.uploads[i].report_url = Some(format!("https://evnxt.de/auswertung/{id}"));
            let crawl = self.uploads[i].crawl();
            let website = self.uploads[i].website.clone();
            for (j, other) in self.uploads.iter_mut().enumerate() {
                let same = other.website == website && other.crawl() == crawl;
                if j != i && same && other.transferred() {
                    other.removed = true;
                }
            }
        }
    }

    fn status(&self, u: &Upload) -> Value {
        let total = u.total(self.part_bytes);
        // Wie der Dienst: Nach dem Abschluss sind `confirmed_parts` leer und `next_part` `null`.
        let open = u.state == "announced";
        let confirmed: Vec<u32> = u.parts.keys().copied().filter(|_| open).collect();
        json!({
            "upload_id": u.id, "website_id": u.website, "state": u.state, "part_bytes": self.part_bytes,
            "parts": total, "confirmed_parts": confirmed,
            "next_part": (1..=total).find(|n| open && !u.parts.contains_key(n)),
            "expires_at": "2026-12-23T12:00:00+00:00",
            "reason": (u.state == "failed").then_some("processing_failed"),
            "message": (u.state == "failed").then_some("Verarbeitung gescheitert"),
            "report_url": u.report_url, "kuenftiges_feld": {"a": 1},
        })
    }

    fn answer(&mut self, seen: &Seen) -> Reply {
        let key = seen
            .header("authorization")
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or("")
            .to_string();
        let account = match key.as_str() {
            k if self.revoked.contains(k) => {
                return Reply::error(401, "key_revoked", json!({}));
            }
            KEY | KEY_NEW => ACCOUNT,
            KEY_OTHER => OTHER_ACCOUNT,
            _ => return Reply::error(401, "unauthenticated", json!({})),
        };
        if seen.ep == Ep::Account {
            let sites = if account == ACCOUNT {
                &self.sites
            } else {
                &self.other_sites
            };
            let sites: Vec<Value> = sites
                .iter()
                .map(|s| {
                    let mut site = json!({
                        "id": s.id, "name": s.domain, "domain": s.domain, "uploads_allowed": s.allowed
                    });
                    if let Some((_, limit)) = s.quota {
                        site["quota"] = json!({
                            "used": self.used(account, &s.id), "limit": limit,
                            "unit": "uploads_per_month", "renews_at": "2027-01-01T00:00:00+01:00"
                        });
                    }
                    site
                })
                .collect();
            return Reply::data(
                200,
                json!({
                    "account": {"id": account, "name": self.account_name},
                    "scopes": self.scopes,
                    "websites": sites,
                    "uploads": {
                        "max_bytes": self.max_bytes, "max_unpacked_bytes": self.max_unpacked,
                        "part_bytes": self.part_bytes
                    }
                }),
            );
        }
        if !self.scopes.contains(&"crawl:write") {
            return Reply::error(
                403,
                "insufficient_scope",
                json!({"required_scope": "crawl:write"}),
            );
        }
        if seen.ep == Ep::Announce {
            return self.announce(account, seen);
        }
        let Some(i) = self
            .uploads
            .iter()
            .position(|u| u.id == seen.id && u.account == account && !u.removed)
        else {
            return Reply::error(404, "not_found", json!({}));
        };
        let state = self.uploads[i].state.clone();
        let wrong_state = Reply::error(409, "invalid_state", json!({ "state": state }));
        match seen.ep {
            Ep::Part => {
                if state != "announced" {
                    return wrong_state;
                }
                if seen.header("x-part-sha256") != Some(sha256_hex([&seen.body[..]]).as_str()) {
                    return Reply::error(422, "part_checksum_mismatch", json!({}));
                }
                self.uploads[i].parts.insert(seen.part, seen.body.clone());
            }
            Ep::Status => {
                if let Some(next) = self.script.pop_front() {
                    let id = self.uploads[i].id.clone();
                    self.set_state(&id, &next);
                }
            }
            Ep::Complete if self.uploads[i].transferred() => {}
            Ep::Complete => {
                if state != "announced" {
                    return wrong_state;
                }
                let u = &self.uploads[i];
                if u.parts.len() as u32 != u.total(self.part_bytes) {
                    return Reply::error(409, "parts_missing", json!({}));
                }
                let file = u.file();
                if u.request["size_bytes"] != file.len()
                    || u.request["sha256"] != sha256_hex([&file[..]])
                {
                    return Reply::error(422, "checksum_mismatch", json!({}));
                }
                self.uploads[i].state = "received".into();
            }
            Ep::Abort if self.uploads[i].transferred() => {
                return Reply::error(409, "already_completed", json!({}))
            }
            Ep::Abort => self.uploads[i].state = "aborted".into(),
            _ => return Reply::error(404, "not_found", json!({})),
        }
        Reply::data(200, self.status(&self.uploads[i]))
    }

    fn announce(&mut self, account: &str, seen: &Seen) -> Reply {
        let request = seen.json();
        let idempotency = seen.header("idempotency-key").unwrap_or("").to_string();
        if let Some(u) = self
            .uploads
            .iter()
            .find(|u| u.account == account && u.idempotency == idempotency)
        {
            return if u.request == request && u.website == seen.id {
                Reply::data(201, self.status(u))
            } else {
                Reply::error(409, "idempotency_mismatch", json!({}))
            };
        }
        let new = Upload {
            id: format!("up-{}", self.uploads.len() + 1),
            account: account.into(),
            website: seen.id.clone(),
            idempotency,
            request,
            state: "announced".into(),
            parts: BTreeMap::new(),
            removed: false,
            report_url: None,
        };
        let same_site = |u: &&Upload| u.account == account && u.website == seen.id;
        if let Some(u) = self.uploads.iter().filter(same_site).find(|u| {
            u.transferred()
                && u.state != "failed"
                && !u.removed
                && u.request["content_sha256"] == new.request["content_sha256"]
        }) {
            return Reply::error(
                409,
                "already_exists",
                json!({"upload_id": u.id, "state": u.state, "report_url": u.report_url}),
            );
        }
        let counted = self
            .uploads
            .iter()
            .filter(same_site)
            .any(|u| u.transferred() && u.state != "failed" && u.crawl() == new.crawl());
        let limit = self
            .sites
            .iter()
            .find(|s| s.id == seen.id)
            .and_then(|s| s.quota)
            .map(|q| q.1);
        if !counted && limit.is_some_and(|l| self.used(account, &seen.id) >= l) {
            return Reply::error(
                402,
                "quota_exhausted",
                json!({"renews_at": "2027-01-01T00:00:00+01:00"}),
            );
        }
        self.uploads.push(new);
        Reply::data(201, self.status(self.uploads.last().unwrap()))
    }

    /// Prüft die Form der Anfrage gegen Abschnitt F.
    fn check(&mut self, s: &Seen) {
        let mut bad = |text: String| {
            self.violations
                .push(format!("{} {}: {text}", s.method, s.path))
        };
        let bearer = s
            .header("authorization")
            .and_then(|v| v.strip_prefix("Bearer "));
        if bearer.is_none() {
            bad("ohne Authorization: Bearer".into());
        }
        for key in [KEY, KEY_NEW, KEY_OTHER] {
            let in_headers = s
                .headers
                .iter()
                .any(|(n, v)| n != "authorization" && v.contains(key));
            let in_body = s.body.windows(key.len()).any(|w| w == key.as_bytes());
            if in_headers || in_body || s.path.contains(key) {
                bad("Schlüssel außerhalb des Authorization-Headers".into());
            }
        }
        for (name, _) in &s.headers {
            if ["cookie", "referer", "x-api-key"].contains(&name.as_str()) {
                bad(format!("unerwarteter Header {name}"));
            }
        }
        match s.ep {
            Ep::Announce => {
                if !s
                    .header("content-type")
                    .is_some_and(|c| c.starts_with("application/json"))
                {
                    bad("Content-Type".into());
                }
                let key = s.header("idempotency-key").unwrap_or("");
                let uuid = key.len() == 36
                    && key.split('-').map(str::len).eq([8usize, 4, 4, 4, 12])
                    && key.chars().all(|c| c == '-' || c.is_ascii_hexdigit());
                if !uuid {
                    bad(format!("Idempotency-Key {key:?}"));
                }
                let body: Value = serde_json::from_slice(&s.body).unwrap_or(Value::Null);
                let keys = |v: &Value| -> BTreeSet<String> {
                    v.as_object()
                        .map(|o| o.keys().cloned().collect())
                        .unwrap_or_default()
                };
                let expected = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
                let top: BTreeSet<String> = expected(&[
                    "encoding",
                    "unpacked_bytes",
                    "size_bytes",
                    "sha256",
                    "content_sha256",
                    "scope",
                    "manifest",
                ]);
                let manifest: BTreeSet<String> = expected(&[
                    "format",
                    "read_api_version",
                    "schema_version",
                    "app_version",
                    "crawl_id",
                    "start_url",
                    "final_url",
                    "started_at",
                    "finished_at",
                    "url_count",
                    "state",
                ]);
                // Weitere Felder wären Daten, die die Spec nicht nennt.
                if keys(&body) != top || keys(&body["manifest"]) != manifest {
                    bad(format!(
                        "Felder {:?} / {:?}",
                        keys(&body),
                        keys(&body["manifest"])
                    ));
                }
                for name in ["sha256", "content_sha256"] {
                    let v = body[name].as_str().unwrap_or("");
                    if v.len() != 64
                        || !v
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    {
                        bad(format!("{name} = {v:?}"));
                    }
                }
            }
            Ep::Part => {
                if s.header("content-type") != Some("application/octet-stream") {
                    bad("Content-Type".into());
                }
                if s.header("x-part-sha256") != Some(sha256_hex([&s.body[..]]).as_str()) {
                    bad("X-Part-SHA256 passt nicht zum Rumpf".into());
                }
                let part = self.part_bytes;
                let expected = self
                    .uploads
                    .iter()
                    .find(|u| u.id == s.id)
                    .and_then(|u| u.request["size_bytes"].as_u64())
                    .map(|size| {
                        part.min(size.saturating_sub(part * u64::from(s.part.saturating_sub(1))))
                    });
                if expected.is_some_and(|e| e != s.body.len() as u64) {
                    self.violations.push(format!(
                        "Teil {} hat {} statt {expected:?} Bytes",
                        s.part,
                        s.body.len()
                    ));
                }
            }
            Ep::Other => bad("unbekannter Endpunkt".into()),
            _ => {
                if !s.body.is_empty() {
                    bad("Rumpf ohne Bedeutung".into());
                }
            }
        }
    }
}

enum Reply {
    Answer(u16, Vec<(String, String)>, Vec<u8>),
    Drop,
}

impl Reply {
    fn data(status: u16, value: Value) -> Self {
        Self::json(status, json!({ "data": value }))
    }
    fn error(status: u16, code: &str, fields: Value) -> Self {
        Self::json(
            status,
            json!({"error": {"code": code, "message": format!("Meldung zu {code}"), "fields": fields}}),
        )
    }
    fn json(status: u16, value: Value) -> Self {
        Reply::Answer(
            status,
            vec![("Content-Type".into(), "application/json".into())],
            serde_json::to_vec(&value).unwrap(),
        )
    }
}

fn route(method: &str, path: &str) -> (Ep, String, u32) {
    let segments: Vec<&str> = path
        .strip_prefix("/api/v1/")
        .unwrap_or("")
        .split('/')
        .collect();
    let to = |ep, id: &str, part: &str| (ep, id.to_string(), part.parse().unwrap_or(0));
    match (method, segments.as_slice()) {
        ("GET", ["account"]) => to(Ep::Account, "", ""),
        ("POST", ["websites", id, "crawl-uploads"]) => to(Ep::Announce, id, ""),
        ("PUT", ["crawl-uploads", id, "parts", n]) => to(Ep::Part, id, n),
        ("GET", ["crawl-uploads", id]) => to(Ep::Status, id, ""),
        ("POST", ["crawl-uploads", id, "complete"]) => to(Ep::Complete, id, ""),
        ("DELETE", ["crawl-uploads", id]) => to(Ep::Abort, id, ""),
        _ => to(Ep::Other, "", ""),
    }
}

async fn read_request(stream: &mut TcpStream, at: Duration) -> std::io::Result<Option<Seen>> {
    let mut data = Vec::new();
    let mut chunk = vec![0; 64 * 1024];
    let end = loop {
        if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        match stream.read(&mut chunk).await? {
            0 => return Ok(None),
            n => data.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let mut body = data.split_off(end + 4);
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, path) = (
        first.next().unwrap_or("").to_string(),
        first.next().unwrap_or("").to_string(),
    );
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let length: usize = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    while body.len() < length {
        match stream.read(&mut chunk).await? {
            0 => return Ok(None),
            n => body.extend_from_slice(&chunk[..n]),
        }
    }
    let (ep, id, part) = route(&method, &path);
    Ok(Some(Seen {
        ep,
        method,
        path,
        headers,
        body,
        id,
        part,
        at,
    }))
}

async fn serve(shared: &Shared, mut stream: TcpStream) -> std::io::Result<()> {
    let now = shared.clock.monotonic();
    {
        let mut book = lock(&shared.book);
        if now < book.down_until {
            book.refused.push(now);
            return Ok(());
        }
    }
    let Some(seen) = read_request(&mut stream, now).await? else {
        return Ok(());
    };
    let act = {
        let mut book = lock(&shared.book);
        let index = book.requests.len();
        book.check(&seen);
        book.requests.push(seen.clone());
        let hit = book.faults.iter().position(|f| (f.when)(index, &seen));
        hit.map(|i| {
            let act = book.faults[i].act.clone();
            book.faults[i].times -= 1;
            if book.faults[i].times == 0 {
                book.faults.remove(i);
            }
            act
        })
    };
    let answer = || lock(&shared.book).answer(&seen);
    let reply = match act {
        None => answer(),
        Some(Act::DropBefore) => Reply::Drop,
        Some(Act::DropAfter) => {
            answer();
            Reply::Drop
        }
        Some(Act::PauseBefore) => {
            shared.paused.notify_one();
            shared.released.notified().await;
            answer()
        }
        Some(Act::PauseAfter) => {
            let reply = answer();
            shared.paused.notify_one();
            shared.released.notified().await;
            reply
        }
        Some(Act::Fail(status, code, fields, headers)) => {
            match Reply::error(status, code, fields) {
                Reply::Answer(status, mut all, body) => {
                    all.extend(headers.into_iter().map(|(n, v)| (n.to_string(), v)));
                    Reply::Answer(status, all, body)
                }
                other => other,
            }
        }
        Some(Act::Raw(status, body)) => Reply::Answer(
            status,
            vec![("Content-Type".into(), "application/json".into())],
            body.into_bytes(),
        ),
        Some(Act::Plain(status)) => {
            Reply::Answer(status, vec![], b"<html>Zwischensystem</html>".to_vec())
        }
        Some(Act::Redirect(status, to)) => {
            Reply::Answer(status, vec![("Location".into(), to)], vec![])
        }
        Some(Act::Outage(time)) => {
            lock(&shared.book).down_until = now + time;
            Reply::Drop
        }
        Some(Act::Revoke) => {
            let key = seen
                .header("authorization")
                .and_then(|v| v.strip_prefix("Bearer "))
                .unwrap_or("")
                .to_string();
            lock(&shared.book).revoked.insert(key);
            answer()
        }
        Some(Act::Expire) => {
            lock(&shared.book).set_state(&seen.id, "expired");
            answer()
        }
        Some(Act::Vanish) => {
            for u in lock(&shared.book).uploads.iter_mut() {
                if u.id == seen.id {
                    u.removed = true;
                    u.state = "expired".into();
                }
            }
            answer()
        }
    };
    let Reply::Answer(status, headers, body) = reply else {
        return Ok(());
    };
    let mut head = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(&body).await?;
    stream.shutdown().await
}

/// Ein fremder Host: zählt Verbindungen und hält fest, was ankam.
pub struct Trap {
    pub address: std::net::SocketAddr,
    pub hits: Arc<AtomicUsize>,
}

impl Trap {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            while listener.accept().await.is_ok() {
                counter.fetch_add(1, Ordering::SeqCst);
            }
        });
        Trap { address, hits }
    }
    pub fn count(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Crawl und App-Seite

/// Vorlage einer Crawl-Datei.
#[derive(Clone)]
pub struct Recipe {
    pub seed: u64,
    pub start_url: String,
    pub config: CrawlConfig,
    /// Zusätzliches SQL nach dem Aufbau.
    pub sql: String,
    /// Größe des nicht komprimierbaren Quelltexts der zweiten Seite.
    pub bulk: usize,
}

impl Default for Recipe {
    fn default() -> Self {
        Recipe {
            seed: 1,
            start_url: "https://example.org/".into(),
            config: CrawlConfig::default(),
            sql: String::new(),
            bulk: 5 * PART as usize,
        }
    }
}

pub fn write_crawl(file: &Path, recipe: &Recipe) -> CrawlId {
    let created_at = Timestamp::from_db("2026-12-01T10:00:00.000Z").unwrap();
    let crawl_id = SeededIds::new(recipe.seed).new_crawl_id(created_at);
    let crawl = CrawlFile::create(
        file,
        &CrawlInit {
            crawl_id,
            mode: CrawlMode::Spider,
            start_url: Some(recipe.start_url.clone()),
            list_source: None,
            project: "Projekt Vertraulich".into(),
            name: "Crawl Vertraulich".into(),
            config: recipe.config.clone(),
            created_at,
        },
        StorageProfile::default(),
    )
    .unwrap();
    for (key, value) in [
        ("state", "Completed"),
        ("end_reason", "queue_empty"),
        ("started_at", "2026-12-01T10:00:01.250Z"),
        ("ended_at", "2026-12-01T10:05:02.500Z"),
        ("heartbeat_at", "2026-12-01T10:05:02.000Z"),
        ("owner_kind", "app"),
        ("owner_pid", ""),
    ] {
        crawl.set_meta(key, value).unwrap();
    }
    let c = crawl.conn();
    let start = &recipe.start_url;
    c.execute_batch(&format!(
        "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,crawl_depth,folder_depth,url_length,
             status_code,status,content_type,content_class,title_1)
         VALUES (1,'{start}','{start}','{0}',1,'done','start',0,0,20,200,'OK','text/html','HTML','Start'),
                (2,'{start}b','{start}b','{0}',1,'done','link',1,0,21,200,'OK','text/html','HTML','B');
         INSERT INTO http_headers VALUES (1,'response',0,'Content-Type','text/html'),(2,'response',0,'Content-Type','text/html');
         INSERT INTO page_html(url_id,encoding,body,compression) VALUES (1,'UTF-8',CAST('<html>Start</html>' AS BLOB),'none');",
        start.trim_end_matches('/')
    ))
    .unwrap();
    // Fester, nicht komprimierbarer Inhalt.
    let mut state = 0x9E37_79B9_7F4A_7C15_u64 ^ recipe.seed;
    let noise: Vec<u8> = (0..recipe.bulk)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect();
    c.execute(
        "INSERT INTO page_html(url_id,encoding,body,compression) VALUES (2,'UTF-8',?1,'none')",
        [noise],
    )
    .unwrap();
    c.execute_batch(&recipe.sql).unwrap();
    crawl_id
}

/// Ändert eine Crawl-Datei und schließt sie wieder.
pub fn edit_crawl(file: &Path, sql: &str) {
    let crawl = CrawlFile::open(file, os_store::OpenMode::ReadWrite).unwrap();
    crawl.conn().execute_batch(sql).unwrap();
    crawl.checkpoint_and_truncate().unwrap();
}

/// Ein Rechner mit Crawl-Ordner, Crawl-Datei und Einwilligung.
pub struct World {
    pub dir: tempfile::TempDir,
    pub root: PathBuf,
    pub file: PathBuf,
    pub crawl_id: CrawlId,
    pub clock: SimClock,
    pub server: Server,
    pub builds: Arc<AtomicUsize>,
    pub evnxt: Evnxt,
}

impl World {
    pub async fn new() -> Self {
        Self::with(Recipe::default()).await
    }

    pub async fn with(recipe: Recipe) -> Self {
        let clock = SimClock::new();
        let server = Server::start(clock.clone()).await;
        Self::joining(recipe, clock, server)
    }

    /// Weiterer Rechner am selben Dienst.
    pub fn joining(recipe: Recipe, clock: SimClock, server: Server) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("crawls");
        let file = root.join("a.ospider");
        let crawl_id = write_crawl(&file, &recipe);
        let builds = Arc::new(AtomicUsize::new(0));
        let evnxt = open_evnxt(&root, &clock, &builds, u64::MAX / 4);
        evnxt.consent().grant(ACCOUNT, clock.now()).unwrap();
        World {
            dir,
            root,
            file,
            crawl_id,
            clock,
            server,
            builds,
            evnxt,
        }
    }

    /// Neue Instanz, wie nach einem Neustart oder in einem zweiten Prozess.
    pub fn reopen(&self) -> Evnxt {
        open_evnxt(&self.root, &self.clock, &self.builds, u64::MAX / 4)
    }

    pub fn order(&self) -> SendOrder {
        SendOrder {
            file: self.file.clone(),
            account_id: ACCOUNT.into(),
            website_id: SITE.into(),
            secrets: vec![],
            confirmed: BTreeSet::new(),
            ask_about_cookies: false,
            consent: ConsentSource::Stored,
            wait_if_busy: false,
            max_halt: None,
        }
    }

    pub fn resume_order(&self) -> ResumeOrder {
        ResumeOrder {
            crawl_id: self.crawl_id,
            website_id: SITE.into(),
            consent: ConsentSource::Stored,
            max_halt: None,
            rebuild: None,
        }
    }

    pub fn connect(&self, key: &str) -> EvnxtConnection {
        connect(&self.server.base, key)
    }

    pub async fn send(&self) -> Result<SendOutcome, SendError> {
        self.send_order(self.order(), &Control::default()).await
    }

    pub async fn send_order(
        &self,
        order: SendOrder,
        control: &Control,
    ) -> Result<SendOutcome, SendError> {
        within(self.evnxt.send(&self.connect(KEY), order, control)).await
    }

    /// Bringt den Vorgang nach zwei bestätigten Teilen in den Zustand „angehalten“: Der Dienst ist weg, die Geduld ist null.
    pub async fn halted(&self) {
        self.server
            .fault(1, Act::Outage(Duration::from_secs(3000)), |_, s| {
                s.ep == Ep::Part && s.part == 3
            });
        let mut order = self.order();
        order.max_halt = Some(Duration::ZERO);
        let result = self.send_order(order, &Control::default()).await;
        assert!(matches!(result, Err(SendError::Halted(_))), "{result:?}");
        assert_eq!(self.packages().len(), 1);
        self.clock.advance(Duration::from_secs(3600));
    }

    pub fn used(&self) -> u64 {
        self.server.used()
    }

    /// Dateien im Temp-Bereich.
    pub fn packages(&self) -> Vec<PathBuf> {
        files(&self.root.join(".evnxt").join("tmp"))
    }

    /// Weder im Temp-Bereich noch sonstwo liegt etwas von einer Kopie.
    pub fn assert_no_leftovers(&self) {
        assert_eq!(self.packages(), Vec::<PathBuf>::new(), "Temp-Bereich");
        for file in files(self.dir.path()) {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let known = name.starts_with(".registry.sqlite")
                || name.ends_with(".ospider")
                || file.starts_with(self.root.join(".evnxt"));
            assert!(known, "unerwartete Datei {}", file.display());
            assert!(
                !name.contains(&self.crawl_id.to_string()),
                "Rest eines Vorgangs: {}",
                file.display()
            );
        }
    }

    /// Genau ein übertragener Upload, unversehrt und einmal gezählt; die Anfragen hielten den Vertrag ein.
    pub fn assert_delivered_once(&self) {
        self.server.assert_contract();
        let completed = self.server.completed();
        assert_eq!(completed.len(), 1, "übertragene Uploads");
        let file = completed[0].file();
        assert_eq!(completed[0].request["size_bytes"], file.len());
        assert_eq!(completed[0].request["sha256"], sha256_hex([&file[..]]));
        assert_eq!(self.used(), 1, "Kontingent");
        self.assert_no_leftovers();
    }
}

pub fn open_evnxt(root: &Path, clock: &SimClock, builds: &Arc<AtomicUsize>, free: u64) -> Evnxt {
    let builds = builds.clone();
    Evnxt::with_environment(
        root,
        Environment {
            clock: Arc::new(clock.clone()),
            free_space: Arc::new(move |_: &Path| Ok(free)),
            build: Arc::new(move |request: &CopyRequest<'_>| {
                builds.fetch_add(1, Ordering::SeqCst);
                build_copy(request)
            }),
        },
    )
    .unwrap()
}

pub fn connect(base: &str, key: &str) -> EvnxtConnection {
    let ctx = ApiCtx {
        cfg: CrawlConfig::default(),
        secrets: Arc::new(MemorySecretStore::new()),
        network: Default::default(),
        allow_api_override: true,
        quota_ledger: None,
    };
    EvnxtConnection::with_base(&ctx, EvnxtKey::new(key).unwrap(), base).unwrap()
}

pub fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// Griff, der bei einer Bedingung selbst abbricht, und das Protokoll der Anzeige.
pub fn watching(
    cancel_when: impl Fn(&SendStatus) -> bool + Send + Sync + 'static,
) -> (Control, Arc<Mutex<Vec<SendStatus>>>) {
    let cell: Arc<OnceLock<Control>> = Arc::default();
    let log: Arc<Mutex<Vec<SendStatus>>> = Arc::default();
    let control = Control::new({
        let (cell, log) = (cell.clone(), log.clone());
        move |status| {
            lock(&log).push(status.clone());
            if cancel_when(status) {
                cell.get().unwrap().cancel();
            }
        }
    });
    cell.set(control.clone()).unwrap();
    (control, log)
}

pub fn phases(log: &Arc<Mutex<Vec<SendStatus>>>) -> Vec<Phase> {
    let mut phases: Vec<Phase> = lock(log).iter().map(|s| s.phase).collect();
    phases.dedup();
    phases
}

pub fn halts(log: &Arc<Mutex<Vec<SendStatus>>>) -> Vec<Halt> {
    lock(log).iter().filter_map(|s| s.halted).collect()
}

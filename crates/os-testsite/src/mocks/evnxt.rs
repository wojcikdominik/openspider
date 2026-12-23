//! evnxt-Mock (12-evnxt.md, Abschnitt F, Vertrag Version 1): Konto, Anmeldung, Teile, Stand, Abschluss, Abbruch.
//!
//! Zustand je Instanz, nur auf Loopback, nie der echte Dienst. Konten wählt der Schlüssel (`KEY_…`), Szenarien setzt
//! der Test über [`EvnxtMock::set_scenario`] oder je Anfrage über den Header `X-Scenario` (INTEG-019: `ok`, `empty`,
//! `error`, `throttle`). Das Anfragelog enthält Konto und Endpunkt, nie den Schlüssel. Teil- und Gesamtprüfsummen
//! werden geprüft; die empfangenen Dateien liest der Test mit [`EvnxtMock::upload`].
//!
//! Kennungen haben die Typen des Dienstes: Konto und Website sind JSON-Zahlen, `upload_id` ist eine UUID als Text.
//! [`EvnxtMock::set_text_ids`] stellt auf Text um, [`EvnxtMock::set_id_json`] liefert einen beliebigen Wert. In der
//! Schnittstelle des Mocks sind alle Kennungen Text; Konten lassen sich auch über ihren Beinamen (`acc-good`) ansprechen.
//!
//! Festlegungen des Mocks, wo der Vertrag schweigt: `parts_missing` nennt die Nummern in `fields.missing`; die vierte offene Anmeldung einer Website erhält
//! `Retry-After: 60`; „derselbe Crawl“ gilt je Website, weil das Kontingent an ihr hängt.
use super::MockApi;
use axum::{
    body::{Body, Bytes},
    extract::{Request as HttpRequest, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::any,
    Json, Router,
};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// Konto `good`, alle Rechte.
pub const KEY_GOOD: &str = "evx-mock-good-4f1d9c7a2b";
/// Zweiter Schlüssel desselben Kontos (nach einem Widerruf).
pub const KEY_GOOD_NEW: &str = "evx-mock-gneu-8e2a6d3c5f";
/// Konto `readonly`, nur `crawl:read`.
pub const KEY_READONLY: &str = "evx-mock-read-1b7e4a9d6c";
/// Ungültig (401).
pub const KEY_BAD: &str = "evx-mock-badd-9a3c5e7f1d";
/// Zweites Konto `other`, alle Rechte.
pub const KEY_OTHER: &str = "evx-mock-othr-6d2f8b4e0a";
/// Paket `klein`: Seitengrenze 500, je Website noch ein Upload frei.
pub const KEY_KLEIN: &str = "evx-mock-klei-3c9a7f5d1e";
/// Paket `ohne-angabe`: kein Kontingent in F1.
pub const KEY_OHNE_ANGABE: &str = "evx-mock-oang-7e5b3d1f9c";
/// Paket `ohne-erneuerung`: Kontingent ohne `renews_at`.
pub const KEY_OHNE_ERNEUERUNG: &str = "evx-mock-oern-2a8c6e4f0b";

/// Konto-ID von `good` (Beiname `acc-good`).
pub const ACCOUNT_GOOD: &str = "17";
/// Konto-ID von `readonly` (Beiname `acc-readonly`).
pub const ACCOUNT_READONLY: &str = "18";
/// Konto-ID von `other` (Beiname `acc-other`).
pub const ACCOUNT_OTHER: &str = "19";
/// Konto-ID von `klein` (Beiname `acc-klein`).
pub const ACCOUNT_KLEIN: &str = "20";
/// Konto-ID von `ohne-angabe` (Beiname `acc-ohne-angabe`).
pub const ACCOUNT_OHNE_ANGABE: &str = "21";
/// Konto-ID von `ohne-erneuerung` (Beiname `acc-ohne-erneuerung`).
pub const ACCOUNT_OHNE_ERNEUERUNG: &str = "22";

/// Website `example.org` des Kontos `good`.
pub const SITE_EXAMPLE: &str = "35";
/// Website `shop.example.org` des Kontos `good`; ihr Name ist leer.
pub const SITE_SHOP: &str = "36";
/// Website `127.0.0.1` des Kontos `good` (Fixture-Crawls auf Loopback).
pub const SITE_LOOPBACK: &str = "37";
/// Website `unbestaetigt.test` des Kontos `good`, Domain nicht bestätigt; Name mit Umlauten.
pub const SITE_UNVERIFIED: &str = "38";

/// Website `gesperrt.test` des Kontos `good`, `uploads_allowed = false`.
pub const SITE_LOCKED: &str = "39";
/// Website `example.org` des Kontos `other`.
pub const SITE_OTHER: &str = "40";
/// Höchstzahl offener Anmeldungen je Website.
pub const MAX_OPEN: usize = 3;

/// Zeitpunkt der Erneuerung in F1 und bei `quota_exhausted`.
pub const RENEWS_AT: &str = "2027-01-01T00:00:00+01:00";
const EXPIRES_AT: &str = "2026-12-23T12:00:00+01:00";

/// Verhalten des Mocks (Testfixtures aus CLOUD-001, 010, 012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scenario {
    /// Vertrag ohne Störung.
    #[default]
    Ok,
    /// Keine Anfrage wird beantwortet.
    Hang,
    /// Jede Anfrage wird auf die Adresse aus [`EvnxtMock::redirect_to`] umgeleitet.
    Redirect,
    /// Die Schnittstelle ist abgeschaltet: überall 404 `not_found`.
    ServiceOff,
    /// Nach der Hälfte der Teile bricht jede Verbindung ab, bis das Szenario wechselt.
    DropAfterHalf,
    /// Die Antwort auf die nächste Anmeldung geht verloren; danach normal.
    LostCreateResponse,
    /// Die Antwort auf den nächsten Abschluss geht verloren; danach normal.
    LostCompleteResponse,
    /// Der Abschluss meldet 422 `checksum_mismatch`.
    HashMismatch,
    /// Jede Anfrage erhält 429 mit `Retry-After: 2`.
    Throttle,
    /// Teile werden langsam, aber stetig gelesen ([`EvnxtMock::set_slow_part`]).
    SlowPart,
    /// Der nächste Teil wird nie gelesen und nie beantwortet; danach normal.
    StalledPart,
    /// Nach dem nächsten bestätigten Teil ist der benutzte Schlüssel widerrufen.
    RevokedMidway,
    /// Nach dem nächsten bestätigten Teil verfällt der Upload; danach normal.
    Expired,
    /// Das Kontingent ist bei der Anmeldung verbraucht (402).
    QuotaExhausted,
    /// Der Dienst gibt den Schlüssel in Meldung und Feldern zurück (401).
    EchoKey,
}

/// Endpunkt für [`EvnxtMock::fail_next`] und das Log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Endpoint {
    Account,
    Announce,
    Part,
    Status,
    Complete,
    Abort,
    Other,
}

/// Eine empfangene Anfrage; ohne Schlüssel.
#[derive(Debug, Clone)]
pub struct Request {
    pub endpoint: Endpoint,
    pub method: String,
    pub path: String,
    /// Konto des Schlüssels; `None` ohne gültigen Schlüssel.
    pub account: Option<String>,
    pub upload_id: Option<String>,
    pub part: Option<u32>,
    pub idempotency_key: Option<String>,
    /// Empfangene Bytes des Rumpfs.
    pub body_bytes: u64,
    pub at: Instant,
}

/// Website eines Mock-Kontos.
#[derive(Debug, Clone)]
pub struct MockWebsite {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub uploads_allowed: bool,
    /// `None`: F1 enthält keine Angabe, und es wird nicht begrenzt.
    pub quota: Option<MockQuota>,
    /// Stand der Domain-Bestätigung; steht nicht in F1 und spielt für Uploads keine Rolle (CLOUD-010).
    pub verified: bool,
}

/// Kontingent einer Mock-Website.
#[derive(Debug, Clone)]
pub struct MockQuota {
    pub used: u64,
    pub limit: u64,
    pub unit: String,
    pub renews_at: Option<String>,
}

/// Konto des Mocks.
#[derive(Debug, Clone)]
pub struct MockAccount {
    /// Kennung als Text, auf der Leitung eine Zahl.
    pub id: String,
    /// Beiname für Tests; steht in keiner Antwort.
    pub alias: String,
    pub name: String,
    pub scopes: Vec<String>,
    pub websites: Vec<MockWebsite>,
    /// Seiten je Crawl laut Paket; für Uploads ohne Wirkung (Nutzerentscheidung 14.12.2026).
    pub page_limit: u64,
}

impl MockAccount {
    fn is(&self, id: &str) -> bool {
        self.id == id || self.alias == id
    }
}

/// Kennung des `n`-ten Uploads einer Mock-Instanz (ab 1): eine UUID.
pub fn upload_id(n: usize) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

/// Ein Upload im Mock.
#[derive(Debug, Clone)]
pub struct MockUpload {
    pub id: String,
    pub account: String,
    pub website: String,
    pub idempotency_key: String,
    /// Rumpf der Anmeldung.
    pub request: Value,
    pub state: String,
    pub part_bytes: u64,
    pub parts: BTreeMap<u32, Bytes>,
    pub reason: Option<String>,
    pub message: Option<String>,
    pub report_url: Option<String>,
    /// Ob dieser Upload die eine Zählung seines Crawls trägt (älteste abgeschlossene, nicht gescheiterte Fassung).
    pub counted: bool,
    /// Vom Dienst entfernt bzw. durch eine neue Fassung ersetzt: F4 antwortet 404.
    pub removed: bool,
}

impl MockUpload {
    /// Die zusammengesetzte, empfangene (gepackte) Datei.
    pub fn file(&self) -> Vec<u8> {
        self.parts
            .values()
            .flat_map(|p| p.iter().copied())
            .collect()
    }

    fn text(&self, pointer: &str) -> &str {
        self.request
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// Derselbe Crawl (Abschnitt F, „Zählung im Einzelnen“): gleiche Website, `crawl_id`, `start_url` und gleicher
    /// `started_at` auf die Sekunde.
    fn same_crawl(&self, account: &str, website: &str, request: &Value) -> bool {
        self.account == account
            && self.website == website
            && ["/manifest/crawl_id", "/manifest/start_url"]
                .iter()
                .all(|p| self.request.pointer(p) == request.pointer(p))
            && started_second(&self.request) == started_second(request)
    }

    /// Abgeschlossen und nicht gescheitert; auch entfernte Auswertungen bleiben gezählt.
    fn holds_quota(&self) -> bool {
        matches!(self.state.as_str(), "received" | "processing" | "ready")
    }

    fn total_parts(&self) -> u32 {
        u32::try_from(size(&self.request).div_ceil(self.part_bytes)).unwrap_or(u32::MAX)
    }
}

struct Forced {
    endpoint: Endpoint,
    status: u16,
    error: Option<Value>,
    retry_after: Option<String>,
}

struct Fixture {
    accounts: Vec<MockAccount>,
    /// Schlüssel → Konto-ID.
    keys: BTreeMap<String, String>,
    revoked: BTreeSet<String>,
    uploads: Vec<MockUpload>,
    requests: Vec<Request>,
    scenario: Scenario,
    forced: VecDeque<Forced>,
    redirect_to: String,
    max_bytes: u64,
    max_unpacked_bytes: u64,
    part_bytes: u64,
    slow_part: (usize, Duration),
    next_id: Option<String>,
    text_ids: bool,
    raw_ids: BTreeMap<String, Value>,
}

/// Der Mock; Kopien teilen den Zustand.
#[derive(Clone)]
pub struct EvnxtMock(Arc<Mutex<Fixture>>);

impl Default for EvnxtMock {
    fn default() -> Self {
        let quota = |used, limit, renews_at: Option<&str>| {
            Some(MockQuota {
                used,
                limit,
                unit: "uploads_per_month".into(),
                renews_at: renews_at.map(Into::into),
            })
        };
        let site = |id: &str, domain: &str, quota| MockWebsite {
            id: id.into(),
            name: match id {
                SITE_SHOP => String::new(),
                SITE_UNVERIFIED => "Müller & Söhne – „Größe“ GmbH".into(),
                _ => format!("Website {domain}"),
            },
            domain: domain.into(),
            uploads_allowed: id != SITE_LOCKED,
            quota,
            verified: id != SITE_UNVERIFIED,
        };
        let both = ["crawl:read", "crawl:write"];
        let account = |(id, alias): (&str, &str),
                       name: &str,
                       scopes: &[&str],
                       quota: Option<MockQuota>| MockAccount {
            id: id.into(),
            alias: alias.into(),
            name: name.into(),
            scopes: scopes.iter().map(|s| s.to_string()).collect(),
            websites: [
                (SITE_EXAMPLE, "example.org"),
                (SITE_SHOP, "shop.example.org"),
                (SITE_LOOPBACK, "127.0.0.1"),
                (SITE_UNVERIFIED, "unbestaetigt.test"),
                (SITE_LOCKED, "gesperrt.test"),
            ]
            .into_iter()
            .map(|(id, domain)| site(id, domain, quota.clone()))
            .collect(),
            page_limit: 100_000,
        };
        let full = || quota(3, 100, Some(RENEWS_AT));
        let mut klein = account(
            (ACCOUNT_KLEIN, "acc-klein"),
            "Kleines Konto",
            &both,
            quota(9, 10, Some(RENEWS_AT)),
        );
        klein.page_limit = 500;
        let mut other = account((ACCOUNT_OTHER, "acc-other"), "Anderes Konto", &both, None);
        other.websites = vec![site(SITE_OTHER, "example.org", full())];
        let accounts = vec![
            account((ACCOUNT_GOOD, "acc-good"), "Muster GmbH", &both, full()),
            account(
                (ACCOUNT_READONLY, "acc-readonly"),
                "Nur Lesen",
                &["crawl:read"],
                full(),
            ),
            other,
            klein,
            account(
                (ACCOUNT_OHNE_ANGABE, "acc-ohne-angabe"),
                "Ohne Angabe",
                &both,
                None,
            ),
            account(
                (ACCOUNT_OHNE_ERNEUERUNG, "acc-ohne-erneuerung"),
                "Ohne Erneuerung",
                &both,
                quota(1, 10, None),
            ),
        ];
        let keys = [
            (KEY_GOOD, ACCOUNT_GOOD),
            (KEY_GOOD_NEW, ACCOUNT_GOOD),
            (KEY_READONLY, ACCOUNT_READONLY),
            (KEY_OTHER, ACCOUNT_OTHER),
            (KEY_KLEIN, ACCOUNT_KLEIN),
            (KEY_OHNE_ANGABE, ACCOUNT_OHNE_ANGABE),
            (KEY_OHNE_ERNEUERUNG, ACCOUNT_OHNE_ERNEUERUNG),
        ]
        .into_iter()
        .map(|(k, a)| (k.to_string(), a.to_string()))
        .collect();
        Self(Arc::new(Mutex::new(Fixture {
            accounts,
            keys,
            revoked: BTreeSet::new(),
            uploads: Vec::new(),
            requests: Vec::new(),
            scenario: Scenario::Ok,
            forced: VecDeque::new(),
            redirect_to: "http://127.0.0.1:9/".into(),
            max_bytes: 2_000_000_000,
            max_unpacked_bytes: 20_000_000_000,
            part_bytes: 8_000_000,
            slow_part: (64 * 1024, Duration::from_millis(50)),
            next_id: None,
            text_ids: false,
            raw_ids: BTreeMap::new(),
        })))
    }
}

impl EvnxtMock {
    fn lock(&self) -> MutexGuard<'_, Fixture> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Wechselt das Szenario.
    pub fn set_scenario(&self, scenario: Scenario) {
        self.lock().scenario = scenario;
    }

    /// Ziel der Umleitung im Szenario [`Scenario::Redirect`].
    pub fn redirect_to(&self, url: &str) {
        self.lock().redirect_to = url.into();
    }

    /// Grenzen aus F1: gepackte Größe und Teilgröße.
    pub fn set_limits(&self, max_bytes: u64, part_bytes: u64) {
        let mut f = self.lock();
        f.max_bytes = max_bytes;
        f.part_bytes = part_bytes.max(1);
    }

    /// Größte entpackte Datei.
    pub fn set_max_unpacked(&self, max_unpacked_bytes: u64) {
        self.lock().max_unpacked_bytes = max_unpacked_bytes;
    }

    /// Szenario [`Scenario::SlowPart`]: nach je `chunk` gelesenen Bytes Pause von `pause`.
    pub fn set_slow_part(&self, chunk: usize, pause: Duration) {
        self.lock().slow_part = (chunk.max(1), pause);
    }

    /// Kennung des nächsten angelegten Uploads (präparierte, unzulässige Kennungen).
    pub fn set_next_upload_id(&self, id: &str) {
        self.lock().next_id = Some(id.into());
    }

    /// Beantwortet die nächste Anfrage an `endpoint` mit diesem Fehler, ohne sie auszuführen.
    pub fn fail_next(
        &self,
        endpoint: Endpoint,
        status: u16,
        code: &str,
        message: &str,
        fields: Value,
    ) {
        self.lock().forced.push_back(Forced {
            endpoint,
            status,
            error: Some(json!({"code": code, "message": message, "fields": fields})),
            retry_after: None,
        });
    }

    /// Wie [`EvnxtMock::fail_next`], als 429 mit `Retry-After`.
    pub fn throttle_next(&self, endpoint: Endpoint, retry_after: &str) {
        self.lock().forced.push_back(Forced {
            endpoint,
            status: 429,
            error: Some(json!({"code": "rate_limit_exceeded", "message": "Zu viele Anfragen"})),
            retry_after: Some(retry_after.into()),
        });
    }

    /// Antwortet auf die nächste Anfrage mit einem Status ohne JSON-Fehler (Zwischensystem).
    pub fn fail_next_plain(&self, endpoint: Endpoint, status: u16) {
        self.lock().forced.push_back(Forced {
            endpoint,
            status,
            error: None,
            retry_after: None,
        });
    }

    /// Widerruft einen Schlüssel (401 `key_revoked`).
    pub fn revoke(&self, key: &str) {
        self.lock().revoked.insert(key.into());
    }

    /// Ändert ein Konto, z. B. Kontingent, Rechte oder Websites.
    pub fn edit_account(&self, id: &str, edit: impl FnOnce(&mut MockAccount)) {
        let mut f = self.lock();
        edit(
            f.accounts
                .iter_mut()
                .find(|a| a.is(id))
                .expect("Mock-Konto"),
        );
    }

    /// Benennt die Konto-ID um (präparierte, unzulässige Kennungen); die Schlüssel folgen.
    pub fn edit_account_id(&self, id: &str, new: &str) {
        let old = self.account(id).id;
        self.edit_account(&old, |a| a.id = new.into());
        for account in self.lock().keys.values_mut().filter(|a| **a == old) {
            *account = new.into();
        }
    }

    /// Liefert Konto- und Website-Kennungen als Text statt als Zahl.
    pub fn set_text_ids(&self, text: bool) {
        self.lock().text_ids = text;
    }

    /// Liefert für diese Konto- oder Website-Kennung den gegebenen JSON-Wert (`3.5`, `-1`, `null`, …).
    pub fn set_id_json(&self, id: &str, value: Value) {
        self.lock().raw_ids.insert(id.into(), value);
    }

    /// Stand eines Kontos.
    pub fn account(&self, id: &str) -> MockAccount {
        self.lock()
            .accounts
            .iter()
            .find(|a| a.is(id))
            .expect("Mock-Konto")
            .clone()
    }

    /// Verbrauch einer Website laut Kontingent.
    pub fn used(&self, account: &str, website: &str) -> Option<u64> {
        let a = self.account(account);
        let site = a.websites.into_iter().find(|w| w.id == website)?;
        site.quota.map(|q| q.used)
    }

    /// Alle Anfragen.
    pub fn requests(&self) -> Vec<Request> {
        self.lock().requests.clone()
    }

    /// Anzahl der Anfragen an einen Endpunkt.
    pub fn count(&self, endpoint: Endpoint) -> usize {
        self.lock()
            .requests
            .iter()
            .filter(|r| r.endpoint == endpoint)
            .count()
    }

    /// Empfangene Crawl-Daten in Bytes (Summe aller Teilanfragen, auch der wiederholten).
    pub fn crawl_bytes(&self) -> u64 {
        self.lock()
            .requests
            .iter()
            .filter(|r| r.endpoint == Endpoint::Part)
            .map(|r| r.body_bytes)
            .sum()
    }

    /// Alle Uploads.
    pub fn uploads(&self) -> Vec<MockUpload> {
        self.lock().uploads.clone()
    }

    /// Ein Upload.
    pub fn upload(&self, id: &str) -> Option<MockUpload> {
        self.lock().uploads.iter().find(|u| u.id == id).cloned()
    }

    /// Legt einen schon ausgewerteten, gezählten Upload an (z. B. von einem anderen Rechner) und liefert seine Kennung.
    /// `request` ist der Rumpf einer Anmeldung.
    pub fn seed_ready(&self, account: &str, website: &str, request: Value) -> String {
        let account = self.account(account).id;
        let mut f = self.lock();
        let id = f.create(&account, website, "seed", request);
        f.complete(&id);
        f.set_state(&id, "ready", None, None);
        id
    }

    /// Setzt den Verarbeitungszustand. `ready` ersetzt die vorigen Fassungen desselben Crawls; `failed` lässt sie
    /// bestehen und gibt das Kontingent zurück, wenn keine Fassung übrig ist.
    pub fn set_state(&self, id: &str, state: &str) {
        self.lock().set_state(id, state, None, None);
    }

    /// Verarbeitung gescheitert, mit Grund und Meldung.
    pub fn set_failed(&self, id: &str, reason: &str, message: &str) {
        self.lock()
            .set_state(id, "failed", Some(reason), Some(message));
    }

    /// Ersetzt die Adresse der Auswertung (präparierte fremde Adressen, CLOUD-013).
    pub fn set_report_url(&self, id: &str, url: &str) {
        if let Some(u) = self.lock().uploads.iter_mut().find(|u| u.id == id) {
            u.report_url = Some(url.into());
        }
    }

    /// Lässt einen nicht abgeschlossenen Upload verfallen.
    pub fn expire(&self, id: &str) {
        self.lock().set_state(id, "expired", None, None);
    }

    /// Entfernt einen Upload beim Dienst (F4: 404); derselbe Crawl wird danach neu angenommen und nicht noch einmal
    /// gezählt.
    pub fn remove_upload(&self, id: &str) {
        if let Some(u) = self.lock().uploads.iter_mut().find(|u| u.id == id) {
            u.removed = true;
        }
    }
}

impl MockApi for EvnxtMock {
    fn name(&self) -> &'static str {
        "evnxt"
    }
    /// evnxt ist keine `ApiKind` und hat keinen Konfigurationsschlüssel; Tests setzen `OPENSPIDER_API_BASE_EVNXT`
    /// bzw. die Adresse des Clients.
    fn base_url_key(&self) -> Option<&'static str> {
        None
    }
    fn router(&self) -> Router {
        Router::new().fallback(any(handle)).with_state(self.clone())
    }
    fn scenario_path(&self) -> &'static str {
        "/api/v1/account"
    }
}

pub fn mock() -> Option<Arc<dyn MockApi>> {
    Some(Arc::new(EvnxtMock::default()))
}

/// SHA-256 (hex, klein) über den vorhandenen TLS-Kryptoprovider (wie `common::pkce_challenge`).
pub fn sha256_hex<'a>(chunks: impl IntoIterator<Item = &'a [u8]>) -> String {
    let suite = rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256
        .tls13()
        .expect("TLS 1.3");
    let mut hash = suite.common.hash_provider.start();
    for chunk in chunks {
        hash.update(chunk);
    }
    hash.finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

enum Reply {
    Json(Response),
    /// Die Verbindung bricht ohne verwertbare Antwort ab.
    Drop,
}

fn data(status: StatusCode, value: Value) -> Reply {
    Reply::Json((status, Json(json!({ "data": value }))).into_response())
}

fn error(status: u16, code: &str, message: &str, fields: Value) -> Reply {
    Reply::Json(
        (
            StatusCode::from_u16(status).expect("HTTP-Status"),
            Json(json!({"error": {"code": code, "message": message, "fields": fields}})),
        )
            .into_response(),
    )
}

fn not_found() -> Reply {
    error(404, "not_found", "Nicht gefunden", json!({}))
}

/// `started_at` als Unix-Sekunde.
fn started_second(request: &Value) -> Option<i64> {
    let text = request.pointer("/manifest/started_at")?.as_str()?;
    time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|t| t.unix_timestamp())
}

fn size(request: &Value) -> u64 {
    request["size_bytes"].as_u64().unwrap_or(0)
}

struct Route {
    endpoint: Endpoint,
    id: String,
    part: Option<u32>,
}

fn route(method: &Method, path: &str) -> Route {
    let other = Route {
        endpoint: Endpoint::Other,
        id: String::new(),
        part: None,
    };
    let Some((_, rest)) = path.split_once("/api/v1/") else {
        return other;
    };
    let segments: Vec<&str> = rest.split('/').collect();
    let to = |endpoint, id: &str, part| Route {
        endpoint,
        id: id.into(),
        part,
    };
    match (method.as_str(), segments.as_slice()) {
        ("GET", ["account"]) => to(Endpoint::Account, "", None),
        ("POST", ["websites", site, "crawl-uploads"]) => to(Endpoint::Announce, site, None),
        ("PUT", ["crawl-uploads", id, "parts", n]) => match n.parse() {
            Ok(n) => to(Endpoint::Part, id, Some(n)),
            Err(_) => other,
        },
        ("GET", ["crawl-uploads", id]) => to(Endpoint::Status, id, None),
        ("POST", ["crawl-uploads", id, "complete"]) => to(Endpoint::Complete, id, None),
        ("DELETE", ["crawl-uploads", id]) => to(Endpoint::Abort, id, None),
        _ => other,
    }
}

async fn handle(State(mock): State<EvnxtMock>, request: HttpRequest) -> Response {
    let (head, body) = request.into_parts();
    let route = route(&head.method, head.uri.path());
    let key = head
        .headers
        .get("Authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_string();
    let header = |name: &str| {
        head.headers
            .get(name)
            .and_then(|h| h.to_str().ok())
            .map(str::to_string)
    };
    let per_request = header("X-Scenario").unwrap_or_default();
    // Vor dem Lesen protokollieren, damit auch hängende und abgebrochene Anfragen zählen.
    let (index, scenario, slow) = {
        let mut f = mock.lock();
        let account = f.keys.get(&key).cloned();
        f.requests.push(Request {
            endpoint: route.endpoint,
            method: head.method.to_string(),
            path: head.uri.path().to_string(),
            account,
            upload_id: match route.endpoint {
                Endpoint::Account | Endpoint::Announce | Endpoint::Other => None,
                _ => Some(route.id.clone()),
            },
            part: route.part,
            idempotency_key: header("Idempotency-Key"),
            body_bytes: 0,
            at: Instant::now(),
        });
        let scenario = f.scenario;
        if scenario == Scenario::StalledPart && route.endpoint == Endpoint::Part {
            f.scenario = Scenario::Ok;
        }
        (f.requests.len() - 1, scenario, f.slow_part)
    };
    if scenario == Scenario::Hang
        || (scenario == Scenario::StalledPart && route.endpoint == Endpoint::Part)
    {
        // Der Rumpf bleibt ungelesen offen.
        let _body = body;
        return std::future::pending().await;
    }
    let slow = (scenario == Scenario::SlowPart && route.endpoint == Endpoint::Part).then_some(slow);
    let Some(body) = read_body(&mock, index, body, slow).await else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let reply = {
        let mut f = mock.lock();
        f.reply(&route, &key, &head.headers, &per_request, body)
    };
    match reply {
        Reply::Json(response) => response,
        Reply::Drop => Response::new(Body::from_stream(futures_util::stream::once(async {
            Err::<Bytes, _>(std::io::Error::other("Mock: Verbindung abgebrochen"))
        }))),
    }
}

async fn read_body(
    mock: &EvnxtMock,
    index: usize,
    body: Body,
    slow: Option<(usize, Duration)>,
) -> Option<Bytes> {
    let mut stream = body.into_data_stream();
    let mut out = Vec::new();
    let mut since_pause = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.ok()?;
        out.extend_from_slice(&chunk);
        mock.lock().requests[index].body_bytes += chunk.len() as u64;
        if let Some((every, pause)) = slow {
            since_pause += chunk.len();
            while since_pause >= every {
                since_pause -= every;
                tokio::time::sleep(pause).await;
            }
        }
    }
    Some(out.into())
}

impl Fixture {
    fn reply(
        &mut self,
        route: &Route,
        key: &str,
        headers: &HeaderMap,
        per_request: &str,
        body: Bytes,
    ) -> Reply {
        match self.scenario {
            Scenario::Redirect => {
                return Reply::Json(
                    (
                        StatusCode::TEMPORARY_REDIRECT,
                        [("Location", self.redirect_to.clone())],
                    )
                        .into_response(),
                )
            }
            Scenario::ServiceOff => return not_found(),
            Scenario::DropAfterHalf
                if self.uploads.iter().any(|u| {
                    u.state == "announced" && u.parts.len() as u32 >= u.total_parts().div_ceil(2)
                }) =>
            {
                return Reply::Drop
            }
            Scenario::EchoKey => {
                return error(
                    401,
                    "unauthenticated",
                    &format!("Schlüssel {key} ist ungültig"),
                    json!({"schluessel": key, "liste": [format!("Bearer {key}")]}),
                )
            }
            _ => {}
        }
        if let Some(i) = self
            .forced
            .iter()
            .position(|f| f.endpoint == route.endpoint)
        {
            let forced = self.forced.remove(i).expect("Eintrag vorhanden");
            let status = StatusCode::from_u16(forced.status).expect("HTTP-Status");
            let mut response = match forced.error {
                Some(e) => (status, Json(json!({ "error": e }))).into_response(),
                None => (status, "<html>Bad Gateway</html>").into_response(),
            };
            if let Some(wait) = forced.retry_after {
                response
                    .headers_mut()
                    .insert("Retry-After", wait.parse().expect("Headerwert"));
            }
            return Reply::Json(response);
        }
        if self.scenario == Scenario::Throttle || matches!(per_request, "throttle" | "429") {
            return Reply::Json(
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    [("Retry-After", "2")],
                    Json(json!({"error": {"code": "rate_limit_exceeded", "message": "Zu viele Anfragen"}})),
                )
                    .into_response(),
            );
        }
        // INTEG-019: Die vier Pflichtszenarien sind je Anfrage auch ohne Schlüssel erreichbar.
        let key = match per_request {
            "ok" | "empty" if key.is_empty() => KEY_GOOD,
            "error" | "4xx" => KEY_BAD,
            _ => key,
        };
        if self.revoked.contains(key) {
            return error(
                401,
                "key_revoked",
                "Der Schlüssel wurde widerrufen",
                json!({}),
            );
        }
        let Some(account) = self
            .keys
            .get(key)
            .and_then(|id| self.accounts.iter().find(|a| a.id == *id))
            .cloned()
        else {
            return error(
                401,
                "unauthenticated",
                "Der Schlüssel ist ungültig",
                json!({}),
            );
        };
        if route.endpoint == Endpoint::Other {
            return not_found();
        }
        if route.endpoint == Endpoint::Account {
            return data(
                StatusCode::OK,
                self.account_json(&account, per_request == "empty"),
            );
        }
        if !account.scopes.iter().any(|s| s == "crawl:write") {
            return error(
                403,
                "insufficient_scope",
                "Dem Schlüssel fehlt ein Recht",
                json!({"required_scope": "crawl:write"}),
            );
        }
        if route.endpoint == Endpoint::Announce {
            return self.announce(&account, &route.id, headers, &body);
        }
        let Some(i) = self
            .uploads
            .iter()
            .position(|u| u.id == route.id && u.account == account.id && !u.removed)
        else {
            return not_found();
        };
        match route.endpoint {
            Endpoint::Part => self.part(i, route.part.unwrap_or(0), key, headers, body),
            Endpoint::Status => data(StatusCode::OK, self.status_json(i)),
            Endpoint::Complete => self.complete_request(i),
            _ => self.abort(i),
        }
    }

    /// Konto- oder Website-Kennung in der Form des Dienstes: Zahl, wenn sie eine ist.
    fn id_json(&self, id: &str) -> Value {
        if let Some(value) = self.raw_ids.get(id) {
            return value.clone();
        }
        match id.parse::<u64>() {
            Ok(n) if !self.text_ids && n.to_string() == id => n.into(),
            _ => id.into(),
        }
    }

    fn account_json(&self, a: &MockAccount, empty: bool) -> Value {
        let websites: Vec<_> = a
            .websites
            .iter()
            .filter(|_| !empty)
            .map(|w| {
                let mut site = json!({
                    "id": self.id_json(&w.id),
                    "name": w.name,
                    "domain": w.domain,
                    "uploads_allowed": w.uploads_allowed,
                });
                if let Some(q) = &w.quota {
                    site["quota"] = quota_json(q);
                }
                site
            })
            .collect();
        json!({
            "account": {"id": self.id_json(&a.id), "name": a.name},
            "scopes": a.scopes,
            "websites": websites,
            "uploads": {
                "max_bytes": self.max_bytes,
                "max_unpacked_bytes": self.max_unpacked_bytes,
                "part_bytes": self.part_bytes,
            },
        })
    }

    /// Zustandsantwort, gleich für F2 bis F6; nicht zutreffende Felder sind `null`. Wie beim Dienst stehen bestätigte
    /// Teile, nächster Teil und Verfall nur bis zum Abschluss darin.
    fn status_json(&self, i: usize) -> Value {
        let u = &self.uploads[i];
        let open = u.state == "announced";
        let confirmed: Vec<_> = u.parts.keys().filter(|_| open).collect();
        let next = open
            .then(|| (1..=u.total_parts()).find(|n| !u.parts.contains_key(n)))
            .flatten();
        json!({
            "upload_id": u.id,
            "website_id": self.id_json(&u.website),
            "state": u.state,
            "part_bytes": u.part_bytes,
            "parts": u.total_parts(),
            "confirmed_parts": confirmed,
            "next_part": next,
            "expires_at": open.then_some(EXPIRES_AT),
            "reason": u.reason,
            "message": u.message,
            "report_url": u.report_url.as_ref().filter(|_| u.state == "ready"),
        })
    }

    fn invalid_state(&self, i: usize) -> Reply {
        error(
            409,
            "invalid_state",
            "Der Zustand des Uploads lässt das nicht zu",
            json!({"state": self.uploads[i].state}),
        )
    }

    fn announce(
        &mut self,
        account: &MockAccount,
        website: &str,
        headers: &HeaderMap,
        body: &Bytes,
    ) -> Reply {
        // Wie beim Dienst: je Feld eine Liste von Texten.
        let invalid = |names: &[&str], text: &str| {
            let fields: serde_json::Map<_, _> = names
                .iter()
                .map(|name| (name.to_string(), json!([text])))
                .collect();
            error(422, "validation_failed", "Eingabe ungültig", fields.into())
        };
        let Some(site) = account.websites.iter().find(|w| w.id == website) else {
            return not_found();
        };
        let Some(idempotency) = headers
            .get("Idempotency-Key")
            .and_then(|h| h.to_str().ok())
            .filter(|k| is_uuid(k))
        else {
            return invalid(&["Idempotency-Key"], "UUID erwartet");
        };
        let Ok(request) = serde_json::from_slice::<Value>(body) else {
            return invalid(&["body"], "JSON erwartet");
        };
        if let Some(i) = self
            .uploads
            .iter()
            .position(|u| u.account == account.id && u.idempotency_key == idempotency)
        {
            let u = &self.uploads[i];
            return if u.request == request && u.website == website {
                data(StatusCode::CREATED, self.status_json(i))
            } else {
                error(
                    409,
                    "idempotency_mismatch",
                    "Wiederholungsschlüssel schon mit anderem Inhalt verwendet",
                    json!({}),
                )
            };
        }
        if !site.uploads_allowed {
            return error(
                403,
                "not_available",
                "Uploads sind für diese Website nicht freigeschaltet",
                json!({}),
            );
        }
        let wrong = invalid_fields(&request);
        if !wrong.is_empty() {
            return invalid(&wrong, "fehlt oder ist ungültig");
        }
        let manifest = &request["manifest"];
        if manifest["format"] != "ospider" || manifest["read_api_version"] != 1 {
            return error(422, "unsupported_file", "Datei nicht lesbar", json!({}));
        }
        if manifest["state"] != "Completed" {
            return error(
                422,
                "crawl_not_finished",
                "Der Crawl ist nicht abgeschlossen",
                json!({}),
            );
        }
        let hosts = ["start_url", "final_url"].map(|k| host(manifest[k].as_str().unwrap_or("")));
        if !hosts.iter().any(|h| host_matches(h, &site.domain)) {
            return error(
                422,
                "domain_mismatch",
                "Die Start-URL passt nicht zur Website",
                json!({}),
            );
        }
        for (field, max) in [
            ("size_bytes", self.max_bytes),
            ("unpacked_bytes", self.max_unpacked_bytes),
        ] {
            if request[field].as_u64().unwrap_or(0) > max {
                return error(
                    413,
                    "too_large",
                    "Die Datei ist zu groß",
                    json!({ "max_bytes": max }),
                );
            }
        }
        if let Some(u) = self.uploads.iter().find(|u| {
            u.account == account.id
                && u.website == website
                && !u.removed
                && u.holds_quota()
                && u.request["content_sha256"] == request["content_sha256"]
        }) {
            return error(
                409,
                "already_exists",
                "Dieser Inhalt ist schon vorhanden",
                json!({
                    "upload_id": u.id,
                    "state": u.state,
                    "report_url": u.report_url.as_ref().filter(|_| u.state == "ready"),
                }),
            );
        }
        let open = self
            .uploads
            .iter()
            .filter(|u| u.account == account.id && u.website == website && u.state == "announced")
            .count();
        if open >= MAX_OPEN {
            return Reply::Json(
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    [("Retry-After", "60")],
                    Json(json!({"error": {
                        "code": "rate_limit_exceeded",
                        "message": "Zu viele offene Anmeldungen für diese Website",
                    }})),
                )
                    .into_response(),
            );
        }
        let exhausted = self.scenario == Scenario::QuotaExhausted
            || site.quota.as_ref().is_some_and(|q| q.used >= q.limit);
        // Neue Fassung eines gezählten Crawls: auch bei verbrauchtem Kontingent.
        if exhausted && !self.is_counted(&account.id, website, &request) {
            return error(
                402,
                "quota_exhausted",
                "Das Kontingent ist verbraucht",
                site.quota.as_ref().map_or(json!({}), quota_json),
            );
        }
        self.create(&account.id, website, idempotency, request);
        if self.scenario == Scenario::LostCreateResponse {
            self.scenario = Scenario::Ok;
            return Reply::Drop;
        }
        data(
            StatusCode::CREATED,
            self.status_json(self.uploads.len() - 1),
        )
    }

    /// Ob dieser Crawl bei der Website gezählt ist.
    fn is_counted(&self, account: &str, website: &str, request: &Value) -> bool {
        self.uploads
            .iter()
            .any(|u| u.counted && u.same_crawl(account, website, request))
    }

    /// Gleicht die Zählung des Crawls von Upload `i` an: genau einmal, solange eine Fassung abgeschlossen und nicht
    /// gescheitert ist; sonst kommt das Kontingent zurück.
    fn recount(&mut self, i: usize) {
        let new = self.uploads[i].clone();
        let (account, website) = (new.account.as_str(), new.website.as_str());
        let before = self.is_counted(account, website, &new.request);
        let mut after = false;
        for u in &mut self.uploads {
            if u.same_crawl(account, website, &new.request) {
                u.counted = !after && u.holds_quota();
                after |= u.counted;
            }
        }
        if before != after {
            self.quota(account, website, |used| {
                if after {
                    used + 1
                } else {
                    used.saturating_sub(1)
                }
            });
        }
    }

    fn create(
        &mut self,
        account: &str,
        website: &str,
        idempotency: &str,
        request: Value,
    ) -> String {
        let id = self
            .next_id
            .take()
            .unwrap_or_else(|| upload_id(self.uploads.len() + 1));
        self.uploads.push(MockUpload {
            id: id.clone(),
            account: account.into(),
            website: website.into(),
            idempotency_key: idempotency.into(),
            request,
            state: "announced".into(),
            part_bytes: self.part_bytes,
            parts: BTreeMap::new(),
            reason: None,
            message: None,
            report_url: None,
            counted: false,
            removed: false,
        });
        id
    }

    fn part(&mut self, i: usize, n: u32, key: &str, headers: &HeaderMap, body: Bytes) -> Reply {
        let (total, part_bytes, total_size) = {
            let u = &self.uploads[i];
            (u.total_parts(), u.part_bytes, size(&u.request))
        };
        if self.uploads[i].state != "announced" {
            return self.invalid_state(i);
        }
        if n == 0 || n > total {
            return error(
                422,
                "validation_failed",
                "Teilnummer ungültig",
                json!({"part": "range"}),
            );
        }
        let expected = part_bytes.min(total_size - u64::from(n - 1) * part_bytes);
        if body.len() as u64 != expected {
            return error(
                422,
                "validation_failed",
                "Teilgröße ungültig",
                json!({"part": "size", "expected_bytes": expected}),
            );
        }
        let sha = sha256_hex([body.as_ref()]);
        if headers.get("X-Part-SHA256").and_then(|h| h.to_str().ok()) != Some(&sha) {
            return error(
                422,
                "part_checksum_mismatch",
                "Prüfsumme des Teils falsch",
                json!({}),
            );
        }
        if let Some(old) = self.uploads[i].parts.get(&n) {
            if *old != body {
                return error(
                    422,
                    "validation_failed",
                    "Teil schon mit anderem Inhalt bestätigt",
                    json!({"part": n}),
                );
            }
        } else {
            self.uploads[i].parts.insert(n, body);
        }
        match self.scenario {
            Scenario::RevokedMidway => {
                self.revoked.insert(key.into());
                self.scenario = Scenario::Ok;
            }
            Scenario::Expired => {
                self.uploads[i].state = "expired".into();
                self.scenario = Scenario::Ok;
            }
            _ => {}
        }
        data(StatusCode::OK, self.status_json(i))
    }

    fn complete_request(&mut self, i: usize) -> Reply {
        match self.uploads[i].state.as_str() {
            "announced" => {}
            "aborted" | "expired" => return self.invalid_state(i),
            _ => return data(StatusCode::OK, self.status_json(i)),
        }
        let u = &self.uploads[i];
        let missing: Vec<u32> = (1..=u.total_parts())
            .filter(|n| !u.parts.contains_key(n))
            .collect();
        if !missing.is_empty() {
            return error(
                409,
                "parts_missing",
                "Es fehlen Teile",
                json!({"missing": missing, "next_part": missing[0]}),
            );
        }
        let sha = sha256_hex(u.parts.values().map(|p| p.as_ref()));
        let id = u.id.clone();
        if self.scenario == Scenario::HashMismatch || sha != u.text("/sha256") {
            self.set_state(&id, "failed", Some("checksum_mismatch"), None);
            return error(
                422,
                "checksum_mismatch",
                "Die Prüfsumme der Datei stimmt nicht",
                json!({}),
            );
        }
        self.complete(&id);
        if self.scenario == Scenario::LostCompleteResponse {
            self.scenario = Scenario::Ok;
            return Reply::Drop;
        }
        data(StatusCode::OK, self.status_json(i))
    }

    /// Bestätigter Abschluss: Erst hier wird gezählt.
    fn complete(&mut self, id: &str) {
        self.set_state(id, "received", None, None);
    }

    fn quota(&mut self, account: &str, website: &str, change: impl FnOnce(u64) -> u64) {
        if let Some(q) = self
            .accounts
            .iter_mut()
            .find(|a| a.id == account)
            .and_then(|a| a.websites.iter_mut().find(|w| w.id == website))
            .and_then(|w| w.quota.as_mut())
        {
            q.used = change(q.used);
        }
    }

    fn set_state(&mut self, id: &str, state: &str, reason: Option<&str>, message: Option<&str>) {
        let Some(i) = self.uploads.iter().position(|u| u.id == id) else {
            return;
        };
        let u = &mut self.uploads[i];
        u.state = state.into();
        u.reason = reason.map(Into::into);
        u.message = message.map(Into::into);
        if state == "ready" {
            u.report_url
                .get_or_insert_with(|| format!("https://evnxt.de/audits/{id}"));
            // Erst jetzt ersetzt die neue Fassung die vorigen.
            let new = u.clone();
            for old in &mut self.uploads[..i] {
                if old.holds_quota() && old.same_crawl(&new.account, &new.website, &new.request) {
                    old.removed = true;
                }
            }
        }
        self.recount(i);
    }

    fn abort(&mut self, i: usize) -> Reply {
        let u = &mut self.uploads[i];
        match u.state.as_str() {
            "announced" | "aborted" | "expired" => {
                if u.state == "announced" {
                    u.state = "aborted".into();
                    u.parts.clear();
                }
                data(StatusCode::OK, self.status_json(i))
            }
            _ => error(
                409,
                "already_completed",
                "Der Upload ist schon abgeschlossen",
                json!({"state": u.state}),
            ),
        }
    }
}

fn quota_json(q: &MockQuota) -> Value {
    let mut out = json!({"used": q.used, "limit": q.limit, "unit": q.unit});
    if let Some(at) = &q.renews_at {
        out["renews_at"] = json!(at);
    }
    out
}

/// Fehlende oder ungültige Felder der Anmeldung.
fn invalid_fields(r: &Value) -> Vec<&'static str> {
    let hash = |k: &str| {
        r[k].as_str().is_some_and(|s| {
            s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
    };
    let m = &r["manifest"];
    let text = |k: &str| m[k].as_str().is_some_and(|s| !s.is_empty());
    [
        ("encoding", r["encoding"] == "zstd"),
        ("size_bytes", size(r) > 0),
        (
            "unpacked_bytes",
            r["unpacked_bytes"].as_u64().is_some_and(|n| n > 0),
        ),
        ("sha256", hash("sha256")),
        ("content_sha256", hash("content_sha256")),
        ("scope", r["scope"] == "evnxt"),
        ("manifest.format", text("format")),
        ("manifest.read_api_version", m["read_api_version"].is_u64()),
        ("manifest.schema_version", m["schema_version"].is_u64()),
        ("manifest.app_version", text("app_version")),
        (
            "manifest.crawl_id",
            m["crawl_id"].as_str().is_some_and(is_uuid),
        ),
        ("manifest.start_url", text("start_url")),
        // Pflichtfeld, darf aber `null` sein.
        (
            "manifest.final_url",
            m.get("final_url")
                .is_some_and(|v| v.is_null() || v.is_string()),
        ),
        ("manifest.started_at", started_second(r).is_some()),
        ("manifest.finished_at", text("finished_at")),
        ("manifest.url_count", m["url_count"].is_u64()),
        ("manifest.state", text("state")),
    ]
    .into_iter()
    .filter(|(_, ok)| !ok)
    .map(|(field, _)| field)
    .collect()
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.char_indices().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// Host einer Adresse in Kleinbuchstaben, ohne Userinfo und Port (Punycode setzt der Mock voraus).
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or("", |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = if host.starts_with('[') {
        host.split_inclusive(']').next().unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default()
    };
    host.to_ascii_lowercase()
}

/// Zuordnung nach CLOUD-010: gleich oder Subdomain, ohne führendes `www.`.
fn host_matches(host: &str, domain: &str) -> bool {
    let domain = domain.to_ascii_lowercase();
    let (host, domain) = (
        host.strip_prefix("www.").unwrap_or(host),
        domain.strip_prefix("www.").unwrap_or(&domain),
    );
    !host.is_empty()
        && (host == domain
            || host
                .strip_suffix(domain)
                .is_some_and(|sub| sub.ends_with('.')))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Selbsttest des Mocks: Host-Vergleich und Prüfsumme.
    // spec: CLOUD-010
    #[test]
    fn host_rule_and_hash() {
        for (url, ok) in [
            ("https://example.org/", true),
            ("https://WWW.example.org:8443/a", true),
            ("https://shop.example.org", true),
            ("https://notexample.org/", false),
            ("https://example.org.evil.test/", false),
            ("https://example.org@evil.test/", false),
            ("", false),
        ] {
            assert_eq!(host_matches(&host(url), "example.org"), ok, "{url}");
        }
        assert_eq!(
            sha256_hex([b"a".as_slice(), b"bc"]),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}

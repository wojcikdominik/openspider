// acceptance: independent
//! Unabhängige Abnahmetests zum evnxt-Client (EV-02), nur aus `docs/spec/12-evnxt.md` (CLOUD-001, CLOUD-003,
//! CLOUD-012 Zeitlimits und verlorene Antworten, Abschnitt F mit F1 bis F7) und 04 INTEG-001, -002, -019.
//!
//! Gegenstelle ist ein eigener Server auf Rohbytes (`Server`), nicht der evnxt-Mock: So fällt ein gemeinsamer Irrtum
//! von Client und Mock auf. Kein Test spricht mit dem echten Dienst; Hosts außerhalb von Loopback enden auf `.test`.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use os_fetch::{
    secrets::KeyringSecretStore, MemorySecretStore, SecretBackend, SecretError, SecretStore,
    SecretStoreMut,
};
use os_integrations::evnxt::client::{
    headless_key, service_base, stored_key, FilePart, BASE_ENV, KEY_ENV,
};
use os_integrations::evnxt::{
    ConsentSource, Control, Environment, Evnxt, EvnxtClient, EvnxtConnection, EvnxtCredentials,
    EvnxtError, EvnxtKey, FlowClock, ResumeOrder, SendError, SendOutcome,
};
use os_integrations::ApiCtx;
use os_model::evnxt::{
    AccountInfo, Endpoint, ErrorAction, ErrorCode, FailReason, IdempotencyKey, UploadLimits,
    UploadRequest, UploadState, Website,
};
use os_model::{CrawlConfig, ProxyKind, ProxyMode, Timestamp};
use serde_json::{json, Value};

const KEY: &str = "zQ7-Lm2Xw9Tb4Rk6_Vn8Hs3Jd5Pf1Gc0";
const IDEMPOTENCY: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";
const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Bekannte Testvektoren (FIPS 180-2), nicht mit dem Produkt berechnet.
const SHA_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const SHA_MILLION_A: &str = "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0";

const ENDPOINTS: [Endpoint; 6] = [
    Endpoint::Account,
    Endpoint::Announce,
    Endpoint::Part,
    Endpoint::Status,
    Endpoint::Complete,
    Endpoint::Abort,
];

// ---------------------------------------------------------------------------------------------------------------
// Server auf Rohbytes

/// Eine empfangene Anfrage, wie sie auf der Leitung stand.
#[derive(Clone, Debug)]
struct Seen {
    head: String,
    body: Vec<u8>,
}

impl Seen {
    fn line(&self) -> &str {
        self.head.lines().next().unwrap()
    }
    fn target(&self) -> &str {
        self.line().split(' ').nth(1).unwrap()
    }
    fn header(&self, name: &str) -> Vec<&str> {
        self.head
            .lines()
            .skip(1)
            .filter_map(|l| l.split_once(':'))
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim())
            .collect()
    }
}

enum Reply {
    Bytes(Vec<u8>),
    /// Verbindung schließen, ohne zu antworten.
    Close,
    /// Nie antworten, Verbindung offen halten.
    Hang,
}

struct Server {
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
    connections: Arc<AtomicUsize>,
}

impl Server {
    fn start(reply: impl Fn(usize, &Seen) -> Reply + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Server {
            addr: listener.local_addr().unwrap(),
            seen: Arc::default(),
            connections: Arc::default(),
        };
        let (seen, connections) = (server.seen.clone(), server.connections.clone());
        let reply = Arc::new(reply);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                connections.fetch_add(1, Ordering::SeqCst);
                let (seen, reply) = (seen.clone(), reply.clone());
                std::thread::spawn(move || serve(stream, &seen, reply.as_ref()));
            }
        });
        server
    }
    /// Antwortet auf alles gleich.
    fn fixed(reply: Vec<u8>) -> Server {
        Self::start(move |_, _| Reply::Bytes(reply.clone()))
    }
    fn base(&self) -> String {
        format!("http://{}", self.addr)
    }
    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
    fn only(&self) -> Seen {
        let seen = self.seen();
        assert_eq!(seen.len(), 1, "genau eine Anfrage erwartet: {seen:?}");
        seen[0].clone()
    }
    fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }
}

fn serve(
    mut stream: TcpStream,
    seen: &Mutex<Vec<Seen>>,
    reply: &(dyn Fn(usize, &Seen) -> Reply + Send + Sync),
) {
    let mut buffer = Vec::new();
    loop {
        let Some(request) = read_request(&mut stream, &mut buffer) else {
            return;
        };
        let index = {
            let mut all = seen.lock().unwrap();
            all.push(request.clone());
            all.len() - 1
        };
        match reply(index, &request) {
            Reply::Bytes(b) => {
                if stream.write_all(&b).is_err() {
                    return;
                }
            }
            Reply::Close => return,
            Reply::Hang => loop {
                std::thread::park();
            },
        }
    }
}

fn read_request(stream: &mut TcpStream, buffer: &mut Vec<u8>) -> Option<Seen> {
    let mut chunk = [0u8; 64 * 1024];
    let head_end = loop {
        if let Some(i) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
        }
    };
    let mut seen = Seen {
        head: String::from_utf8(buffer[..head_end].to_vec()).expect("Kopf ist UTF-8"),
        body: Vec::new(),
    };
    let length = seen
        .header("content-length")
        .first()
        .map_or(0, |v| v.parse::<usize>().unwrap());
    while buffer.len() < head_end + length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
        }
    }
    seen.body = buffer[head_end..head_end + length].to_vec();
    buffer.drain(..head_end + length);
    Some(seen)
}

fn http(status: u16, headers: &[(&str, &str)], body: &str) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\n", body.len());
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    out.push_str(body);
    out.into_bytes()
}

fn reply_json(status: u16, body: &Value) -> Vec<u8> {
    http(
        status,
        &[("Content-Type", "application/json")],
        &body.to_string(),
    )
}

fn fail(status: u16, code: &str, message: &str, fields: Value) -> Vec<u8> {
    reply_json(
        status,
        &json!({"error": {"code": code, "message": message, "fields": fields}}),
    )
}

/// F1 mit unbekannten Feldern an jeder Stelle.
fn account_body() -> Value {
    json!({
        "data": {
            "account": {"id": "ws_17", "name": "Muster GmbH", "neu": 1},
            "scopes": ["crawl:read", "crawl:write", "zukunft:alles"],
            "websites": [
                {"id": "w1", "name": "Shop", "domain": "example.org", "uploads_allowed": true, "neu": {},
                 "quota": {"used": 3, "limit": 100, "unit": "uploads_per_month",
                           "renews_at": "2027-01-01T00:00:00+01:00", "neu": []}},
                {"id": "w2", "name": "Ohne Angabe", "domain": "example.net", "uploads_allowed": false},
                {"id": "w3", "name": "Leer", "domain": "example.com", "uploads_allowed": true, "quota": {}},
                {"id": "w4", "name": "Fremde Einheit", "domain": "example.edu", "uploads_allowed": true,
                 "quota": {"used": 1, "limit": 5, "unit": "gigabytes"}}
            ],
            "uploads": {"max_bytes": 2_000_000_000u64, "max_unpacked_bytes": 9_000_000_000u64, "part_bytes": 8_000_000},
            "neu": null
        },
        "meta": {"request_id": "r1"}
    })
}

fn status_body(state: &str) -> Value {
    json!({"data": {
        "upload_id": "upl_9", "website_id": "w1", "state": state, "part_bytes": 1_000_000, "parts": 2,
        "confirmed_parts": [2], "next_part": 1, "expires_at": "2026-12-23T12:00:00+01:00",
        "reason": null, "message": null, "report_url": null, "neu": {"x": [1]}
    }})
}

/// Passende Erfolgsantwort je Endpunkt.
fn success(request: &Seen) -> Vec<u8> {
    if request.target().ends_with("/account") {
        reply_json(200, &account_body())
    } else if request.target().ends_with("/crawl-uploads") {
        reply_json(201, &status_body("announced"))
    } else {
        reply_json(200, &status_body("announced"))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Aufrufe

fn key() -> EvnxtKey {
    EvnxtKey::new(KEY).unwrap()
}

fn ctx(allow_api_override: bool) -> ApiCtx {
    let mut network = os_model::settings::NetworkSettings::default();
    network.proxy.mode = ProxyMode::None;
    ApiCtx {
        cfg: CrawlConfig::default(),
        secrets: Arc::new(MemorySecretStore::new()),
        network,
        allow_api_override,
        quota_ledger: None,
    }
}

fn client(server: &Server) -> EvnxtClient {
    EvnxtClient::with_base(&ctx(true), key(), &server.base()).unwrap()
}

fn upload_json() -> Value {
    json!({
        "encoding": "zstd",
        "unpacked_bytes": 9_000_000,
        "size_bytes": 1_000_003,
        "sha256": SHA_A,
        "content_sha256": SHA_B,
        "scope": "evnxt",
        "manifest": {
            "format": "ospider",
            "read_api_version": 1,
            "schema_version": 9,
            "app_version": "1.2.0-beta.1",
            "crawl_id": "01938f5e-7a10-7cc3-98c4-dc0c0c07398f",
            "start_url": "https://example.org/übersicht?a=1&b=\"2\"",
            "final_url": null,
            "started_at": "2026-12-22T08:00:00.000Z",
            "finished_at": "2026-12-22T08:10:00.000Z",
            "url_count": 1234,
            "state": "Completed"
        }
    })
}

fn upload() -> UploadRequest {
    serde_json::from_value(upload_json()).unwrap()
}

/// Datei aus einer Million `a` und `abc`: zwei Teile mit bekannten Prüfsummen.
struct Package {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
}

fn package() -> Package {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider.zst");
    let mut bytes = vec![b'a'; 1_000_000];
    bytes.extend_from_slice(b"abc");
    std::fs::write(&path, bytes).unwrap();
    Package { _dir: dir, path }
}

impl Package {
    fn part(&self, offset: u64, len: u64) -> FilePart {
        FilePart {
            path: self.path.clone(),
            offset,
            len,
        }
    }
}

/// Ruft einen Endpunkt mit gültigen Angaben auf.
async fn call(c: &EvnxtClient, endpoint: Endpoint, p: &Package) -> Result<String, EvnxtError> {
    let idem: IdempotencyKey = IDEMPOTENCY.parse().unwrap();
    Ok(match endpoint {
        Endpoint::Account => format!("{:?}", c.account().await?),
        Endpoint::Announce => format!("{:?}", c.announce("w1", &idem, &upload()).await?),
        Endpoint::Part => format!(
            "{:?}",
            c.upload_part("upl_9", 2, &p.part(1_000_000, 3), |_| {})
                .await?
        ),
        Endpoint::Status => format!("{:?}", c.status("upl_9").await?),
        Endpoint::Complete => format!("{:?}", c.complete("upl_9").await?),
        Endpoint::Abort => format!("{:?}", c.abort("upl_9").await?),
    })
}

/// Fehler, den ein Endpunkt auf eine feste Antwort meldet.
async fn error_for(endpoint: Endpoint, reply: Vec<u8>) -> EvnxtError {
    let server = Server::fixed(reply);
    let error = call(&client(&server), endpoint, &package())
        .await
        .expect_err("Fehler erwartet");
    server.only();
    error
}

/// Kein Stück des Schlüssels ab acht Zeichen (die Maske nach INTEG-002 zeigt höchstens vier).
#[track_caller]
fn assert_no_key(what: &str, text: &str) {
    let k: Vec<char> = KEY.chars().collect();
    for w in k.windows(8) {
        let piece: String = w.iter().collect();
        assert!(!text.contains(&piece), "Schlüsselstück in {what}");
    }
}

fn all_texts(e: &EvnxtError) -> String {
    let mut out = format!("{e}\n{e:?}\n{e:#?}\n{:?}", e.action());
    if let EvnxtError::Service(s) = e {
        out.push_str(&format!(
            "\n{s}\n{s:?}\n{}\n{}\n{}",
            s.message,
            s.code,
            Value::Object(s.fields.clone())
        ));
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Form der Anfragen

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn f1_is_one_get_with_bearer_key_and_nothing_else() {
    let server = Server::start(|_, r| Reply::Bytes(success(r)));
    let info = client(&server).account().await.unwrap();
    let r = server.only();
    assert_eq!(r.line(), "GET /api/v1/account HTTP/1.1");
    assert_eq!(r.header("authorization"), [format!("Bearer {KEY}")]);
    assert_eq!(r.header("host"), [server.addr.to_string()]);
    assert!(r.body.is_empty());
    assert_eq!(
        r.head.matches(KEY).count(),
        1,
        "Schlüssel nur im Authorization-Header"
    );
    assert_eq!(
        (info.account.id.as_str(), info.account.name.as_str()),
        ("ws_17", "Muster GmbH")
    );
    assert!(info.can_send());
    assert_eq!(info.scopes.len(), 3);
    assert_eq!(info.uploads.max_bytes, 2_000_000_000);
    assert_eq!(info.uploads.max_unpacked_bytes, 9_000_000_000);
    assert_eq!(info.uploads.part_bytes, 8_000_000);
}

// spec: CLOUD-003
// acceptance: independent
#[tokio::test]
async fn quota_belongs_to_the_website_and_missing_values_stay_missing() {
    let server = Server::fixed(reply_json(200, &account_body()));
    let info = client(&server).account().await.unwrap();
    assert_eq!(info.websites.len(), 4);
    let q = info.websites[0].quota.clone().unwrap();
    assert_eq!((q.used, q.limit), (Some(3), Some(100)));
    assert_eq!(q.unit.as_deref(), Some("uploads_per_month"));
    // +01:00 im Vertrag, derselbe Zeitpunkt in UTC.
    assert_eq!(
        q.renews_at,
        Some(Timestamp::from_db("2026-12-31T23:00:00Z").unwrap())
    );
    assert!(info.websites[0].uploads_allowed);
    // „keine Angabe“ darf nicht als 0 ankommen.
    assert_eq!(info.websites[1].quota, None);
    assert!(!info.websites[1].uploads_allowed);
    let empty = info.websites[2].quota.clone().unwrap_or_default();
    assert_eq!(
        (empty.used, empty.limit, empty.renews_at),
        (None, None, None)
    );
    assert!(!info.websites[2].quota_exhausted());
    // Unbekannte Einheit unverändert.
    let q = info.websites[3].quota.clone().unwrap();
    assert_eq!(q.unit.as_deref(), Some("gigabytes"));
    assert_eq!(q.renews_at, None);
}

// spec: CLOUD-003
// acceptance: independent
#[tokio::test]
async fn explicit_null_in_quota_means_no_statement() {
    let mut body = account_body();
    body["data"]["websites"] = json!([
        {"id": "a", "name": "A", "domain": "a.test", "uploads_allowed": true, "quota": null},
        {"id": "b", "name": "B", "domain": "b.test", "uploads_allowed": true,
         "quota": {"used": null, "limit": null, "unit": null, "renews_at": null}}
    ]);
    let server = Server::fixed(reply_json(200, &body));
    let info = client(&server).account().await.unwrap();
    assert_eq!(info.websites[0].quota, None);
    assert_eq!(
        info.websites[1].quota.clone().unwrap_or_default().used,
        None
    );
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn f2_sends_the_agreed_json_and_repeats_byte_for_byte_with_the_same_key() {
    let server = Server::start(|_, r| Reply::Bytes(success(r)));
    let c = client(&server);
    let idem: IdempotencyKey = IDEMPOTENCY.parse().unwrap();
    let first = c.announce("w1", &idem, &upload()).await.unwrap();
    let second = c.announce("w1", &idem, &upload()).await.unwrap();
    assert_eq!(first, second);
    let seen = server.seen();
    assert_eq!(seen.len(), 2, "je Aufruf genau eine Anfrage");
    for r in &seen {
        assert_eq!(r.line(), "POST /api/v1/websites/w1/crawl-uploads HTTP/1.1");
        assert_eq!(r.header("idempotency-key"), [IDEMPOTENCY]);
        assert_eq!(r.header("authorization"), [format!("Bearer {KEY}")]);
        assert_eq!(r.header("content-type").len(), 1);
        assert!(r.header("content-type")[0].starts_with("application/json"));
        assert_eq!(r.head.matches(KEY).count(), 1);
        assert!(!String::from_utf8(r.body.clone()).unwrap().contains(KEY));
    }
    assert_eq!(
        seen[0].body, seen[1].body,
        "gleicher Schlüssel, gleicher Inhalt"
    );

    let mut sent: Value = serde_json::from_slice(&seen[0].body).unwrap();
    let mut expected = upload_json();
    for field in ["started_at", "finished_at"] {
        let text = sent["manifest"][field].as_str().unwrap().to_string();
        // ISO 8601 mit Offset; `from_db` weist Angaben ohne Offset ab.
        assert_eq!(
            Timestamp::from_db(&text).unwrap(),
            Timestamp::from_db(expected["manifest"][field].as_str().unwrap()).unwrap()
        );
        sent["manifest"][field] = Value::Null;
        expected["manifest"][field] = Value::Null;
    }
    assert_eq!(sent, expected, "Felder nach F2, `final_url` auch als null");
    assert!(sent["manifest"]
        .as_object()
        .unwrap()
        .contains_key("final_url"));

    assert_eq!(first.upload_id, "upl_9");
    assert_eq!(first.part_bytes, Some(1_000_000));
    assert_eq!(first.next_part, Some(1));
    assert_eq!(
        first.expires_at,
        Some(Timestamp::from_db("2026-12-23T11:00:00Z").unwrap())
    );
    assert_ne!(IdempotencyKey::new(), IdempotencyKey::new());
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn f3_sends_raw_bytes_with_the_checksum_of_the_part() {
    let server = Server::start(|_, r| Reply::Bytes(success(r)));
    let c = client(&server);
    let p = package();
    let progress = Arc::new(Mutex::new(Vec::new()));
    let log = progress.clone();
    let status = c
        .upload_part("upl_9", 1, &p.part(0, 1_000_000), move |n| {
            log.lock().unwrap().push(n)
        })
        .await
        .unwrap();
    assert_eq!(status.confirmed_parts, [2]);
    c.upload_part("upl_9", 2, &p.part(1_000_000, 3), |_| {})
        .await
        .unwrap();
    let seen = server.seen();
    assert_eq!(seen.len(), 2);
    let expected = [
        (1, vec![b'a'; 1_000_000], SHA_MILLION_A),
        (2, b"abc".to_vec(), SHA_ABC),
    ];
    for (r, (n, body, sha)) in seen.iter().zip(expected) {
        assert_eq!(
            r.line(),
            format!("PUT /api/v1/crawl-uploads/upl_9/parts/{n} HTTP/1.1")
        );
        assert_eq!(r.header("content-type"), ["application/octet-stream"]);
        assert_eq!(r.header("x-part-sha256"), [sha]);
        assert_eq!(r.header("content-length"), [body.len().to_string()]);
        assert!(r.header("transfer-encoding").is_empty());
        assert!(r.header("content-encoding").is_empty());
        assert_eq!(r.header("authorization"), [format!("Bearer {KEY}")]);
        assert!(r.body == body, "Rohdaten von Teil {n}");
    }
    let progress = progress.lock().unwrap();
    assert!(
        progress.windows(2).all(|w| w[0] <= w[1]),
        "Fortschritt fällt nie"
    );
    assert_eq!(progress.last(), Some(&1_000_000));
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn f4_f5_f6_use_the_agreed_methods_and_paths_without_body() {
    let p = package();
    for (endpoint, line) in [
        (Endpoint::Status, "GET /api/v1/crawl-uploads/upl_9 HTTP/1.1"),
        (
            Endpoint::Complete,
            "POST /api/v1/crawl-uploads/upl_9/complete HTTP/1.1",
        ),
        (
            Endpoint::Abort,
            "DELETE /api/v1/crawl-uploads/upl_9 HTTP/1.1",
        ),
    ] {
        let server = Server::start(|_, r| Reply::Bytes(success(r)));
        call(&client(&server), endpoint, &p).await.unwrap();
        let r = server.only();
        assert_eq!(r.line(), line);
        assert!(r.body.is_empty());
        assert!(r.header("transfer-encoding").is_empty());
        assert_eq!(r.header("authorization"), [format!("Bearer {KEY}")]);
    }
}

// spec: CLOUD-013
// acceptance: independent
#[tokio::test]
async fn status_answers_keep_unknown_states_and_reasons() {
    let known = [
        ("announced", UploadState::Announced),
        ("received", UploadState::Received),
        ("processing", UploadState::Processing),
        ("ready", UploadState::Ready),
        ("failed", UploadState::Failed),
        ("aborted", UploadState::Aborted),
        ("expired", UploadState::Expired),
    ];
    for (text, state) in known {
        let server = Server::fixed(reply_json(200, &status_body(text)));
        assert_eq!(client(&server).status("upl_9").await.unwrap().state, state);
    }
    let mut body = status_body("umsortiert");
    body["data"]["reason"] = json!("mondphase");
    body["data"]["message"] = json!("Der Mond steht falsch");
    let server = Server::fixed(reply_json(200, &body));
    let s = client(&server).status("upl_9").await.unwrap();
    assert_eq!(s.state, UploadState::Unknown("umsortiert".into()));
    assert!(
        !s.state.is_final(),
        "unbekannter Zustand wird weiter abgefragt"
    );
    assert_eq!(s.reason, Some(FailReason::Unknown("mondphase".into())));
    assert_eq!(s.message.as_deref(), Some("Der Mond steht falsch"));

    let mut body = status_body("ready");
    body["data"]["report_url"] = json!("https://evnxt.de/audits/9?ansicht=a&b=1#x");
    // Felder, die auf diesen Zustand nicht zutreffen, dürfen fehlen.
    for gone in [
        "next_part",
        "expires_at",
        "confirmed_parts",
        "part_bytes",
        "parts",
    ] {
        body["data"].as_object_mut().unwrap().remove(gone);
    }
    let server = Server::fixed(reply_json(200, &body));
    let s = client(&server).status("upl_9").await.unwrap();
    assert_eq!(
        s.report_url.as_deref(),
        Some("https://evnxt.de/audits/9?ansicht=a&b=1#x")
    );
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn success_without_the_agreed_form_is_never_a_confirmation() {
    let p = package();
    for body in [
        "",
        "<html>Anmeldung im WLAN</html>",
        "{}",
        "[]",
        r#"{"data": null}"#,
        r#"{"data": {}}"#,
        r#"{"upload_id": "upl_9", "state": "received"}"#,
    ] {
        for endpoint in ENDPOINTS {
            let server = Server::fixed(http(200, &[], body));
            let r = call(&client(&server), endpoint, &p).await;
            assert!(r.is_err(), "{endpoint:?} mit {body:?} gilt als Erfolg");
            server.only();
        }
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn service_identifiers_stay_one_path_segment_or_are_refused() {
    let ids = [
        "../../admin",
        "a/b",
        "a?x=1",
        "a#b",
        "a\\b",
        "..",
        ".",
        "",
        "%2e%2e",
        "%2F",
        "ü ß",
        "https://fremd.test/x",
        ".\t.",
        "\n..",
        "..\r",
    ];
    for id in ids {
        for complete in [false, true] {
            let server = Server::start(|_, r| Reply::Bytes(success(r)));
            let c = client(&server);
            let result = if complete {
                c.complete(id).await.map(|_| ())
            } else {
                c.status(id).await.map(|_| ())
            };
            let seen = server.seen();
            if result.is_err() {
                assert!(
                    seen.is_empty(),
                    "{id:?}: abgelehnt, aber gesendet: {}",
                    seen[0].line()
                );
                continue;
            }
            let target = seen[0].target();
            let mut segments: Vec<&str> = target.split('/').collect();
            if complete {
                assert_eq!(segments.pop(), Some("complete"), "{id:?} → {target}");
            }
            assert_eq!(
                &segments[..segments.len() - 1],
                ["", "api", "v1", "crawl-uploads"],
                "{id:?} trifft einen anderen Endpunkt: {target}"
            );
            assert_eq!(decode(segments[segments.len() - 1]), id, "{target}");
        }
    }
}

fn decode(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

// ---------------------------------------------------------------------------------------------------------------
// Genau eine Anfrage, keine Weiterleitung

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn redirects_are_never_followed_on_any_endpoint() {
    let p = package();
    for host in ["127.0.0.1", "localhost"] {
        for status in [301, 302, 303, 307, 308] {
            for endpoint in ENDPOINTS {
                let foreign = Server::start(|_, r| Reply::Bytes(success(r)));
                let location = format!("http://{host}:{}/api/v1/account", foreign.addr.port());
                let server = Server::fixed(http(status, &[("Location", &location)], ""));
                let e = call(&client(&server), endpoint, &p).await.unwrap_err();
                server.only();
                assert_eq!(
                    foreign.connections(),
                    0,
                    "{endpoint:?} {status}: fremder Host kontaktiert"
                );
                assert_no_key("Fehler", &all_texts(&e));
            }
        }
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn redirects_on_the_same_host_are_not_followed_either() {
    let p = package();
    for endpoint in ENDPOINTS {
        let server = Server::start(|i, r| {
            Reply::Bytes(if i == 0 {
                http(308, &[("Location", "/api/v1/account")], "")
            } else {
                success(r)
            })
        });
        assert!(call(&client(&server), endpoint, &p).await.is_err());
        server.only();
    }
}

// spec: CLOUD-001, CLOUD-012
// acceptance: independent
#[tokio::test]
async fn every_failed_call_sends_exactly_one_request() {
    let p = package();
    let replies = [
        fail(500, "neu", "x", json!({})),
        http(502, &[], "<html>Bad Gateway</html>"),
        http(
            503,
            &[("Retry-After", "0")],
            r#"{"error":{"code":"temporarily_unavailable","message":"x"}}"#,
        ),
        http(
            429,
            &[("Retry-After", "0")],
            r#"{"error":{"code":"rate_limit_exceeded","message":"x"}}"#,
        ),
        fail(401, "unauthenticated", "x", json!({})),
        http(408, &[], ""),
    ];
    for reply in replies {
        for endpoint in ENDPOINTS {
            let server = Server::fixed(reply.clone());
            assert!(call(&client(&server), endpoint, &p).await.is_err());
            server.only();
        }
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn lost_answers_are_reported_once_and_not_repeated_by_the_client() {
    let p = package();
    for endpoint in ENDPOINTS {
        // Auf frischer Verbindung.
        let server = Server::start(|_, _| Reply::Close);
        let e = call(&client(&server), endpoint, &p).await.unwrap_err();
        server.only();
        assert!(
            matches!(e.action(), ErrorAction::Retry { .. }),
            "{endpoint:?}: {e:?}"
        );
        // Auf einer schon benutzten Verbindung: Auch hier darf keine Bibliothek heimlich wiederholen.
        let server = Server::start(|i, r| {
            if i == 0 {
                Reply::Bytes(success(r))
            } else {
                Reply::Close
            }
        });
        let c = client(&server);
        c.account().await.unwrap();
        assert!(call(&c, endpoint, &p).await.is_err());
        assert_eq!(server.seen().len(), 2, "{endpoint:?}");
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn a_truncated_answer_is_a_lost_answer() {
    let p = package();
    for endpoint in ENDPOINTS {
        // Ende der Verbindung vor dem angekündigten Ende des Rumpfs.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                if let Some(r) = read_request(&mut s, &mut Vec::new()) {
                    let full = success(&r);
                    let _ = s.write_all(&full[..full.len() - 10]);
                }
            }
        });
        let c = EvnxtClient::with_base(&ctx(true), key(), &format!("http://{addr}")).unwrap();
        let e = call(&c, endpoint, &p).await.unwrap_err();
        assert!(
            matches!(e.action(), ErrorAction::Retry { .. }),
            "{endpoint:?}: {e:?}"
        );
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn an_unreadable_or_short_local_copy_sends_nothing_misleading() {
    let server = Server::start(|_, r| Reply::Bytes(success(r)));
    let c = client(&server);
    let p = package();
    assert!(c
        .upload_part("upl_9", 1, &p.part(0, 1_000_004), |_| {})
        .await
        .is_err());
    std::fs::remove_file(&p.path).unwrap();
    assert!(c
        .upload_part("upl_9", 1, &p.part(0, 10), |_| {})
        .await
        .is_err());
    assert!(server.seen().is_empty());
}

// ---------------------------------------------------------------------------------------------------------------
// F7 Fehler

// spec: CLOUD-012, CLOUD-014
// acceptance: independent
#[tokio::test]
async fn error_codes_lead_to_the_agreed_behaviour() {
    use Endpoint as E;
    use ErrorAction as A;
    let halt = A::HaltUntilReconnect;
    let table: Vec<(E, u16, &str, Value, A)> = vec![
        (E::Account, 401, "unauthenticated", json!({}), halt),
        (E::Part, 401, "key_revoked", json!({}), halt),
        (E::Status, 401, "key_revoked", json!({}), halt),
        (
            E::Announce,
            403,
            "insufficient_scope",
            json!({"required_scope": "crawl:write"}),
            halt,
        ),
        (
            E::Announce,
            402,
            "quota_exhausted",
            json!({"renews_at": "2027-01-01T00:00:00+01:00"}),
            A::QuotaExhausted,
        ),
        (
            E::Part,
            422,
            "validation_failed",
            json!({"expected_bytes": 3}),
            A::Reject,
        ),
        (E::Announce, 403, "not_available", json!({}), A::Reject),
        (
            E::Part,
            409,
            "invalid_state",
            json!({"state": "expired"}),
            A::QueryStatus,
        ),
        (
            E::Complete,
            409,
            "invalid_state",
            json!({"state": "aborted"}),
            A::QueryStatus,
        ),
        (
            E::Part,
            503,
            "temporarily_unavailable",
            json!({}),
            A::Retry { after: None },
        ),
        (
            E::Account,
            404,
            "not_found",
            json!({}),
            A::ServiceUnavailable,
        ),
        (E::Part, 404, "not_found", json!({}), A::UploadUnknown),
        (E::Status, 404, "not_found", json!({}), A::UploadUnknown),
        (E::Complete, 404, "not_found", json!({}), A::UploadUnknown),
        (E::Abort, 404, "not_found", json!({}), A::UploadUnknown),
        (
            E::Announce,
            413,
            "too_large",
            json!({"max_bytes": 5}),
            A::Reject,
        ),
        (
            E::Announce,
            409,
            "already_exists",
            json!({"upload_id": "upl_1", "report_url": "https://evnxt.de/audits/1"}),
            A::UseExisting,
        ),
        (E::Announce, 422, "unsupported_file", json!({}), A::Reject),
        (E::Announce, 422, "source_not_stored", json!({}), A::Reject),
        (E::Announce, 422, "crawl_not_finished", json!({}), A::Reject),
        (
            E::Announce,
            422,
            "domain_mismatch",
            json!({}),
            A::ReloadWebsites,
        ),
        (
            E::Announce,
            409,
            "idempotency_mismatch",
            json!({}),
            A::Reject,
        ),
        (
            E::Part,
            422,
            "part_checksum_mismatch",
            json!({}),
            A::ResendPart,
        ),
        (E::Complete, 409, "parts_missing", json!({}), A::QueryStatus),
        (E::Complete, 422, "checksum_mismatch", json!({}), A::Reject),
        (
            E::Abort,
            409,
            "already_completed",
            json!({}),
            A::QueryStatus,
        ),
    ];
    for (endpoint, status, code, fields, action) in table {
        let e = error_for(
            endpoint,
            fail(status, code, "Meldung des Dienstes", fields.clone()),
        )
        .await;
        assert_eq!(e.action(), action, "{endpoint:?} {status} {code}");
        let EvnxtError::Service(s) = &e else {
            panic!("{code}: {e:?}")
        };
        assert_eq!(s.code.as_str(), code);
        assert!(
            !matches!(s.code, ErrorCode::Unknown(_)),
            "{code} ist bekannt"
        );
        assert_eq!(s.status, status);
        assert_eq!(s.message, "Meldung des Dienstes");
        assert_eq!(
            Value::Object(s.fields.clone()),
            fields,
            "{code}: Zusatzwerte unverändert"
        );
    }
}

// spec: CLOUD-010, CLOUD-012
// acceptance: independent
#[tokio::test]
async fn not_found_on_the_announcement_reloads_the_websites() {
    // F7: „F2: Website unbekannt, Websites neu laden“.
    let e = error_for(
        Endpoint::Announce,
        fail(404, "not_found", "Nicht gefunden", json!({})),
    )
    .await;
    assert_eq!(e.action(), ErrorAction::ReloadWebsites);
}

// spec: CLOUD-014
// acceptance: independent
#[tokio::test]
async fn already_exists_names_upload_and_report_unchanged() {
    // Die Adresse ist länger als eine gekürzte Meldung; gekürzt wäre sie unbrauchbar.
    let url = format!("https://evnxt.de/audits/upl_1?t={}", "abcd".repeat(120));
    let e = error_for(
        Endpoint::Announce,
        fail(
            409,
            "already_exists",
            "Schon vorhanden",
            json!({"upload_id": "upl_1", "state": "ready", "report_url": url}),
        ),
    )
    .await;
    let EvnxtError::Service(s) = e else {
        panic!("{e:?}")
    };
    assert_eq!(s.existing_upload(), Some("upl_1"));
    assert_eq!(s.state(), Some(UploadState::Ready));
    assert_eq!(s.field_str("report_url"), Some(url.as_str()));
    // `report_url` ist `null`, solange der vorhandene Upload nicht `ready` ist.
    let e = error_for(
        Endpoint::Announce,
        fail(
            409,
            "already_exists",
            "Schon vorhanden",
            json!({"upload_id": "upl_1", "state": "processing", "report_url": null}),
        ),
    )
    .await;
    assert_eq!(e.action(), ErrorAction::UseExisting);
    let EvnxtError::Service(s) = e else {
        panic!("{e:?}")
    };
    assert_eq!(s.existing_upload(), Some("upl_1"));
    assert_eq!(s.state(), Some(UploadState::Processing));
    assert_eq!(s.field_str("report_url"), None);
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn extra_values_of_errors_are_readable() {
    let e = error_for(
        Endpoint::Announce,
        fail(
            402,
            "quota_exhausted",
            "x",
            json!({"renews_at": "2027-01-01T00:00:00+01:00"}),
        ),
    )
    .await;
    let EvnxtError::Service(s) = e else {
        panic!("{e:?}")
    };
    assert_eq!(
        s.renews_at(),
        Some(Timestamp::from_db("2026-12-31T23:00:00Z").unwrap())
    );
    let e = error_for(
        Endpoint::Part,
        fail(409, "invalid_state", "x", json!({"state": "received"})),
    )
    .await;
    let EvnxtError::Service(s) = e else {
        panic!("{e:?}")
    };
    assert_eq!(s.state(), Some(UploadState::Received));
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn retry_after_has_priority_and_long_waits_halt() {
    let wait = |s| Some(Duration::from_secs(s));
    for (value, action) in [
        ("2", ErrorAction::Retry { after: wait(2) }),
        ("3600", ErrorAction::Retry { after: wait(3600) }),
        ("7200", ErrorAction::HaltFor(Duration::from_secs(7200))),
    ] {
        let reply = http(
            429,
            &[("Retry-After", value)],
            r#"{"error":{"code":"rate_limit_exceeded","message":"x"}}"#,
        );
        assert_eq!(
            error_for(Endpoint::Part, reply).await.action(),
            action,
            "Retry-After: {value}"
        );
    }
    // Datumsform nach HTTP.
    let reply = http(
        429,
        &[("Retry-After", "Thu, 01 Jan 2099 00:00:00 GMT")],
        r#"{"error":{"code":"rate_limit_exceeded","message":"x"}}"#,
    );
    assert!(matches!(
        error_for(Endpoint::Account, reply).await.action(),
        ErrorAction::HaltFor(_)
    ));
    let reply = http(
        503,
        &[("Retry-After", "17")],
        r#"{"error":{"code":"temporarily_unavailable","message":"x"}}"#,
    );
    assert_eq!(
        error_for(Endpoint::Status, reply).await.action(),
        ErrorAction::Retry { after: wait(17) }
    );
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn unknown_codes_follow_the_status() {
    for (status, retry) in [
        (500, true),
        (502, true),
        (503, true),
        (599, true),
        (400, false),
        (401, false),
        (403, false),
        (409, false),
        (418, false),
        (422, false),
        (429, false),
    ] {
        let e = error_for(
            Endpoint::Announce,
            fail(status, "ganz_neu", "Neue Regel verletzt", json!({"x": 1})),
        )
        .await;
        if retry {
            assert!(
                matches!(e.action(), ErrorAction::Retry { .. }),
                "{status}: {:?}",
                e.action()
            );
        } else {
            assert_eq!(e.action(), ErrorAction::Reject, "{status}");
        }
        assert_eq!(e.code(), Some(&ErrorCode::Unknown("ganz_neu".into())));
        assert!(e.to_string().contains("Neue Regel verletzt"));
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn answers_without_a_code_follow_the_status_table() {
    let bodies = [
        "",
        "<html><h1>Proxy</h1></html>",
        "{}",
        "[1]",
        r#"{"error": "Text"}"#,
        r#"{"error": null}"#,
        r#"{"error": {"message": "nur Text", "fields": null}}"#,
    ];
    for body in bodies {
        for status in [500, 502, 503, 504, 429] {
            let e = error_for(Endpoint::Part, http(status, &[], body)).await;
            assert!(
                matches!(e.action(), ErrorAction::Retry { .. }),
                "{status} {body:?}: {:?}",
                e.action()
            );
        }
        for status in [401, 403] {
            let e = error_for(Endpoint::Complete, http(status, &[], body)).await;
            assert_eq!(
                e.action(),
                ErrorAction::HaltUntilReconnect,
                "{status} {body:?}"
            );
        }
        for status in [400, 402, 413, 422] {
            let e = error_for(Endpoint::Announce, http(status, &[], body)).await;
            assert!(
                !matches!(e.action(), ErrorAction::Retry { .. }),
                "{status} {body:?}"
            );
        }
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn a_404_without_a_code_follows_the_status_table() {
    // F7: „Fehlt `code` ganz, gilt CLOUD-012 nach dem Status.“ Dort: „unbekannt (404)“ → neu anmelden.
    for endpoint in [Endpoint::Part, Endpoint::Status, Endpoint::Complete] {
        let e = error_for(endpoint, http(404, &[], "<html>Not Found</html>")).await;
        assert_eq!(e.action(), ErrorAction::UploadUnknown, "{endpoint:?}");
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn a_404_without_a_code_on_the_account_means_service_unavailable() {
    // Abschnitt F: „ein 404 auf F1 heißt deshalb ‚Dienst nicht verfügbar‘“.
    let e = error_for(Endpoint::Account, http(404, &[], "")).await;
    assert_eq!(e.action(), ErrorAction::ServiceUnavailable);
}

// spec: CLOUD-001, INTEG-001
// acceptance: independent
#[tokio::test]
async fn status_text_names_code_and_message() {
    let e = error_for(
        Endpoint::Account,
        fail(
            401,
            "unauthenticated",
            "Der Schlüssel ist ungültig",
            json!({}),
        ),
    )
    .await;
    assert_eq!(
        format!("Fehler: {e}"),
        "Fehler: 401 Der Schlüssel ist ungültig"
    );
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn service_messages_are_plain_and_shortened() {
    let message = format!("Zeile\u{1b}[31m\u{7}\r\n{}", "lang ".repeat(20_000));
    let e = error_for(
        Endpoint::Announce,
        fail(422, "ganz_neu", &message, json!({"feld": message})),
    )
    .await;
    let EvnxtError::Service(s) = &e else {
        panic!("{e:?}")
    };
    assert!(s.message.starts_with("Zeile"));
    assert!(s.message.chars().count() < 2_000, "Meldung nicht gekürzt");
    for c in ['\u{1b}', '\u{7}', '\r', '\n'] {
        assert!(!s.message.contains(c) && !e.to_string().contains(c));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Schlüssel

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn a_key_echoed_in_errors_never_leaves_the_client() {
    let body = json!({"error": {
        "code": KEY,
        "message": format!("Schlüssel {KEY} abgelehnt (Bearer {KEY}, Anfang {}…, Ende …{})", &KEY[..14], &KEY[12..]),
        "fields": {
            KEY: "als Name",
            "authorization": format!("Bearer {KEY}"),
            "upload_id": KEY,
            "report_url": format!("https://evnxt.de/x?key={KEY}"),
            "liste": [KEY, [KEY], {"tief": {KEY: KEY}}],
            "state": KEY,
            "required_scope": KEY,
        }
    }});
    for endpoint in ENDPOINTS {
        for status in [400, 401, 403, 404, 409, 422, 429, 500, 503] {
            let e = error_for(endpoint, reply_json(status, &body)).await;
            assert_no_key("Fehler", &all_texts(&e));
        }
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn shortening_a_message_never_uncovers_a_piece_of_the_key() {
    let server = Server::start(|i, _| {
        let message = format!("{}{KEY}{}", "x".repeat(i), "y".repeat(400));
        Reply::Bytes(fail(422, "ganz_neu", &message, json!({"feld": message})))
    });
    let c = client(&server);
    for _ in 0..600 {
        let e = c.account().await.unwrap_err();
        assert_no_key("gekürzter Meldung", &all_texts(&e));
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn a_key_echoed_in_success_answers_is_removed() {
    let mut account = account_body();
    account["data"]["account"]["name"] = json!(format!("Konto {KEY}"));
    account["data"]["websites"][0]["name"] = json!(KEY);
    account["data"]["scopes"] = json!(["crawl:write", KEY]);
    let server = Server::fixed(reply_json(200, &account));
    let info = client(&server).account().await.unwrap();
    assert!(!format!("{info:?}").contains(KEY));
    let mut status = status_body("failed");
    status["data"]["reason"] = json!(KEY);
    status["data"]["message"] = json!(format!("Bearer {KEY}, {}", &KEY[..16]));
    status["data"]["report_url"] = json!(format!("https://evnxt.de/?k={KEY}"));
    let server = Server::fixed(reply_json(200, &status));
    let s = client(&server).status("upl_9").await.unwrap();
    assert!(!format!("{s:?}").contains(KEY));
    assert_no_key("message", s.message.as_deref().unwrap());
}

/// Sammelt alle Ereignisse und Spannen aller Bibliotheken ab Stufe TRACE.
struct Collector;
static LOG: OnceLock<Mutex<String>> = OnceLock::new();

struct Text<'a>(&'a mut String);
impl tracing::field::Visit for Text<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.push_str(&format!("{}={value:?} ", field.name()));
    }
}

impl tracing::Subscriber for Collector {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        span.record(&mut Text(&mut LOG.get().unwrap().lock().unwrap()));
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        values.record(&mut Text(&mut LOG.get().unwrap().lock().unwrap()));
    }
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut Text(&mut LOG.get().unwrap().lock().unwrap()));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

fn collect_log() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        LOG.set(Mutex::default()).unwrap();
        tracing::subscriber::set_global_default(Collector).unwrap();
    });
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn one_website_with_an_unusable_id_is_left_out_and_only_counted_in_the_log() {
    collect_log();
    let mut body = account_body();
    let bad = "../fremde-kennung-4711";
    body["data"]["websites"][1]["id"] = json!(bad);
    let server = Server::fixed(reply_json(200, &body));
    let info = client(&server).account().await.unwrap();
    server.only();
    assert_eq!(info.account.id, "ws_17", "das Konto bleibt nutzbar");
    let ids: Vec<&str> = info.websites.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(ids, ["w1", "w3", "w4"]);
    let log = LOG.get().unwrap().lock().unwrap().clone();
    assert!(!log.contains("fremde-kennung-4711"), "Wert im Protokoll");
    assert!(log.contains("=1 "), "Zahl der ausgelassenen Websites fehlt");
}

// spec: CLOUD-001, INTEG-002
// acceptance: independent
#[tokio::test]
async fn the_key_is_in_no_log_line_even_at_trace_level() {
    collect_log();
    tracing::info!("Probe des Sammlers");
    let p = package();
    for endpoint in ENDPOINTS {
        let server = Server::start(|i, r| match i % 3 {
            0 => Reply::Bytes(success(r)),
            1 => Reply::Bytes(fail(
                401,
                "unauthenticated",
                &format!("Schlüssel {KEY}"),
                json!({"k": KEY}),
            )),
            _ => Reply::Close,
        });
        let c = client(&server);
        for _ in 0..3 {
            let _ = call(&c, endpoint, &p).await;
        }
    }
    let log = LOG.get().unwrap().lock().unwrap().clone();
    assert!(
        log.contains("Probe des Sammlers"),
        "Sammler ist nicht aktiv"
    );
    assert_no_key("Log", &log);
}

// spec: CLOUD-001
// acceptance: independent
#[test]
fn debug_output_never_shows_the_key() {
    let c = EvnxtClient::with_base(&ctx(true), key(), "http://127.0.0.1:9").unwrap();
    let k = key();
    assert_no_key("Debug", &format!("{c:?} {c:#?} {k:?} {k:#?}"));
    // Ein Schlüssel, der in keinem Header stehen darf, wird ohne Wert abgelehnt.
    let broken = EvnxtKey::new(&format!("{KEY}\n{KEY}")).unwrap();
    let e = EvnxtClient::with_base(&ctx(true), broken, "http://127.0.0.1:9").unwrap_err();
    assert_no_key("Fehler", &all_texts(&e));
}

/// Gesperrter Schlüsselbund.
struct Locked;
impl SecretStore for Locked {
    fn get(&self, _: &str) -> Option<String> {
        None
    }
    fn try_get(&self, _: &str) -> Result<Option<String>, SecretError> {
        Err(SecretError::new("gesperrt"))
    }
}
impl SecretStoreMut for Locked {
    fn set(&self, _: &str, _: &str) -> Result<(), SecretError> {
        Err(SecretError::new("gesperrt"))
    }
    fn delete(&self, _: &str) -> Result<(), SecretError> {
        Err(SecretError::new("gesperrt"))
    }
    fn backend(&self) -> SecretBackend {
        SecretBackend::Keyring
    }
}

// spec: CLOUD-001, INTEG-002
// acceptance: independent
#[test]
fn the_key_lives_under_the_account_evnxt_and_disconnect_removes_it() {
    assert_eq!(KeyringSecretStore::DEFAULT_SERVICE, "OpenSpider");
    let store = Arc::new(MemorySecretStore::new());
    let c = EvnxtCredentials::new(store.clone());
    assert!(c.key().unwrap().is_none());
    assert!(c.connect(key(), true).unwrap());
    assert_eq!(store.get("evnxt").as_deref(), Some(KEY));
    assert!(
        format!("{store:?}").contains('1'),
        "genau ein Eintrag: {store:?}"
    );
    // Neustart: neue Instanz über demselben Schlüsselbund.
    let restarted = EvnxtCredentials::new(store.clone());
    assert!(restarted.key().unwrap() == Some(key()));
    // Kontowechsel überschreibt den Eintrag.
    c.connect(EvnxtKey::new("anderer-schluessel").unwrap(), true)
        .unwrap();
    assert_eq!(store.get("evnxt").as_deref(), Some("anderer-schluessel"));
    c.disconnect().unwrap();
    assert!(store.get("evnxt").is_none());
    assert!(c.key().unwrap().is_none());
    assert!(stored_key(store.as_ref()).unwrap().is_none());
}

// spec: INTEG-002
// acceptance: independent
#[test]
fn without_remembering_the_key_is_gone_after_a_restart() {
    let store = Arc::new(MemorySecretStore::new());
    let c = EvnxtCredentials::new(store.clone());
    // Auch ein früher gemerkter Schlüssel darf danach nicht wieder auftauchen.
    c.connect(EvnxtKey::new("frueherer-schluessel").unwrap(), true)
        .unwrap();
    c.connect(key(), false).unwrap();
    assert!(c.key().unwrap() == Some(key()), "in dieser Sitzung nutzbar");
    assert!(store.get("evnxt").is_none());
    assert!(EvnxtCredentials::new(store).key().unwrap().is_none());
}

// spec: INTEG-002
// acceptance: independent
#[test]
fn a_locked_keychain_leaves_the_key_usable_for_the_session() {
    for remember in [true, false] {
        let c = EvnxtCredentials::new(Arc::new(Locked));
        if let Err(e) = c.connect(key(), remember) {
            assert_no_key("Meldung", &all_texts(&e));
        }
        assert!(
            c.key().unwrap() == Some(key()),
            "merken = {remember}: Schlüssel gilt für die Sitzung"
        );
        let _ = c.disconnect();
        assert!(!matches!(c.key(), Ok(Some(_))));
    }
    let e = stored_key(&Locked).unwrap_err();
    assert!(e.to_string().contains("Schlüsselbund"), "{e}");
}

// ---------------------------------------------------------------------------------------------------------------
// Dienstadresse

// spec: CLOUD-001
// acceptance: independent
#[test]
fn only_https_or_loopback_addresses_are_accepted() {
    for bad in [
        "http://evnxt.de",
        "http://evnxt.test",
        "http://127.0.0.1.evnxt.test",
        "http://localhost.evnxt.test",
        "http://127.0.0.1@evnxt.test",
        "http://0.0.0.0",
        "http://10.0.0.1",
        "http://192.168.1.2:8080",
        "http://[2001:db8::1]",
        "HTTP://EVNXT.TEST",
        "ftp://127.0.0.1",
        "file:///etc/hosts",
        "evnxt.test",
        "",
    ] {
        let r = EvnxtClient::with_base(&ctx(true), key(), bad);
        assert!(r.is_err(), "{bad} wird angenommen");
        assert_no_key("Fehler", &all_texts(&r.unwrap_err()));
    }
    for good in [
        "https://evnxt.test",
        "http://127.0.0.1:1",
        "http://localhost:1",
        "http://[::1]:1",
    ] {
        assert!(
            EvnxtClient::with_base(&ctx(true), key(), good).is_ok(),
            "{good} wird abgelehnt"
        );
    }
}

/// Läuft nur im Kindprozess mit eigener Umgebung ([`child`]); sonst ohne Wirkung.
#[tokio::test]
async fn child_probe() {
    let Ok(mode) = std::env::var("EV02_ACCEPTANCE_CHILD") else {
        return;
    };
    let allow = mode.contains("allow");
    match service_base(allow) {
        Ok(url) => println!("BASE<{url}>"),
        Err(e) => println!("BASE-FEHLER<{e}>"),
    }
    if let Ok(c) = EvnxtClient::new(&ctx(allow), key()) {
        println!("CLIENT<{}>", c.base());
        // Nie den echten Dienst ansprechen.
        if c.base().scheme() == "http" {
            println!("ANFRAGE<{}>", c.account().await.is_ok());
        }
    } else {
        println!("CLIENT-FEHLER<>");
    }
    let store = MemorySecretStore::new();
    let show = |r: Result<EvnxtKey, EvnxtError>| match r {
        Ok(k) if k.expose() == "aus-der-umgebung" => "umgebung".to_string(),
        Ok(k) if k == key() => "schluesselbund".to_string(),
        Ok(_) => "falsch".to_string(),
        Err(e) => format!("fehler {e:?}"),
    };
    println!("LEER<{}>", show(headless_key(&store)));
    store.set("evnxt", KEY);
    println!("VOLL<{}>", show(headless_key(&store)));
    println!("GESPERRT<{}>", show(headless_key(&Locked)));
}

fn child(mode: &str, env: &[(&str, &str)]) -> String {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_probe", "--nocapture"])
        .env("EV02_ACCEPTANCE_CHILD", mode)
        .env_remove(BASE_ENV)
        .env_remove(KEY_ENV)
        .envs(env.iter().copied())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap() + &String::from_utf8_lossy(&out.stderr);
    assert_no_key("Ausgabe des Kindprozesses", &text);
    text
}

// spec: CLOUD-001, INTEG-019
// acceptance: independent
#[test]
fn the_address_is_built_in_and_the_override_needs_a_release() {
    assert_eq!(BASE_ENV, "OPENSPIDER_API_BASE_EVNXT");
    let out = child("plain", &[]);
    assert!(out.contains("BASE<https://evnxt.de/>"), "{out}");
    assert!(out.contains("CLIENT<https://evnxt.de/>"), "{out}");

    let server = Server::start(|_, r| Reply::Bytes(success(r)));
    let base = server.base();
    // Mit ausdrücklicher Freigabe wirkt die Variable in jedem Build.
    let out = child("allow", &[("OPENSPIDER_API_BASE_EVNXT", &base)]);
    assert!(out.contains("ANFRAGE<true>"), "{out}");
    assert_eq!(server.seen().len(), 1);
    // Ohne Freigabe nur in Debug- und Testbuilds; im Release bleibt sie wirkungslos.
    let out = child("plain", &[("OPENSPIDER_API_BASE_EVNXT", &base)]);
    if cfg!(debug_assertions) {
        assert_eq!(server.seen().len(), 2, "{out}");
    } else {
        assert!(out.contains("BASE<https://evnxt.de/>"), "{out}");
        assert!(out.contains("CLIENT<https://evnxt.de/>"), "{out}");
        assert_eq!(server.seen().len(), 1);
        let c = EvnxtClient::with_base(&ctx(false), key(), &base).unwrap();
        assert_eq!(c.base().as_str(), "https://evnxt.de/");
    }
    // Auch über die Variable kein `http` außerhalb von Loopback.
    let out = child(
        "allow",
        &[("OPENSPIDER_API_BASE_EVNXT", "http://evnxt.test")],
    );
    assert!(out.contains("BASE-FEHLER<"), "{out}");
    assert!(out.contains("CLIENT-FEHLER<"), "{out}");
}

// spec: CLOUD-001
// acceptance: independent
#[test]
fn the_environment_key_wins_over_the_keychain() {
    assert_eq!(KEY_ENV, "OPENSPIDER_EVNXT_KEY");
    let out = child("plain", &[("OPENSPIDER_EVNXT_KEY", "aus-der-umgebung")]);
    for line in ["LEER<umgebung>", "VOLL<umgebung>", "GESPERRT<umgebung>"] {
        assert!(out.contains(line), "{out}");
    }
    let out = child("plain", &[]);
    assert!(out.contains("LEER<fehler"), "{out}");
    assert!(out.contains("VOLL<schluesselbund>"), "{out}");
    assert!(out.contains("GESPERRT<fehler"), "{out}");
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn the_proxy_applies_and_never_sees_the_key_of_an_https_service() {
    let proxy = Server::fixed(http(502, &[], ""));
    let mut ctx = ctx(true);
    ctx.network.proxy.mode = ProxyMode::Manual;
    ctx.network.proxy.kind = ProxyKind::Http;
    ctx.network.proxy.host = "127.0.0.1".into();
    ctx.network.proxy.port = proxy.addr.port();
    let c = EvnxtClient::with_base(&ctx, key(), "https://evnxt.test").unwrap();
    assert!(c.account().await.is_err());
    let r = proxy.only();
    assert_eq!(r.line(), "CONNECT evnxt.test:443 HTTP/1.1");
    assert_no_key("Anfrage an den Proxy", &r.head);
}

// ---------------------------------------------------------------------------------------------------------------
// Zeitlimits (simulierte Zeit, Voreinstellungen des Produkts)

/// Baut die Verbindung in Echtzeit auf und hält dann die Uhr an: Danach springt sie nur, wenn nichts mehr läuft.
async fn warmed(server: &Server) -> EvnxtClient {
    let c = client(server);
    c.account().await.unwrap();
    tokio::time::pause();
    c
}

fn hanging_after_first() -> Server {
    Server::start(|i, r| {
        if i == 0 {
            Reply::Bytes(success(r))
        } else {
            Reply::Hang
        }
    })
}

// spec: CLOUD-001, CLOUD-012, INTEG-001
// acceptance: independent
#[tokio::test]
async fn requests_without_crawl_data_time_out_after_30_seconds() {
    let p = package();
    for endpoint in ENDPOINTS {
        if endpoint == Endpoint::Part {
            continue;
        }
        let server = hanging_after_first();
        let c = warmed(&server).await;
        let start = tokio::time::Instant::now();
        let e = call(&c, endpoint, &p).await.unwrap_err();
        let waited = start.elapsed();
        tokio::time::resume();
        assert_eq!(
            format!("Fehler: {e}"),
            "Fehler: Zeitüberschreitung nach 30 s",
            "{endpoint:?}"
        );
        assert!(
            waited >= Duration::from_secs(30) && waited < Duration::from_secs(31),
            "{endpoint:?}: {waited:?} (simuliert)"
        );
        assert!(matches!(e.action(), ErrorAction::Retry { .. }));
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn a_part_without_any_byte_for_60_seconds_is_given_up() {
    let server = hanging_after_first();
    let c = warmed(&server).await;
    let start = tokio::time::Instant::now();
    let e = call(&c, Endpoint::Part, &package()).await.unwrap_err();
    let waited = start.elapsed();
    assert!(
        waited >= Duration::from_secs(60) && waited < Duration::from_secs(62),
        "{waited:?} (simuliert)"
    );
    assert!(matches!(e.action(), ErrorAction::Retry { .. }), "{e:?}");
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn a_slow_but_steady_part_has_no_total_limit() {
    const MIB: usize = 1024 * 1024;
    const SIZE: usize = 16 * MIB;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gross.zst");
    std::fs::write(&path, vec![7u8; SIZE]).unwrap();

    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.set_recv_buffer_size(64 * 1024).unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let listener = socket.listen(8).unwrap().into_std().unwrap();
    listener.set_nonblocking(false).unwrap();
    let addr = listener.local_addr().unwrap();
    // Die Gegenstelle läuft als `spawn_blocking`: Solange sie arbeitet, springt die simulierte Uhr nicht von selbst. Sonst
    // spränge sie auf die Frist des Clients, während die Gegenstelle auf Bytes wartet, die der Kernel noch nicht zugestellt
    // hat. Zeit vergeht nur in den Pausen der Gegenstelle, je 5 s nach jedem MiB.
    let (pause, mut pauses) = tokio::sync::mpsc::channel::<std::sync::mpsc::Sender<()>>(1);
    tokio::spawn(async move {
        while let Some(over) = pauses.recv().await {
            tokio::time::advance(Duration::from_secs(5)).await;
            let _ = over.send(());
        }
    });
    let server = tokio::task::spawn_blocking(move || {
        fn read_head(s: &mut TcpStream) {
            let (mut head, mut byte) = (Vec::new(), [0u8; 1]);
            while !head.ends_with(b"\r\n\r\n") {
                s.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
        }
        let (mut s, _) = listener.accept().unwrap();
        read_head(&mut s);
        s.write_all(&reply_json(200, &account_body())).unwrap();
        read_head(&mut s);
        let mut block = vec![0u8; MIB];
        for _ in 0..SIZE / MIB {
            s.read_exact(&mut block).unwrap();
            let (over, wait) = std::sync::mpsc::channel();
            pause.blocking_send(over).unwrap();
            wait.recv().unwrap();
        }
        s.write_all(&reply_json(200, &status_body("announced")))
            .unwrap();
    });
    let c = EvnxtClient::with_base(&ctx(true), key(), &format!("http://{addr}")).unwrap();
    c.account().await.unwrap();
    tokio::time::pause();
    let start = tokio::time::Instant::now();
    let part = FilePart {
        path,
        offset: 0,
        len: SIZE as u64,
    };
    c.upload_part("upl_9", 1, &part, |_| {}).await.unwrap();
    assert!(
        start.elapsed() >= Duration::from_secs(70),
        "{:?} (simuliert)",
        start.elapsed()
    );
    server.await.unwrap();
}

// ---------------------------------------------------------------------------------------------------------------
// Kennungen als Zahl und echte Antworten des Dienstes (Abschnitt F, „Typ der Kennungen“, „Echte Antworten“)

fn templates() -> Vec<Value> {
    let all: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/evnxt/antworten.json")).unwrap();
    assert_eq!(all.len(), 20);
    all
}

fn template(name: &str) -> (u16, String) {
    let t = templates()
        .into_iter()
        .find(|t| t["name"] == name)
        .unwrap_or_else(|| panic!("Vorlage {name}"));
    (
        t["status"].as_u64().unwrap() as u16,
        t["raw"].as_str().unwrap().to_string(),
    )
}

/// Antwort der Vorlage, Byte für Byte.
fn real(name: &str) -> Vec<u8> {
    let (status, raw) = template(name);
    http(status, &[("Content-Type", "application/json")], &raw)
}

// spec: CLOUD-001, CLOUD-012, CLOUD-013, CLOUD-014
// acceptance: independent
#[tokio::test]
async fn every_real_answer_is_understood() {
    use ErrorAction as A;
    let uuid = "7bf7435a-4617-442b-bd28-a5a94f0258a2";
    let p = package();
    let idem: IdempotencyKey = IDEMPOTENCY.parse().unwrap();
    for t in templates() {
        let name = t["name"].as_str().unwrap();
        let path = t["path"].as_str().unwrap().replace("{id}", uuid);
        let (status, raw) = template(name);
        let body: Value = serde_json::from_str(&raw).unwrap();
        let server = Server::fixed(real(name));
        let c = client(&server);
        let method = t["method"].as_str().unwrap();
        let mut account = None;
        let result = if path == "/account" {
            c.account().await.map(|a| {
                account = Some(a);
                None
            })
        } else if let Some(site) = path.strip_prefix("/websites/") {
            let site = site.split('/').next().unwrap();
            c.announce(site, &idem, &upload()).await.map(Some)
        } else if let Some(n) = path.split("/parts/").nth(1) {
            c.upload_part(uuid, n.parse().unwrap(), &p.part(1_000_000, 3), |_| {})
                .await
                .map(Some)
        } else if path.ends_with("/complete") {
            c.complete(uuid).await.map(Some)
        } else if method == "DELETE" {
            c.abort(uuid).await.map(Some)
        } else {
            c.status(uuid).await.map(Some)
        };
        assert_eq!(
            server.only().line(),
            format!("{method} /api/v1{path} HTTP/1.1"),
            "{name}"
        );
        let data = &body["data"];
        match result {
            Ok(None) => {
                let a = account.unwrap();
                assert_eq!(
                    (a.account.id.as_str(), a.account.name.as_str()),
                    ("1", "Lokaler Test")
                );
                assert_eq!(a.websites.len(), 1);
                let w = &a.websites[0];
                assert_eq!((w.id.as_str(), w.domain.as_str()), ("1", "example.org"));
                let q = w.quota.clone().unwrap();
                assert_eq!((q.used, q.limit), (Some(0), Some(4)));
                assert_eq!(a.uploads.max_unpacked_bytes, 4_294_967_296);
            }
            Ok(Some(s)) => {
                assert_eq!(status / 100, 2, "{name}");
                assert_eq!(json!(s.upload_id), data["upload_id"], "{name}");
                assert_eq!(s.website_id.as_deref(), Some("1"), "{name}");
                assert_eq!(json!(s.state.as_str()), data["state"], "{name}");
                assert!(!matches!(s.state, UploadState::Unknown(_)), "{name}");
                assert_eq!(json!(s.part_bytes), data["part_bytes"], "{name}");
                assert_eq!(json!(s.parts), data["parts"], "{name}");
                assert_eq!(json!(s.confirmed_parts), data["confirmed_parts"], "{name}");
                assert_eq!(json!(s.next_part), data["next_part"], "{name}");
                assert_eq!(
                    s.expires_at,
                    data["expires_at"]
                        .as_str()
                        .map(|t| Timestamp::from_db(t).unwrap()),
                    "{name}"
                );
                assert_eq!(
                    json!(s.reason.as_ref().map(FailReason::as_str)),
                    data["reason"],
                    "{name}"
                );
                assert!(!matches!(s.reason, Some(FailReason::Unknown(_))), "{name}");
                assert_eq!(json!(s.message), data["message"], "{name}");
                assert_eq!(json!(s.report_url), data["report_url"], "{name}");
            }
            Err(EvnxtError::Service(e)) => {
                let error = &body["error"];
                assert_eq!(e.status, status, "{name}");
                assert_eq!(json!(e.code.as_str()), error["code"], "{name}");
                assert!(!matches!(e.code, ErrorCode::Unknown(_)), "{name}");
                assert_eq!(json!(e.message), error["message"], "{name}");
                assert_eq!(
                    Value::Object(e.fields.clone()),
                    error["fields"],
                    "{name}: `fields` unverändert"
                );
                let action = match name {
                    "f6_already_completed" | "f5_parts_missing" => A::QueryStatus,
                    "f2_already_exists_received" | "f2_already_exists_ready" => A::UseExisting,
                    "f2_quota_exhausted" => A::QuotaExhausted,
                    "f2_validation_failed"
                    | "f3_validation_failed_size"
                    | "f3_validation_failed_range" => A::Reject,
                    "f3_part_checksum_mismatch" => A::ResendPart,
                    "f2_not_found" => A::ReloadWebsites,
                    "unauthenticated" => A::HaltUntilReconnect,
                    other => panic!("Vorlage ohne Erwartung: {other}"),
                };
                assert_eq!(e.action(), action, "{name}");
                let expected = (name == "f3_validation_failed_size").then_some(5);
                assert_eq!(e.expected_bytes(), expected, "{name}");
                if name.starts_with("f2_already_exists") {
                    assert_eq!(e.existing_upload(), Some(uuid), "{name}");
                }
            }
            Err(e) => panic!("{name}: {e:?}"),
        }
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn numeric_and_text_ids_are_the_same_id() {
    let answer = |account: Value, site: Value| {
        let mut body = account_body();
        body["data"]["account"]["id"] = account;
        body["data"]["websites"][0]["id"] = site;
        reply_json(200, &body)
    };
    for (number, text) in [
        (json!(35), "35"),
        (json!(0), "0"),
        (json!(u64::MAX), "18446744073709551615"),
    ] {
        let numeric = Server::fixed(answer(number.clone(), number.clone()));
        let textual = Server::fixed(answer(json!(text), json!(text)));
        let a = client(&numeric).account().await.unwrap();
        let b = client(&textual).account().await.unwrap();
        assert_eq!(a, b);
        assert_eq!(a.account.id, text);
        assert_eq!(a.websites[0].id, text);

        let mut status = status_body("announced");
        status["data"]["website_id"] = number;
        let server = Server::start({
            let reply = reply_json(201, &status);
            move |_, _| Reply::Bytes(reply.clone())
        });
        let idem: IdempotencyKey = IDEMPOTENCY.parse().unwrap();
        let s = client(&server)
            .announce(&a.websites[0].id, &idem, &upload())
            .await
            .unwrap();
        assert_eq!(s.website_id.as_deref(), Some(text));
        // In der Adresse dezimal.
        assert_eq!(
            server.only().target(),
            format!("/api/v1/websites/{text}/crawl-uploads")
        );
    }
}

fn unusable_ids() -> Vec<Value> {
    vec![
        json!(3.5),
        json!(-1),
        json!(null),
        json!({"id": 35}),
        json!([35]),
        json!(true),
        json!(""),
        json!(".."),
        json!("a/b"),
    ]
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn unusable_id_types_drop_the_website_but_never_the_account() {
    for bad in unusable_ids() {
        let mut body = account_body();
        body["data"]["websites"][0]["id"] = bad.clone();
        let server = Server::fixed(reply_json(200, &body));
        let info = client(&server).account().await.unwrap();
        let ids: Vec<&str> = info.websites.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["w2", "w3", "w4"], "{bad}");
        // Ohne Konto-ID ist keine Zuordnung möglich.
        let mut body = account_body();
        body["data"]["account"]["id"] = bad.clone();
        let server = Server::fixed(reply_json(200, &body));
        assert!(client(&server).account().await.is_err(), "Konto-ID {bad}");
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn unusable_id_types_in_upload_answers_are_never_taken_over() {
    for bad in unusable_ids() {
        let mut body = status_body("announced");
        body["data"]["upload_id"] = bad.clone();
        let server = Server::fixed(reply_json(200, &body));
        assert!(
            client(&server).status("upl_9").await.is_err(),
            "upload_id {bad}"
        );
        let mut body = status_body("announced");
        body["data"]["website_id"] = bad.clone();
        let server = Server::fixed(reply_json(200, &body));
        if let Ok(s) = client(&server).status("upl_9").await {
            assert_eq!(s.website_id, None, "website_id {bad}");
        }
        let e = error_for(
            Endpoint::Announce,
            fail(409, "already_exists", "x", json!({"upload_id": bad})),
        )
        .await;
        let EvnxtError::Service(s) = e else {
            panic!("{e:?}")
        };
        assert_eq!(s.existing_upload(), None, "{bad}");
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn an_empty_website_name_shows_the_domain() {
    let mut body = account_body();
    body["data"]["account"]["name"] = json!("Müller & Söhne <b>„Größe“</b>");
    body["data"]["websites"][0]["name"] = json!("");
    body["data"]["websites"][1]["name"] = json!("Zoë's \"Shop\" & Co.");
    let server = Server::fixed(reply_json(200, &body));
    let info = client(&server).account().await.unwrap();
    assert_eq!(info.account.name, "Müller & Söhne <b>„Größe“</b>");
    assert_eq!(info.websites[0].display_name(), "example.org");
    assert_eq!(info.websites[1].display_name(), "Zoë's \"Shop\" & Co.");
}

/// Uhr, bei der jede Wartezeit sofort vergangen ist.
struct JumpingClock(Arc<Mutex<Duration>>);

impl os_model::Clock for JumpingClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_db("2026-12-22T12:00:00Z")
            .unwrap()
            .plus(*self.0.lock().unwrap())
    }
    fn monotonic(&self) -> Duration {
        *self.0.lock().unwrap()
    }
}

impl FlowClock for JumpingClock {
    fn sleep(&self, duration: Duration) -> os_integrations::BoxFuture<'static, ()> {
        *self.0.lock().unwrap() += duration;
        Box::pin(tokio::task::yield_now())
    }
}

/// Setzt einen angemeldeten Upload aus zwei Teilen (`abc`, `abc`) fort, von dem lokal kein Teil als bestätigt gilt.
async fn resume_against(
    server: &Server,
    clock: Arc<Mutex<Duration>>,
) -> Result<SendOutcome, SendError> {
    let dir = tempfile::tempdir().unwrap();
    let package = dir.path().join("kopie.zst");
    std::fs::write(&package, b"abcabc").unwrap();
    let env = Environment {
        clock: Arc::new(JumpingClock(clock)),
        ..Environment::default()
    };
    let evnxt = Evnxt::with_environment(dir.path(), env).unwrap();
    let mut request = upload();
    request.size_bytes = 6;
    request.sha256 = "bbb59da3af939f7af5f360f2ceb80a496e3bae1cd87dde426db0ae40677e1c2c".into();
    let info: os_model::evnxt::AccountInfo = {
        let (_, raw) = template("f1_account");
        let body: Value = serde_json::from_str(&raw).unwrap();
        serde_json::from_value(body["data"].clone()).unwrap()
    };
    let crawl_id = request.manifest.crawl_id;
    let mut entry = os_store::registry::evnxt::JournalEntry::new(
        IDEMPOTENCY.parse().unwrap(),
        &info.account,
        &info.websites[0],
        request,
        package,
        Timestamp::from_db("2026-12-22T11:59:00Z").unwrap(),
    );
    entry.upload_id = Some("7bf7435a-4617-442b-bd28-a5a94f0258a2".into());
    entry.part_bytes = Some(3);
    entry.state = Some(UploadState::Announced);
    evnxt.journal().put(&entry).unwrap();
    let connection = EvnxtConnection::with_base(&ctx(true), key(), &server.base()).unwrap();
    let order = ResumeOrder {
        crawl_id,
        website_id: info.websites[0].id.clone(),
        consent: ConsentSource::ThisCall,
        max_halt: Some(Duration::from_secs(600)),
        rebuild: None,
    };
    tokio::time::timeout(
        Duration::from_secs(60),
        evnxt.resume(&connection, order, &Control::default()),
    )
    .await
    .expect("Vorgang endet nicht")
}

/// Zahl der Anfragen mit dieser Methode, deren Ziel so endet.
fn count(server: &Server, method: &str, end: &str) -> usize {
    server
        .seen()
        .iter()
        .filter(|r| r.line().starts_with(method) && r.target().ends_with(end))
        .count()
}

#[track_caller]
fn assert_transferred(outcome: Result<SendOutcome, SendError>, state: &str) {
    match outcome {
        Ok(SendOutcome::Sent(e)) => {
            assert_eq!(e.state.as_ref().map(UploadState::as_str), Some(state));
            assert_eq!(e.package, None, "lokale Kopie ist gelöscht");
        }
        other => panic!("nicht übertragen: {other:?}"),
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn received_with_no_confirmed_parts_sends_nothing_again() {
    // „ab `received` zählt nur `state`, die App überträgt dann keinen Teil erneut“, auch wenn lokal kein Teil bestätigt ist.
    for (name, state) in [
        ("f5_received", "received"),
        ("f4_processing", "processing"),
        ("f4_ready", "ready"),
    ] {
        let server = Server::start(move |_, r| {
            Reply::Bytes(real(if r.target().ends_with("/account") {
                "f1_account"
            } else {
                name
            }))
        });
        assert_transferred(resume_against(&server, Arc::default()).await, state);
        assert_eq!(
            count(&server, "PUT", ""),
            0,
            "{state}: Teil erneut gesendet"
        );
        assert_eq!(count(&server, "POST", ""), 0, "{state}: neu angemeldet");
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn after_the_completion_no_part_follows_even_if_the_answer_was_lost() {
    for lost in [false, true] {
        let done = Arc::new(AtomicUsize::new(0));
        let completions = done.clone();
        let clock: Arc<Mutex<Duration>> = Arc::default();
        let time = clock.clone();
        let server = Server::start(move |_, r| {
            if r.target().ends_with("/account") {
                return Reply::Bytes(real("f1_account"));
            }
            if r.target().ends_with("/complete") {
                let first = completions.fetch_add(1, Ordering::SeqCst) == 0;
                // Der Abschluss dauert länger als der Mindestabstand zweier Abfragen (30 s), damit F4 sofort zulässig ist.
                *time.lock().unwrap() += Duration::from_secs(40);
                return if lost && first {
                    Reply::Close
                } else {
                    Reply::Bytes(real("f5_received"))
                };
            }
            if completions.load(Ordering::SeqCst) > 0 {
                return Reply::Bytes(real("f5_received"));
            }
            // Beide Teile fehlen noch, Teilgröße 3; ein gesendeter Teil gilt als bestätigt.
            let part = r.target().split("/parts/").nth(1);
            let confirmed: Vec<u32> = (1..=part.map_or(0, |n| n.parse().unwrap())).collect();
            let next = [1, 2].into_iter().find(|n| !confirmed.contains(n));
            Reply::Bytes(reply_json(
                200,
                &json!({"data": {
                    "upload_id": "7bf7435a-4617-442b-bd28-a5a94f0258a2", "website_id": 1, "state": "announced",
                    "part_bytes": 3, "parts": 2, "confirmed_parts": confirmed, "next_part": next,
                    "expires_at": "2026-12-23T18:16:10+00:00", "reason": null, "message": null, "report_url": null
                }}),
            ))
        });
        assert_transferred(resume_against(&server, clock).await, "received");
        assert_eq!(count(&server, "PUT", "/parts/1"), 1, "verloren: {lost}");
        assert_eq!(count(&server, "PUT", "/parts/2"), 1, "verloren: {lost}");
        assert_eq!(count(&server, "POST", "/crawl-uploads"), 0);
        let seen = server.seen();
        let complete = seen
            .iter()
            .position(|r| r.target().ends_with("/complete"))
            .unwrap();
        assert!(seen[complete..]
            .iter()
            .all(|r| !r.line().starts_with("PUT")));
        if lost {
            assert!(
                seen[complete + 1..]
                    .iter()
                    .any(|r| r.line().starts_with("GET /api/v1/crawl-uploads/")),
                "nach der verlorenen Antwort wird der Zustand abgefragt"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Tolerantes Lesen der Kontoabfrage (Abschnitt F1, „Tolerantes Lesen“)

/// F1 mit geändertem `data`.
fn account_with(change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut body = account_body();
    change(&mut body["data"]);
    reply_json(200, &body)
}

async fn read_account(reply: Vec<u8>) -> Result<AccountInfo, EvnxtError> {
    let server = Server::fixed(reply);
    let info = client(&server).account().await;
    server.only();
    info
}

fn remove(object: &mut Value, field: &str) {
    object.as_object_mut().unwrap().remove(field).unwrap();
}

fn ids(info: &AccountInfo) -> Vec<&str> {
    info.websites.iter().map(|w| w.id.as_str()).collect()
}

/// Verbrauch und Grenze, falls beide angegeben sind; sonst „Kontingent: keine Angabe“.
fn stated(w: &Website) -> Option<(u64, u64)> {
    let q = w.quota.as_ref()?;
    q.used.zip(q.limit)
}

// spec: CLOUD-003
// acceptance: independent
#[tokio::test]
async fn an_unreadable_used_or_limit_means_no_statement_and_keeps_the_website() {
    for field in ["used", "limit"] {
        for bad in [
            None,
            Some(json!(null)),
            Some(json!("drei")),
            Some(json!(-1)),
            Some(json!(3.5)),
            Some(json!([3])),
            Some(json!({})),
        ] {
            let info = read_account(account_with(|d| {
                let q = &mut d["websites"][0]["quota"];
                match bad.clone() {
                    Some(v) => q[field] = v,
                    None => remove(q, field),
                }
            }))
            .await
            .unwrap();
            assert_eq!(ids(&info), ["w1", "w2", "w3", "w4"], "{field}: {bad:?}");
            let w = &info.websites[0];
            assert_eq!(stated(w), None, "{field}: {bad:?}");
            assert!(w.uploads_allowed && !w.quota_exhausted(), "bleibt wählbar");
        }
    }
    for bad in [json!("viel"), json!(5), json!([]), json!(false)] {
        let info = read_account(account_with(|d| d["websites"][0]["quota"] = bad.clone()))
            .await
            .unwrap();
        assert_eq!(info.websites.len(), 4, "quota {bad}");
        assert_eq!(stated(&info.websites[0]), None);
        assert!(info.websites[0].uploads_allowed);
    }
}

// spec: CLOUD-003
// acceptance: independent
#[tokio::test]
async fn an_unreadable_unit_or_renewal_drops_only_this_statement() {
    for bad in [json!(null), json!(7), json!([]), json!({}), json!(true)] {
        let info = read_account(account_with(|d| {
            d["websites"][0]["quota"]["unit"] = bad.clone()
        }))
        .await
        .unwrap();
        let q = info.websites[0].quota.clone().unwrap();
        assert_eq!(stated(&info.websites[0]), Some((3, 100)), "unit {bad}");
        assert_eq!(q.unit, None);
        assert!(q.renews_at.is_some());
    }
    for bad in [
        json!(null),
        json!("morgen"),
        json!("2027-01-01"),
        json!(1_798_758_000),
        json!([]),
    ] {
        let info = read_account(account_with(|d| {
            d["websites"][0]["quota"]["renews_at"] = bad.clone()
        }))
        .await
        .unwrap();
        let q = info.websites[0].quota.clone().unwrap();
        assert_eq!(stated(&info.websites[0]), Some((3, 100)), "renews_at {bad}");
        assert_eq!(q.renews_at, None);
        assert_eq!(q.unit.as_deref(), Some("uploads_per_month"));
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn a_website_with_a_broken_required_field_is_dropped_and_counted() {
    let broken = |change: &dyn Fn(&mut Value)| {
        account_with(|d| {
            change(&mut d["websites"][0]);
        })
    };
    let mut replies = vec![
        ("id fehlt".to_string(), broken(&|w| remove(w, "id"))),
        ("domain fehlt".to_string(), broken(&|w| remove(w, "domain"))),
    ];
    for bad in [json!(null), json!(5), json!([]), json!({}), json!(true)] {
        replies.push((
            format!("domain {bad}"),
            broken(&|w| w["domain"] = bad.clone()),
        ));
        replies.push((format!("Eintrag {bad}"), broken(&|w| *w = bad.clone())));
    }
    for bad in [json!("true"), json!(1), json!([]), json!({})] {
        replies.push((
            format!("uploads_allowed {bad}"),
            broken(&|w| w["uploads_allowed"] = bad.clone()),
        ));
    }
    for (what, reply) in replies {
        let info = read_account(reply).await.unwrap();
        assert_eq!(ids(&info), ["w2", "w3", "w4"], "{what}");
        assert_eq!(info.skipped_websites, 1, "{what}");
        assert_eq!(info.account.id, "ws_17");
        assert!(info.can_send());
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn without_a_statement_the_announcement_decides_about_uploads() {
    for missing in [true, false] {
        let info = read_account(account_with(|d| {
            // `w2` steht in der Vorlage auf `false`.
            let w = &mut d["websites"][1];
            if missing {
                remove(w, "uploads_allowed");
            } else {
                w["uploads_allowed"] = Value::Null;
            }
        }))
        .await
        .unwrap();
        assert_eq!(ids(&info), ["w1", "w2", "w3", "w4"]);
        assert_eq!(info.skipped_websites, 0);
        assert!(info.websites[1].uploads_allowed, "wählbar, F2 entscheidet");
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn one_good_and_two_broken_websites_leave_the_good_one() {
    let info = read_account(account_with(|d| {
        d["websites"] = json!([
            {"id": 3.5, "name": "A", "domain": "a.test", "uploads_allowed": true},
            {"id": 7, "domain": "gut.test", "uploads_allowed": true,
             "quota": {"used": "?", "limit": 4, "unit": 1, "renews_at": "bald"}},
            {"id": 8, "name": "C", "domain": null, "uploads_allowed": true}
        ]);
        remove(d, "scopes");
        remove(d, "uploads");
        remove(&mut d["account"], "name");
    }))
    .await
    .unwrap();
    assert_eq!(ids(&info), ["7"]);
    assert_eq!(info.skipped_websites, 2);
    let w = &info.websites[0];
    assert_eq!(w.display_name(), "gut.test");
    assert!(w.uploads_allowed && !w.quota_exhausted());
    assert_eq!(stated(w), None);
    assert_eq!(info.account.display_name(), "ws_17");
    assert!(!info.can_send());

    let info = read_account(account_with(|d| d["websites"] = json!([])))
        .await
        .unwrap();
    assert!(info.websites.is_empty() && info.skipped_websites == 0);
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn a_missing_account_name_shows_the_account_id() {
    for name in [None, Some(json!(null)), Some(json!("")), Some(json!(5))] {
        let info = read_account(account_with(|d| {
            d["account"]["id"] = json!(35);
            match name.clone() {
                Some(v) => d["account"]["name"] = v,
                None => remove(&mut d["account"], "name"),
            }
        }))
        .await
        .unwrap();
        assert_eq!(info.account.display_name(), "35", "{name:?}");
        assert_eq!(info.websites.len(), 4);
    }
    let info = read_account(account_with(|_| {})).await.unwrap();
    assert_eq!(info.account.display_name(), "Muster GmbH");
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn missing_scopes_connect_but_do_not_allow_sending() {
    for scopes in [
        None,
        Some(json!(null)),
        Some(json!([])),
        Some(json!("crawl:write")),
        Some(json!({"crawl:write": true})),
    ] {
        let change = |d: &mut Value| match scopes.clone() {
            Some(v) => d["scopes"] = v,
            None => remove(d, "scopes"),
        };
        let info = read_account(account_with(change)).await.unwrap();
        assert!(!info.can_send(), "{scopes:?}");
        assert_eq!(info.websites.len(), 4);

        // Ein Vorgang endet mit dem Grund und sendet keine Crawl-Daten.
        let (_, raw) = template("f1_account");
        let mut body: Value = serde_json::from_str(&raw).unwrap();
        change(&mut body["data"]);
        let server = Server::fixed(reply_json(200, &body));
        let e = resume_against(&server, Arc::default()).await.unwrap_err();
        assert!(
            e.to_string().contains("Der Schlüssel erlaubt kein Senden"),
            "{scopes:?}: {e}"
        );
        assert!(server
            .seen()
            .iter()
            .all(|r| r.target().ends_with("/account")));
    }
}

// spec: CLOUD-001, CLOUD-012
// acceptance: independent
#[tokio::test]
async fn an_unreadable_upload_limit_is_not_reported() {
    let limits = |i: &AccountInfo| {
        [
            i.uploads.max_bytes,
            i.uploads.max_unpacked_bytes,
            i.uploads.part_bytes,
        ]
        .map(UploadLimits::reported)
    };
    let all = [Some(2_000_000_000), Some(9_000_000_000), Some(8_000_000)];
    assert_eq!(
        limits(&read_account(account_with(|_| {})).await.unwrap()),
        all
    );
    for (i, field) in ["max_bytes", "max_unpacked_bytes", "part_bytes"]
        .into_iter()
        .enumerate()
    {
        for bad in [
            None,
            Some(json!(null)),
            Some(json!("groß")),
            Some(json!(-1)),
            Some(json!(1.5)),
        ] {
            let info = read_account(account_with(|d| match bad.clone() {
                Some(v) => d["uploads"][field] = v,
                None => remove(&mut d["uploads"], field),
            }))
            .await
            .unwrap();
            let mut expected = all;
            expected[i] = None;
            assert_eq!(limits(&info), expected, "{field}: {bad:?}");
            assert!(info.can_send());
        }
    }
    for bad in [None, Some(json!(null)), Some(json!([])), Some(json!("x"))] {
        let info = read_account(account_with(|d| match bad.clone() {
            Some(v) => d["uploads"] = v,
            None => remove(d, "uploads"),
        }))
        .await
        .unwrap();
        assert_eq!(limits(&info), [None; 3], "uploads {bad:?}");
    }
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn only_an_unusable_account_or_list_makes_the_answer_unusable() {
    let mut replies = vec![
        account_with(|d| remove(&mut d["account"], "id")),
        account_with(|d| remove(d, "account")),
        account_with(|d| remove(d, "websites")),
        http(200, &[], "<html>Anmeldung</html>"),
        reply_json(200, &json!({"data": null})),
        reply_json(200, &json!({"data": []})),
        reply_json(200, &json!([])),
    ];
    for bad in [json!(null), json!(-1), json!(3.5), json!(""), json!("a/b")] {
        replies.push(account_with(|d| d["account"]["id"] = bad));
    }
    for bad in [json!(null), json!({"0": {}}), json!("w1"), json!(1)] {
        replies.push(account_with(|d| d["websites"] = bad));
    }
    for reply in replies {
        let text = String::from_utf8(reply.clone()).unwrap();
        let e = read_account(reply).await.expect_err(&text);
        assert_eq!(e.to_string(), "Unerwartete Antwort von evnxt", "{text}");
    }
}

fn no_content() -> Vec<u8> {
    b"HTTP/1.1 204 No Content\r\n\r\n".to_vec()
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn an_empty_204_confirms_the_abort_but_never_a_part() {
    let server = Server::fixed(no_content());
    let s = client(&server).abort("upl_9").await.unwrap();
    server.only();
    assert_eq!(s.state, UploadState::Aborted);
    assert_eq!(s.upload_id, "upl_9");
    let p = package();
    for endpoint in ENDPOINTS {
        if endpoint == Endpoint::Abort {
            continue;
        }
        let server = Server::fixed(no_content());
        let r = call(&client(&server), endpoint, &p).await;
        assert!(r.is_err(), "{endpoint:?}: 204 gilt als Bestätigung: {r:?}");
        server.only();
    }
    // Auch im Ablauf: Ein mit 204 beantworteter Teil führt nie zum Abschluss.
    let server = Server::start(|_, r| {
        Reply::Bytes(if r.target().ends_with("/account") {
            real("f1_account")
        } else if r.line().starts_with("PUT") || r.line().starts_with("DELETE") {
            no_content()
        } else {
            let mut s = status_body("announced");
            s["data"]["part_bytes"] = json!(3);
            s["data"]["confirmed_parts"] = json!([]);
            reply_json(200, &s)
        })
    });
    assert!(resume_against(&server, Arc::default()).await.is_err());
    assert!(count(&server, "PUT", "/parts/1") >= 1);
    assert_eq!(count(&server, "POST", "/complete"), 0);
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test]
async fn tolerant_reading_writes_no_value_of_the_service_to_the_log() {
    collect_log();
    let (text, number) = ("WertDesDienstes", 987_654_321_234u64);
    let marked = || json!(format!("{text}/x"));
    let mut replies = vec![
        account_with(|d| {
            d["account"]["name"] = marked();
            d["scopes"] = json!([marked(), number]);
            d["uploads"] = json!({"max_bytes": marked(), "part_bytes": -(number as i64)});
            d["websites"] = json!([
                {"id": 7, "name": marked(), "domain": format!("{text}.test"),
                 "quota": {"used": marked(), "limit": number, "unit": number, "renews_at": marked()}},
                {"id": marked(), "name": marked(), "domain": "a.test"},
                {"id": 8, "name": marked(), "domain": number},
                {"id": 9, "domain": marked(), "uploads_allowed": marked()},
                marked(),
                number
            ]);
        }),
        account_with(|d| d["account"]["id"] = marked()),
        account_with(|d| d["account"]["id"] = json!(-(number as i64))),
        account_with(|d| d["websites"] = marked()),
        http(200, &[], &format!("<html>{text} {number}</html>")),
    ];
    let first = read_account(replies.remove(0)).await.unwrap();
    assert_eq!((ids(&first), first.skipped_websites), (vec!["7"], 5));
    for reply in replies {
        let e = read_account(reply).await.unwrap_err();
        assert!(!all_texts(&e).contains(text) && !all_texts(&e).contains(&number.to_string()));
    }
    for endpoint in [Endpoint::Part, Endpoint::Abort] {
        for reply in [
            http(200, &[], &format!("{text} {number}")),
            reply_json(
                200,
                &json!({"data": {"upload_id": marked(), "state": number}}),
            ),
        ] {
            assert!(call(&client(&Server::fixed(reply)), endpoint, &package())
                .await
                .is_err());
        }
    }
    let log = LOG.get().unwrap().lock().unwrap().clone();
    assert!(!log.is_empty(), "Sammler ist nicht aktiv");
    for value in [text, &number.to_string()] {
        assert!(!log.contains(value), "Wert des Dienstes im Log");
    }
    assert!(log.contains("=5 "), "Zahl der ausgelassenen Websites fehlt");
}

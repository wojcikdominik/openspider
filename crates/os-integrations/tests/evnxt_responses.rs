//! Echte Antworten von evnxt als Vorlage (12-evnxt.md, Abschnitt F): `tests/fixtures/evnxt/antworten.json`.
//! Der Client liest jede Antwort unverändert von einem eigenen kleinen Server; der Mock liefert für dieselben Fälle
//! dieselben Felder und JSON-Typen.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use os_fetch::MemorySecretStore;
use os_integrations::evnxt::client::{EvnxtClient, EvnxtError, EvnxtKey, FilePart};
use os_integrations::ApiCtx;
use os_model::evnxt::{
    AccountInfo, ErrorAction, FailReason, IdempotencyKey, ServiceError, UploadManifest,
    UploadRequest, UploadState, UploadStatus,
};
use os_model::{CrawlConfig, IdSource, SeededIds, Timestamp};
use os_testsite::mocks::evnxt::{self as mock, EvnxtMock};
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const UPLOAD: &str = "7bf7435a-4617-442b-bd28-a5a94f0258a2";
const PART: u64 = 1000;

#[derive(serde::Deserialize)]
struct Recorded {
    name: String,
    method: String,
    path: String,
    status: u16,
    raw: String,
}

fn recorded() -> Vec<Recorded> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/evnxt/antworten.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Beantwortet jede Anfrage mit derselben Antwort und merkt sich die Anfragezeilen.
async fn serve(status: u16, raw: String) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let lines = Arc::new(Mutex::new(Vec::new()));
    let seen = lines.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            let head = loop {
                let n = stream.read(&mut buf).await.unwrap();
                assert!(n > 0, "Anfrage abgebrochen");
                request.extend_from_slice(&buf[..n]);
                if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    break end + 4;
                }
            };
            let text = String::from_utf8_lossy(&request[..head]).to_ascii_lowercase();
            let length: usize = text
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .map_or(0, |v| v.trim().parse().unwrap());
            while request.len() < head + length {
                let n = stream.read(&mut buf).await.unwrap();
                assert!(n > 0, "Rumpf abgebrochen");
                request.extend_from_slice(&buf[..n]);
            }
            let first = String::from_utf8_lossy(&request);
            seen.lock()
                .unwrap()
                .push(first.lines().next().unwrap().to_string());
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{raw}",
                raw.len()
            );
            stream.write_all(reply.as_bytes()).await.unwrap();
            let _ = stream.shutdown().await;
        }
    });
    (base, lines)
}

fn client(base: &str) -> EvnxtClient {
    let ctx = ApiCtx {
        cfg: CrawlConfig::default(),
        secrets: Arc::new(MemorySecretStore::new()),
        network: Default::default(),
        allow_api_override: true,
        quota_ledger: None,
    };
    EvnxtClient::with_base(&ctx, EvnxtKey::new(mock::KEY_GOOD).unwrap(), base).unwrap()
}

fn now() -> Timestamp {
    Timestamp::from_db("2026-12-22T10:00:00Z").unwrap()
}

fn request(bytes: &[u8], crawl: u64) -> UploadRequest {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x");
    std::fs::write(&path, bytes).unwrap();
    UploadRequest {
        encoding: "zstd".into(),
        unpacked_bytes: 9000,
        size_bytes: bytes.len() as u64,
        sha256: os_store::meta::sha256_range(&path, 0, bytes.len() as u64).unwrap(),
        content_sha256: os_store::meta::sha256_hex(&format!("inhalt-{crawl}")),
        scope: "evnxt".into(),
        manifest: UploadManifest {
            format: "ospider".into(),
            read_api_version: 1,
            schema_version: 9,
            app_version: "1.2.0".into(),
            crawl_id: SeededIds::new(crawl).new_crawl_id(now()),
            start_url: "https://example.org/".into(),
            final_url: None,
            started_at: now(),
            finished_at: now(),
            url_count: 1,
            state: "Completed".into(),
        },
    }
}

enum Answer {
    Account(AccountInfo),
    Upload(UploadStatus),
}

async fn call(c: &EvnxtClient, r: &Recorded) -> Result<Answer, EvnxtError> {
    let segments: Vec<&str> = r.path.trim_start_matches('/').split('/').collect();
    let upload = match (r.method.as_str(), segments.as_slice()) {
        ("GET", ["account"]) => return c.account().await.map(Answer::Account),
        ("POST", ["websites", site, "crawl-uploads"]) => {
            c.announce(site, &IdempotencyKey::new(), &request(b"x", 1))
                .await
        }
        ("PUT", ["crawl-uploads", _, "parts", n]) => {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("teil");
            std::fs::write(&path, b"teil").unwrap();
            let part = FilePart {
                path,
                offset: 0,
                len: 4,
            };
            c.upload_part(UPLOAD, n.parse().unwrap(), &part, |_| {})
                .await
        }
        ("GET", ["crawl-uploads", _]) => c.status(UPLOAD).await,
        ("POST", ["crawl-uploads", _, "complete"]) => c.complete(UPLOAD).await,
        ("DELETE", ["crawl-uploads", _]) => c.abort(UPLOAD).await,
        other => panic!("unbekannter Aufruf {other:?}"),
    };
    upload.map(Answer::Upload)
}

// spec: CLOUD-001
// spec: CLOUD-012
#[tokio::test]
async fn the_client_understands_every_recorded_answer() {
    use ErrorAction as A;
    let expected_errors = [
        ("f6_already_completed", A::QueryStatus),
        ("f2_already_exists_received", A::UseExisting),
        ("f2_already_exists_ready", A::UseExisting),
        ("f2_quota_exhausted", A::QuotaExhausted),
        ("f2_validation_failed", A::Reject),
        ("f3_validation_failed_size", A::Reject),
        ("f3_validation_failed_range", A::Reject),
        ("f3_part_checksum_mismatch", A::ResendPart),
        ("f5_parts_missing", A::QueryStatus),
        ("f2_not_found", A::ReloadWebsites),
        ("unauthenticated", A::HaltUntilReconnect),
    ];
    let expected_states = [
        ("f2_announced", UploadState::Announced),
        ("f3_part", UploadState::Announced),
        ("f4_all_parts", UploadState::Announced),
        ("f5_received", UploadState::Received),
        ("f4_processing", UploadState::Processing),
        ("f4_ready", UploadState::Ready),
        ("f4_failed", UploadState::Failed),
        ("f6_aborted", UploadState::Aborted),
    ];
    let mut errors: BTreeMap<_, _> = expected_errors.into_iter().collect();
    let mut states: BTreeMap<_, _> = expected_states.into_iter().collect();
    let all = recorded();
    assert_eq!(all.len(), 20);
    for r in &all {
        let (base, lines) = serve(r.status, r.raw.clone()).await;
        let answer = call(&client(&base), r).await;
        assert_eq!(
            *lines.lock().unwrap(),
            [format!(
                "{} /api/v1{} HTTP/1.1",
                r.method,
                r.path.replace("{id}", UPLOAD)
            )],
            "{}",
            r.name
        );
        let wire: Value = serde_json::from_str(&r.raw).unwrap();
        match answer {
            Ok(Answer::Account(info)) => {
                assert_eq!(r.name, "f1_account");
                assert_eq!(
                    (info.account.id.as_str(), info.account.name.as_str()),
                    ("1", "Lokaler Test")
                );
                assert!(info.can_send());
                assert_eq!((info.websites.len(), info.skipped_websites), (1, 0));
                let site = &info.websites[0];
                assert_eq!(
                    (site.id.as_str(), site.domain.as_str()),
                    ("1", "example.org")
                );
                assert!(site.uploads_allowed && !site.quota_exhausted());
                let q = site.quota.as_ref().unwrap();
                assert_eq!((q.used, q.limit), (Some(0), Some(4)));
                assert_eq!(q.renews_at.unwrap().to_db(), "2026-12-31T23:00:00.000Z");
                assert_eq!(info.uploads.part_bytes, 8_388_608);
                assert_eq!(info.uploads.max_unpacked_bytes, 4_294_967_296);
            }
            Ok(Answer::Upload(status)) => {
                assert_eq!(
                    Some(&status.state),
                    states.get(r.name.as_str()),
                    "{}",
                    r.name
                );
                states.remove(r.name.as_str());
                check_status(&status, &wire["data"], &r.name);
            }
            Err(EvnxtError::Service(e)) => {
                assert_eq!(Some(&e.action()), errors.get(r.name.as_str()), "{}", r.name);
                errors.remove(r.name.as_str());
                assert_eq!(e.status, r.status);
                check_error(&e, &wire["error"], &r.name);
            }
            Err(e) => panic!("{}: {e:?}", r.name),
        }
    }
    assert!(
        errors.is_empty() && states.is_empty(),
        "nicht jeder Fall kam vor"
    );
}

/// Jedes Feld kommt an, wie es auf der Leitung stand; Kennungen als Text.
fn check_status(status: &UploadStatus, wire: &Value, name: &str) {
    assert_eq!(json!(status.upload_id), wire["upload_id"], "{name}");
    assert_eq!(status.website_id.as_deref(), Some("1"), "{name}");
    assert_eq!(json!(status.part_bytes), wire["part_bytes"], "{name}");
    assert_eq!(json!(status.parts), wire["parts"], "{name}");
    assert_eq!(
        json!(status.confirmed_parts),
        wire["confirmed_parts"],
        "{name}"
    );
    assert_eq!(json!(status.next_part), wire["next_part"], "{name}");
    let expires = wire["expires_at"]
        .as_str()
        .map(|t| Timestamp::from_db(t).unwrap());
    assert_eq!(status.expires_at, expires, "{name}");
    assert_eq!(json!(status.reason), wire["reason"], "{name}");
    assert_eq!(json!(status.message), wire["message"], "{name}");
    assert_eq!(json!(status.report_url), wire["report_url"], "{name}");
    if name == "f4_failed" {
        assert_eq!(status.reason, Some(FailReason::SourceNotStored));
    }
    if status.state.is_transferred() {
        // Leer heißt nach dem Abschluss nicht „Teile fehlen“.
        assert!(status.confirmed_parts.is_empty() && status.next_part.is_none());
    }
}

/// Code, Meldung und `fields` kommen unverändert an, gleich welchen JSON-Typ die Werte haben.
fn check_error(e: &ServiceError, wire: &Value, name: &str) {
    assert_eq!(json!(e.code.as_str()), wire["code"], "{name}");
    assert_eq!(json!(e.message), wire["message"], "{name}");
    assert_eq!(Value::Object(e.fields.clone()), wire["fields"], "{name}");
    match name {
        "f2_already_exists_received" => {
            assert_eq!(e.existing_upload(), Some(UPLOAD));
            assert_eq!(e.state(), Some(UploadState::Received));
            assert_eq!(e.report_url(), None);
        }
        "f2_already_exists_ready" => {
            assert_eq!(e.state(), Some(UploadState::Ready));
            assert_eq!(
                e.report_url(),
                Some("http://127.0.0.1:8790/websites/1/beitraege?tab=agentic&bereich=crawl")
            );
        }
        "f2_quota_exhausted" => {
            assert_eq!(e.renews_at().unwrap().to_db(), "2026-12-31T23:00:00.000Z")
        }
        "f3_validation_failed_size" => assert_eq!(e.expected_bytes(), Some(5)),
        "f3_validation_failed_range" => assert_eq!(e.expected_bytes(), None),
        "f6_already_completed" => assert_eq!(e.state(), Some(UploadState::Ready)),
        _ => {}
    }
}

// Bestätigung ohne Rumpf: beim Abbruch ein Erfolg, bei einem Teil und überall sonst nicht.
// spec: CLOUD-012
#[tokio::test]
async fn only_an_abort_may_be_confirmed_without_a_body() {
    let all = recorded();
    for (name, accepted) in [
        ("f6_aborted", true),
        ("f3_part", false),
        ("f5_received", false),
        ("f4_ready", false),
        ("f2_announced", false),
        ("f1_account", false),
    ] {
        let r = all.iter().find(|r| r.name == name).unwrap();
        let (base, _) = serve(204, String::new()).await;
        match call(&client(&base), r).await {
            Ok(Answer::Upload(status)) if accepted => {
                assert_eq!(status.state, UploadState::Aborted);
                assert_eq!(status.upload_id, UPLOAD);
            }
            Err(EvnxtError::UnexpectedResponse) if !accepted => {}
            _ => panic!("{name}"),
        }
    }
    // Ein leerer Rumpf mit 200 ist auch beim Abbruch keine Bestätigung.
    let (base, _) = serve(200, String::new()).await;
    assert_eq!(
        client(&base).abort(UPLOAD).await,
        Err(EvnxtError::UnexpectedResponse)
    );
}

// spec: CLOUD-001
// spec: CLOUD-003
#[tokio::test]
async fn an_incomplete_account_stays_usable() {
    let raw = json!({"data": {
        "account": {"id": 17},
        "websites": [
            {"id": 35, "domain": "example.org", "quota": {"used": "viel"}},
            {"id": 36, "domain": null}
        ]
    }});
    let (base, _) = serve(200, raw.to_string()).await;
    let info = client(&base).account().await.unwrap();
    assert_eq!(info.account.display_name(), "17");
    assert!(!info.can_send(), "fehlendes Recht, kein unlesbares Konto");
    assert_eq!((info.websites.len(), info.skipped_websites), (1, 1));
    assert_eq!(info.websites[0].quota, None);
    for bad in [
        json!({"data": {"account": {"name": "Ohne ID"}, "websites": []}}),
        json!({"data": {"account": {"id": 17}, "websites": {}}}),
    ] {
        let (base, _) = serve(200, bad.to_string()).await;
        assert_eq!(
            client(&base).account().await,
            Err(EvnxtError::UnexpectedResponse)
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Mock

/// Felder und JSON-Typen; Listen nach dem Typ ihrer Einträge.
fn same_shape(real: &Value, mocked: &Value, at: &str) {
    match (real, mocked) {
        (Value::Object(a), Value::Object(b)) => {
            let keys = |m: &serde_json::Map<String, Value>| m.keys().cloned().collect::<Vec<_>>();
            assert_eq!(keys(a), keys(b), "{at}");
            for (k, v) in a {
                same_shape(v, &b[k], &format!("{at}.{k}"));
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.is_empty(), b.is_empty(), "{at}");
            for v in b {
                same_shape(&a[0], v, &format!("{at}[]"));
            }
        }
        (Value::Number(a), Value::Number(b)) => assert_eq!(a.is_u64(), b.is_u64(), "{at}"),
        (Value::Null, Value::Null)
        | (Value::Bool(_), Value::Bool(_))
        | (Value::String(_), Value::String(_)) => {}
        _ => panic!("{at}: Dienst {real}, Mock {mocked}"),
    }
}

/// Rohe Anfragen an den Mock und Vergleich mit der Vorlage.
struct Raw {
    http: reqwest::Client,
    base: String,
    left: BTreeMap<String, Recorded>,
}

impl Raw {
    async fn call(
        &mut self,
        name: &str,
        key: &str,
        path: &str,
        headers: &[(&str, String)],
        body: Vec<u8>,
    ) -> Value {
        let real = self.left.remove(name).expect("Vorlage");
        let method = reqwest::Method::from_bytes(real.method.as_bytes()).unwrap();
        let mut request = self
            .http
            .request(method, format!("{}/api/v1{path}", self.base))
            .bearer_auth(key)
            .body(body);
        for (k, v) in headers {
            request = request.header(*k, v);
        }
        let response = request.send().await.unwrap();
        assert_eq!(response.status().as_u16(), real.status, "{name}");
        let mocked: Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
        let wire: Value = serde_json::from_str(&real.raw).unwrap();
        same_shape(&wire, &mocked, name);
        for pointer in ["/data/state", "/error/code", "/data/reason"] {
            assert_eq!(wire.pointer(pointer), mocked.pointer(pointer), "{name}");
        }
        mocked
    }

    async fn announce(&mut self, name: &str, key: &str, site: &str, body: &Value) -> Value {
        self.call(
            name,
            key,
            &format!("/websites/{site}/crawl-uploads"),
            &[("Idempotency-Key", IdempotencyKey::new().to_string())],
            serde_json::to_vec(body).unwrap(),
        )
        .await
    }

    async fn part(&mut self, name: &str, id: &str, n: u32, bytes: &[u8], sha: Option<&str>) {
        let sha = sha.map_or_else(|| mock::sha256_hex([bytes]), str::to_string);
        self.call(
            name,
            mock::KEY_GOOD,
            &format!("/crawl-uploads/{id}/parts/{n}"),
            &[("X-Part-SHA256", sha)],
            bytes.to_vec(),
        )
        .await;
    }

    async fn upload(&mut self, name: &str, id: &str, suffix: &str) {
        self.call(
            name,
            mock::KEY_GOOD,
            &format!("/crawl-uploads/{id}{suffix}"),
            &[],
            Vec::new(),
        )
        .await;
    }
}

// spec: INTEG-019
// spec: CLOUD-012
#[tokio::test]
async fn the_mock_has_the_fields_and_types_of_every_recorded_answer() {
    let m = EvnxtMock::default();
    m.set_limits(1_000_000, PART);
    let server = MockServer::start(vec![Arc::new(m.clone())]).await.unwrap();
    let mut raw = Raw {
        http: os_integrations::http::client(&Default::default()).unwrap(),
        base: server.base_url("evnxt"),
        left: recorded()
            .into_iter()
            .map(|r| (r.name.clone(), r))
            .collect(),
    };
    let (good, site) = (mock::KEY_GOOD, mock::SITE_EXAMPLE);
    let file = vec![7u8; 1500];
    let body = |crawl| serde_json::to_value(request(&vec![7u8; 1500], crawl)).unwrap();

    raw.call("f1_account", good, "/account", &[], Vec::new())
        .await;
    raw.call(
        "unauthenticated",
        mock::KEY_BAD,
        "/account",
        &[],
        Vec::new(),
    )
    .await;
    raw.announce("f2_not_found", good, "99", &body(1)).await;
    let mut wrong = body(1);
    wrong["size_bytes"] = json!("viel");
    wrong["sha256"] = json!("ABC");
    raw.announce("f2_validation_failed", good, site, &wrong)
        .await;

    let first = raw.announce("f2_announced", good, site, &body(1)).await;
    let id = first["data"]["upload_id"].as_str().unwrap().to_string();
    raw.part("f3_validation_failed_size", &id, 1, &file[..5], None)
        .await;
    raw.part("f3_validation_failed_range", &id, 9, &file[..5], None)
        .await;
    let zeros = "0".repeat(64);
    raw.part(
        "f3_part_checksum_mismatch",
        &id,
        1,
        &file[..1000],
        Some(&zeros),
    )
    .await;
    raw.part("f3_part", &id, 1, &file[..1000], None).await;
    raw.upload("f5_parts_missing", &id, "/complete").await;
    let c = client(&raw.base);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kopie");
    std::fs::write(&path, &file).unwrap();
    let rest = FilePart {
        path: path.clone(),
        offset: 1000,
        len: 500,
    };
    c.upload_part(&id, 2, &rest, |_| {}).await.unwrap();
    raw.upload("f4_all_parts", &id, "").await;
    raw.upload("f5_received", &id, "/complete").await;
    raw.announce("f2_already_exists_received", good, site, &body(1))
        .await;
    m.set_state(&id, "processing");
    raw.upload("f4_processing", &id, "").await;
    m.set_state(&id, "ready");
    raw.upload("f4_ready", &id, "").await;
    raw.announce("f2_already_exists_ready", good, site, &body(1))
        .await;
    raw.upload("f6_already_completed", &id, "").await;

    let aborted = c
        .announce(site, &IdempotencyKey::new(), &request(&file, 2))
        .await
        .unwrap()
        .upload_id;
    raw.upload("f6_aborted", &aborted, "").await;
    let failed = m.seed_ready(mock::ACCOUNT_GOOD, site, body(3));
    m.set_failed(
        &failed,
        "source_not_stored",
        "The crawl contains no source.",
    );
    raw.upload("f4_failed", &failed, "").await;
    m.edit_account(mock::ACCOUNT_KLEIN, |a| {
        a.websites[0].quota.as_mut().unwrap().used = 10
    });
    raw.announce("f2_quota_exhausted", mock::KEY_KLEIN, site, &body(4))
        .await;
    assert!(raw.left.is_empty(), "nicht jeder Fall kam vor");
}

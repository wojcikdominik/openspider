//! EV-02: evnxt-Client gegen den evnxt-Mock (Vertrag Version 1). Kein Test spricht mit dem echten Dienst.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use os_fetch::MemorySecretStore;
use os_integrations::evnxt::client::{EvnxtClient, EvnxtError, EvnxtKey, FilePart, Limits};
use os_integrations::evnxt::EvnxtCredentials;
use os_integrations::ApiCtx;
use os_model::evnxt::{
    part_count, part_range, ErrorAction, ErrorCode, FailReason, IdempotencyKey, UploadManifest,
    UploadRequest, UploadState, UploadStatus, UNIT_UPLOADS_PER_MONTH,
};
use os_model::{CrawlConfig, IdSource, SeededIds, Timestamp};
use os_testsite::mocks::evnxt::{self as mock, Endpoint, EvnxtMock, Scenario};
use os_testsite::mocks::MockServer;
use serde_json::json;

const PART: u64 = 1000;

struct Site {
    mock: EvnxtMock,
    server: MockServer,
    dir: tempfile::TempDir,
}

fn context() -> ApiCtx {
    ApiCtx {
        cfg: CrawlConfig::default(),
        secrets: Arc::new(MemorySecretStore::new()),
        network: Default::default(),
        allow_api_override: true,
        quota_ledger: None,
    }
}

impl Site {
    async fn start() -> Self {
        let mock = EvnxtMock::default();
        mock.set_limits(1_000_000, PART);
        Self {
            server: MockServer::start(vec![Arc::new(mock.clone())])
                .await
                .unwrap(),
            mock,
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn client(&self, key: &str) -> EvnxtClient {
        EvnxtClient::with_base(
            &context(),
            EvnxtKey::new(key).unwrap(),
            &self.server.base_url("evnxt"),
        )
        .unwrap()
    }

    /// Eine „gepackte“ Datei mit `parts` Teilen (der letzte halb so groß) und ihre Anmeldung.
    fn package(&self, name: &str, parts: u64, crawl: u64) -> Package {
        let len = PART * (parts - 1) + PART / 2;
        let bytes: Vec<u8> = (0..len).map(|i| (i * 7 + crawl) as u8).collect();
        let path = self.dir.path().join(name);
        std::fs::write(&path, &bytes).unwrap();
        let sha = os_store::meta::sha256_range(&path, 0, len).unwrap();
        Package {
            path,
            request: UploadRequest {
                encoding: "zstd".into(),
                unpacked_bytes: len * 4,
                size_bytes: len,
                sha256: sha,
                content_sha256: os_store::meta::sha256_hex(name),
                scope: "evnxt".into(),
                manifest: UploadManifest {
                    format: "ospider".into(),
                    read_api_version: 1,
                    schema_version: 9,
                    app_version: "1.2.0".into(),
                    crawl_id: SeededIds::new(crawl).new_crawl_id(now()),
                    start_url: "https://www.example.org/".into(),
                    final_url: None,
                    started_at: now(),
                    finished_at: now(),
                    url_count: 12,
                    state: "Completed".into(),
                },
            },
        }
    }
}

struct Package {
    path: std::path::PathBuf,
    request: UploadRequest,
}

impl Package {
    fn part(&self, n: u32) -> FilePart {
        let (offset, len) = part_range(self.request.size_bytes, PART, n).unwrap();
        FilePart {
            path: self.path.clone(),
            offset,
            len,
        }
    }
    fn parts(&self) -> u32 {
        part_count(self.request.size_bytes, PART) as u32
    }
}

fn now() -> Timestamp {
    Timestamp::from_db("2026-12-22T10:00:00Z").unwrap()
}

async fn announce(c: &EvnxtClient, p: &Package) -> Result<UploadStatus, EvnxtError> {
    c.announce(mock::SITE_EXAMPLE, &IdempotencyKey::new(), &p.request)
        .await
}

async fn send_part(
    c: &EvnxtClient,
    id: &str,
    p: &Package,
    n: u32,
) -> Result<UploadStatus, EvnxtError> {
    c.upload_part(id, n, &p.part(n), |_| {}).await
}

async fn upload(c: &EvnxtClient, p: &Package) -> String {
    let id = announce(c, p).await.unwrap().upload_id;
    for n in 1..=p.parts() {
        send_part(c, &id, p, n).await.unwrap();
    }
    assert_eq!(c.complete(&id).await.unwrap().state, UploadState::Received);
    id
}

/// Verbrauch der Website `example.org` im Konto `good`.
fn used(s: &Site) -> u64 {
    s.mock.used("acc-good", mock::SITE_EXAMPLE).unwrap()
}

fn code(e: &EvnxtError) -> &str {
    e.code().map_or("", ErrorCode::as_str)
}

fn assert_no_key(text: &str, key: &str) {
    assert!(!text.contains(key), "{text}");
    for i in 0..=key.len() - 8 {
        assert!(!text.contains(&key[i..i + 8]), "{text}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// CLOUD-001, CLOUD-003

// spec: CLOUD-001
// spec: CLOUD-003
#[tokio::test]
async fn connecting_sends_one_request_and_reports_account_websites_and_scopes() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    assert!(s.mock.requests().is_empty(), "Anlegen sendet nichts");
    let info = c.account().await.unwrap();
    assert_eq!(s.mock.requests().len(), 1);
    assert_eq!(s.mock.requests()[0].path, "/api/v1/account");
    assert_eq!(
        (info.account.id.as_str(), info.account.name.as_str()),
        (mock::ACCOUNT_GOOD, "Muster GmbH")
    );
    assert!(info.can_send());
    assert_eq!(info.websites.len(), 5);
    assert_eq!(info.uploads.part_bytes, PART);
    let site = |id: &str| info.websites.iter().find(|w| w.id == id).unwrap().clone();
    assert!(!site(mock::SITE_LOCKED).uploads_allowed);
    let example = site(mock::SITE_EXAMPLE);
    assert!(example.uploads_allowed);
    assert_eq!(example.name.as_deref(), Some("Website example.org"));
    let q = example.quota.unwrap();
    assert_eq!((q.used, q.limit), (Some(3), Some(100)));
    assert_eq!(q.unit.as_deref(), Some(UNIT_UPLOADS_PER_MONTH));
    assert_eq!(q.renews_at.unwrap().to_db(), "2026-12-31T23:00:00.000Z");

    let other = s.client(mock::KEY_OTHER).account().await.unwrap();
    assert_ne!(other.account.id, info.account.id);
}

// spec: CLOUD-001
#[tokio::test]
async fn a_key_without_write_scope_is_recognised_and_refused_by_the_service() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_READONLY);
    assert!(!c.account().await.unwrap().can_send());
    let e = announce(&c, &s.package("a", 1, 1)).await.unwrap_err();
    assert_eq!(code(&e), "insufficient_scope");
    let EvnxtError::Service(e) = e else { panic!() };
    assert_eq!(e.required_scope(), Some("crawl:write"));
    assert!(s.mock.uploads().is_empty());
}

// spec: CLOUD-001
#[tokio::test]
async fn an_invalid_key_reports_status_and_message() {
    let s = Site::start().await;
    let e = s.client(mock::KEY_BAD).account().await.unwrap_err();
    assert_eq!(
        format!("Fehler: {e}"),
        "Fehler: 401 Der Schlüssel ist ungültig"
    );
    assert_eq!(e.action(), ErrorAction::HaltUntilReconnect);
    assert_eq!(s.mock.requests().len(), 1);
}

// Das Standardlimit beträgt 30 s; der Wartepunkt selbst läuft hier mit einem kurzen Limit.
// spec: CLOUD-001
#[tokio::test]
async fn a_silent_service_ends_with_the_time_limit() {
    assert_eq!(Limits::default().request, Duration::from_secs(30));
    assert_eq!(
        format!("Fehler: {}", EvnxtError::Timeout(30)),
        "Fehler: Zeitüberschreitung nach 30 s"
    );
    let s = Site::start().await;
    s.mock.set_scenario(Scenario::Hang);
    let c = s.client(mock::KEY_GOOD).with_limits(Limits {
        request: Duration::from_secs(1),
        ..Limits::default()
    });
    assert_eq!(c.account().await, Err(EvnxtError::Timeout(1)));
    assert_eq!(
        EvnxtError::Timeout(1).action(),
        ErrorAction::Retry { after: None }
    );
}

// spec: CLOUD-001
#[tokio::test]
async fn the_key_never_appears_in_errors_debug_output_or_echoed_answers() {
    let s = Site::start().await;
    let key = mock::KEY_GOOD;
    let c = s.client(key);
    assert_no_key(&format!("{c:?}"), key);
    s.mock.set_scenario(Scenario::EchoKey);
    let e = c.account().await.unwrap_err();
    assert_no_key(&format!("{e} {e:?}"), key);
    assert!(format!("{e}").starts_with("401 Schlüssel"));

    // Teilstück, prozentkodierte Form und Kürzung mitten im Schlüssel.
    s.mock.set_scenario(Scenario::Ok);
    let long = format!("{}{key}", "x".repeat(290));
    for message in [&key[3..], long.as_str(), &key.replace('-', "%2D")] {
        s.mock.fail_next(
            Endpoint::Account,
            422,
            "validation_failed",
            message,
            json!({ (key): [message] }),
        );
        let e = c.account().await.unwrap_err();
        assert_no_key(&format!("{e} {e:?}"), key);
        assert!(e.to_string().chars().count() <= 304);
    }

    // Auch eine Erfolgsantwort, die den Schlüssel enthält.
    s.mock
        .edit_account("acc-good", |a| a.name = format!("Konto {key}"));
    let info = c.account().await.unwrap();
    assert_no_key(&format!("{info:?}"), key);
    assert!(info.account.name.starts_with("Konto "));
    assert!(!format!("{:?}", s.mock.requests()).contains(key));
}

// spec: CLOUD-001
#[tokio::test]
async fn redirects_are_never_followed_by_any_request() {
    let s = Site::start().await;
    let target = EvnxtMock::default();
    let other = MockServer::start(vec![Arc::new(target.clone())])
        .await
        .unwrap();
    s.mock
        .redirect_to(&format!("{}/api/v1/account", other.base_url("evnxt")));
    s.mock.set_scenario(Scenario::Redirect);
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 1, 1);
    let results = [
        c.account().await.map(|_| ()),
        announce(&c, &p).await.map(|_| ()),
        send_part(&c, "upl-0001", &p, 1).await.map(|_| ()),
        c.status("upl-0001").await.map(|_| ()),
        c.complete("upl-0001").await.map(|_| ()),
        c.abort("upl-0001").await.map(|_| ()),
    ];
    for r in results {
        assert_eq!(r, Err(EvnxtError::Redirect(307)));
    }
    assert_eq!(s.mock.requests().len(), 6);
    assert!(target.requests().is_empty());
}

// spec: CLOUD-001
// spec: INTEG-019
#[tokio::test]
async fn plain_http_is_refused_without_a_request() {
    let key = || EvnxtKey::new(mock::KEY_GOOD).unwrap();
    for base in ["http://evnxt.de", "http://192.168.0.1:8080"] {
        assert!(matches!(
            EvnxtClient::with_base(&context(), key(), base),
            Err(EvnxtError::InvalidAddress)
        ));
    }
    assert!(matches!(
        EvnxtClient::with_base(
            &context(),
            EvnxtKey::new("mit\nUmbruch").unwrap(),
            "https://evnxt.test"
        ),
        Err(EvnxtError::InvalidKey)
    ));
}

// Verbinden, Senden und Trennen hinterlassen den Schlüssel in keiner Datei.
// spec: CLOUD-001
#[tokio::test]
async fn the_key_is_in_no_file_after_connect_upload_and_disconnect() {
    let s = Site::start().await;
    let store = Arc::new(MemorySecretStore::new());
    let credentials = EvnxtCredentials::new(store.clone());
    credentials
        .connect(EvnxtKey::new(mock::KEY_GOOD).unwrap(), true)
        .unwrap();
    let c = s.client(credentials.key().unwrap().unwrap().expose());
    let info = c.account().await.unwrap();
    let p = s.package("a", 2, 1);
    let root = s.dir.path().join("crawls");
    let mut journal = os_store::registry::evnxt::EvnxtJournal::open(&root).unwrap();
    let mut entry = os_store::registry::evnxt::JournalEntry::new(
        IdempotencyKey::new(),
        &info.account,
        &info.websites[0],
        p.request.clone(),
        p.path.clone(),
        now(),
    );
    journal.put(&entry).unwrap();
    let t = c
        .announce(mock::SITE_EXAMPLE, &entry.key, &entry.request)
        .await
        .unwrap();
    entry.upload_id = Some(t.upload_id.clone());
    s.mock.set_scenario(Scenario::EchoKey);
    entry.detail = Some(c.complete(&t.upload_id).await.unwrap_err().to_string());
    journal.put(&entry).unwrap();
    credentials.disconnect().unwrap();
    assert_eq!(credentials.key().unwrap(), None);

    let mut files = 0;
    let mut dirs = vec![s.dir.path().to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for f in std::fs::read_dir(dir).unwrap() {
            let path = f.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            // Unter Windows sperrt SQLite Bereiche der -shm-Datei; sie enthält nur den WAL-Index.
            if path.to_string_lossy().ends_with("-shm") {
                continue;
            }
            files += 1;
            let bytes = std::fs::read(&path).unwrap();
            assert!(
                !bytes
                    .windows(mock::KEY_GOOD.len())
                    .any(|w| w == mock::KEY_GOOD.as_bytes()),
                "{}",
                path.display()
            );
        }
    }
    assert!(files >= 2);
}

// spec: CLOUD-003
#[tokio::test]
async fn quota_shows_the_latest_answer_and_missing_values_stay_missing() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_KLEIN);
    let before = c.account().await.unwrap().websites;
    assert!(!before[0].quota_exhausted());
    upload(&c, &s.package("a", 2, 1)).await;
    let after = c.account().await.unwrap().websites;
    assert_eq!(after[0].id, mock::SITE_EXAMPLE);
    assert_eq!(after[0].quota.as_ref().unwrap().used, Some(10));
    assert!(after[0].quota_exhausted());
    assert_eq!(after[1..], before[1..], "Kontingent gilt je Website");

    let none = s.client(mock::KEY_OHNE_ANGABE).account().await.unwrap();
    assert_eq!(none.websites[0].quota, None);
    assert!(!none.websites[0].quota_exhausted());
    let c = s.client(mock::KEY_OHNE_ERNEUERUNG);
    let quota = || async { c.account().await.unwrap().websites.remove(0).quota.unwrap() };
    let q = quota().await;
    assert_eq!((q.used, q.renews_at), (Some(1), None));
    s.mock.edit_account("acc-ohne-erneuerung", |a| {
        a.websites[0].quota.as_mut().unwrap().unit = "seiten_je_woche".into()
    });
    assert_eq!(quota().await.unit.as_deref(), Some("seiten_je_woche"));
}

// ---------------------------------------------------------------------------------------------------------------
// Vertrag F2 bis F6

// spec: CLOUD-012
#[tokio::test]
async fn an_upload_arrives_complete_with_the_announced_checksum() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 3, 1);
    let t = announce(&c, &p).await.unwrap();
    assert_eq!(
        (t.part_bytes, t.parts, t.next_part),
        (Some(PART), Some(3), Some(1))
    );
    assert_eq!(t.state, UploadState::Announced);
    assert_eq!(t.website_id.as_deref(), Some(mock::SITE_EXAMPLE));
    assert!(t.expires_at.is_some());
    let progress = Arc::new(AtomicU64::new(0));
    // Reihenfolge frei; jede Antwort nennt den Stand.
    for (n, confirmed) in [(2, vec![2]), (1, vec![1, 2])] {
        let seen = progress.clone();
        let status = c
            .upload_part(&t.upload_id, n, &p.part(n), move |b| {
                seen.store(b, Ordering::SeqCst)
            })
            .await
            .unwrap();
        assert_eq!(status.confirmed_parts, confirmed);
        assert_eq!(progress.load(Ordering::SeqCst), PART);
    }
    let status = c.status(&t.upload_id).await.unwrap();
    assert_eq!(status.state, UploadState::Announced);
    assert_eq!(status.confirmed_parts, [1, 2]);
    assert_eq!(status.next_part, Some(3));
    assert_eq!(used(&s), 3);
    send_part(&c, &t.upload_id, &p, 3).await.unwrap();
    c.complete(&t.upload_id).await.unwrap();

    let got = s.mock.upload(&t.upload_id).unwrap();
    assert_eq!(got.file(), std::fs::read(&p.path).unwrap());
    assert_eq!(got.website, mock::SITE_EXAMPLE);
    assert_eq!(
        got.request["manifest"]["final_url"],
        serde_json::Value::Null
    );
    assert!(got.request["manifest"]
        .as_object()
        .unwrap()
        .contains_key("final_url"));
    assert_eq!(used(&s), 4);
    assert_eq!(s.mock.crawl_bytes(), p.request.size_bytes);

    s.mock.set_state(&t.upload_id, "ready");
    let ready = c.status(&t.upload_id).await.unwrap();
    assert_eq!(ready.state, UploadState::Ready);
    assert!(ready.report_url.unwrap().starts_with("https://evnxt.de/"));
    s.mock.set_failed(
        &t.upload_id,
        "no_pages",
        &format!("Keine Seiten {}", mock::KEY_GOOD),
    );
    let failed = c.status(&t.upload_id).await.unwrap();
    assert_eq!(failed.reason, Some(FailReason::NoPages));
    let message = failed.message.unwrap();
    assert!(message.starts_with("Keine Seiten "));
    assert_no_key(&message, mock::KEY_GOOD);
    assert_eq!(used(&s), 3, "gescheitert: Kontingent zurück");
    s.mock.set_failed(&t.upload_id, "mondphase", "Neuer Grund");
    let failed = c.status(&t.upload_id).await.unwrap();
    assert_eq!(failed.reason, Some(FailReason::Unknown("mondphase".into())));
    assert_eq!(failed.message.as_deref(), Some("Neuer Grund"));
}

// spec: CLOUD-012
#[tokio::test]
async fn announce_part_complete_and_abort_are_repeatable() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 2, 1);
    let key = IdempotencyKey::new();
    let send = || c.announce(mock::SITE_EXAMPLE, &key, &p.request);
    let (a, b) = tokio::join!(send(), send());
    let first = a.unwrap();
    assert_eq!(first, b.unwrap(), "auch parallel derselbe Upload");
    assert_eq!(s.mock.uploads().len(), 1);
    assert_eq!(s.mock.requests()[0].idempotency_key, Some(key.to_string()));

    let id = &first.upload_id;
    for n in [1, 1, 2] {
        send_part(&c, id, &p, n).await.unwrap();
    }
    assert_eq!(c.status(id).await.unwrap().confirmed_parts, [1, 2]);
    assert_eq!(c.complete(id).await.unwrap().state, UploadState::Received);
    s.mock.set_state(id, "processing");
    assert_eq!(c.complete(id).await.unwrap().state, UploadState::Processing);
    assert_eq!(used(&s), 4);

    let q = s.package("b", 2, 2);
    let id = announce(&c, &q).await.unwrap().upload_id;
    send_part(&c, &id, &q, 1).await.unwrap();
    for _ in 0..2 {
        assert_eq!(c.abort(&id).await.unwrap().state, UploadState::Aborted);
    }
    assert_eq!(c.status(&id).await.unwrap().state, UploadState::Aborted);
    assert_eq!(used(&s), 4);
}

// spec: CLOUD-012
#[tokio::test]
async fn lost_answers_lead_to_the_same_upload() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 1, 1);
    let key = IdempotencyKey::new();
    s.mock.set_scenario(Scenario::LostCreateResponse);
    let e = c
        .announce(mock::SITE_EXAMPLE, &key, &p.request)
        .await
        .unwrap_err();
    assert_eq!(e, EvnxtError::Connection);
    let t = c
        .announce(mock::SITE_EXAMPLE, &key, &p.request)
        .await
        .unwrap();
    assert_eq!(s.mock.uploads().len(), 1);
    send_part(&c, &t.upload_id, &p, 1).await.unwrap();
    s.mock.set_scenario(Scenario::LostCompleteResponse);
    assert_eq!(
        c.complete(&t.upload_id).await.unwrap_err(),
        EvnxtError::Connection
    );
    assert_eq!(
        c.status(&t.upload_id).await.unwrap().state,
        UploadState::Received
    );
    assert_eq!(used(&s), 4);
}

// spec: CLOUD-012
#[tokio::test]
async fn an_interrupted_transfer_continues_with_the_missing_parts() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 4, 1);
    let id = announce(&c, &p).await.unwrap().upload_id;
    s.mock.set_scenario(Scenario::DropAfterHalf);
    send_part(&c, &id, &p, 1).await.unwrap();
    send_part(&c, &id, &p, 2).await.unwrap();
    assert_eq!(send_part(&c, &id, &p, 3).await, Err(EvnxtError::Connection));
    assert_eq!(c.status(&id).await, Err(EvnxtError::Connection));
    s.mock.set_scenario(Scenario::Ok);
    assert_eq!(c.status(&id).await.unwrap().next_part, Some(3));
    for n in 3..=4 {
        send_part(&c, &id, &p, n).await.unwrap();
    }
    c.complete(&id).await.unwrap();
    assert_eq!(
        s.mock.upload(&id).unwrap().file(),
        std::fs::read(&p.path).unwrap()
    );
}

// Die Teilanfrage dauert länger als das Gesamtlimit anderer Anfragen und gelingt; ohne Bytefluss bricht sie ab.
// spec: CLOUD-012
#[tokio::test]
async fn parts_have_no_total_limit_but_end_when_nothing_flows() {
    let s = Site::start().await;
    s.mock.set_limits(10_000_000, 1_000_000);
    s.mock.set_slow_part(100_000, Duration::from_millis(150));
    s.mock.set_scenario(Scenario::SlowPart);
    let mut p = s.package("a", 1, 1);
    let bytes = vec![7u8; 1_000_000];
    std::fs::write(&p.path, &bytes).unwrap();
    p.request.size_bytes = 1_000_000;
    p.request.sha256 = os_store::meta::sha256_range(&p.path, 0, 1_000_000).unwrap();
    let t = announce(&s.client(mock::KEY_GOOD), &p).await.unwrap();
    let whole = FilePart {
        path: p.path.clone(),
        offset: 0,
        len: 1_000_000,
    };
    let c = s.client(mock::KEY_GOOD).with_limits(Limits {
        request: Duration::from_millis(500),
        ..Limits::default()
    });
    c.upload_part(&t.upload_id, 1, &whole, |_| {})
        .await
        .unwrap();

    s.mock.set_scenario(Scenario::StalledPart);
    let c = s.client(mock::KEY_GOOD).with_limits(Limits {
        stall: Duration::from_secs(1),
        ..Limits::default()
    });
    let e = c
        .upload_part(&t.upload_id, 1, &whole, |_| {})
        .await
        .unwrap_err();
    assert_eq!(e, EvnxtError::Stalled(1));
    assert_eq!(e.action(), ErrorAction::Retry { after: None });
}

// spec: CLOUD-012
#[tokio::test]
async fn a_missing_or_shortened_copy_is_a_local_error() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 2, 1);
    let id = announce(&c, &p).await.unwrap().upload_id;
    std::fs::write(&p.path, b"kurz").unwrap();
    assert_eq!(send_part(&c, &id, &p, 1).await, Err(EvnxtError::LocalFile));
    std::fs::remove_file(&p.path).unwrap();
    assert_eq!(send_part(&c, &id, &p, 1).await, Err(EvnxtError::LocalFile));
    assert_eq!(s.mock.count(Endpoint::Part), 0);
}

// Eine Kennung, die kein einzelner Pfadabschnitt ist, wird nie gesendet und in keiner Antwort angenommen.
// spec: CLOUD-012
#[tokio::test]
async fn ids_cannot_redirect_a_request_to_another_endpoint() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 1, 1);
    let bad = [
        "",
        ".",
        "..",
        ".\t.",
        ".\n.",
        "../account?x=1#y",
        "%2e%2e",
        "..\\account",
    ];
    for id in bad {
        let results = [
            c.status(id).await.map(|_| ()),
            c.complete(id).await.map(|_| ()),
            c.abort(id).await.map(|_| ()),
            send_part(&c, id, &p, 1).await.map(|_| ()),
            c.announce(id, &IdempotencyKey::new(), &p.request)
                .await
                .map(|_| ()),
        ];
        for r in results {
            assert_eq!(r, Err(EvnxtError::InvalidId), "{id:?}");
        }
    }
    assert!(s.mock.requests().is_empty());

    for (n, id) in bad.into_iter().enumerate() {
        s.mock.set_next_upload_id(id);
        let q = s.package(&format!("p{n}"), 1, 10 + n as u64);
        let r = announce(&c, &q).await;
        assert_eq!(r, Err(EvnxtError::UnexpectedResponse), "{id:?}");
        s.mock.expire(id);

        s.mock.fail_next(
            Endpoint::Announce,
            409,
            "already_exists",
            "Schon da",
            json!({"upload_id": id, "state": "ready", "report_url": null}),
        );
        let EvnxtError::Service(e) = announce(&c, &q).await.unwrap_err() else {
            panic!()
        };
        assert_eq!(e.existing_upload(), None, "{id:?}");
    }

    // Jede zulässige Kennung bleibt genau ein Pfadabschnitt unter `crawl-uploads`.
    for id in ["...", ".a", "a;b=c", "a&b", "a:b@c", "\"<>^`{|}"] {
        let e = c.status(id).await.unwrap_err();
        assert_eq!(code(&e), "not_found");
        let path = s.mock.requests().pop().unwrap().path;
        let rest = path.strip_prefix("/api/v1/crawl-uploads/").unwrap();
        assert!(!rest.is_empty() && !rest.contains('/'), "{path}");
    }
}

// spec: CLOUD-001
// spec: CLOUD-003
#[tokio::test]
async fn a_website_with_an_invalid_id_is_left_out_and_the_account_stays_usable() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let all = c.account().await.unwrap();
    assert_eq!(all.skipped_websites, 0);
    s.mock.edit_account("acc-good", |a| {
        a.websites[1].id = ".\t.".into();
        a.websites[3].id = "a/b".into();
    });
    let info = c.account().await.unwrap();
    assert_eq!(info.skipped_websites, 2);
    let expected: Vec<_> = [0, 2, 4].map(|i| all.websites[i].clone()).into();
    assert_eq!(info.websites, expected);
    assert!(info.can_send());
    upload(&c, &s.package("a", 1, 1)).await;

    for id in [".\t.", "", "a/b"] {
        let s = Site::start().await;
        s.mock.edit_account_id("acc-good", id);
        let r = s.client(mock::KEY_GOOD).account().await;
        assert_eq!(r, Err(EvnxtError::UnexpectedResponse), "{id:?}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Neue Fassung und vorhandener Inhalt (F2, CLOUD-014)

// Zahl (Form des Dienstes) und Text führen zu denselben Kennungen, in jedem Schritt und im Journal.
// spec: CLOUD-001
// spec: CLOUD-012
#[tokio::test]
async fn numeric_and_text_ids_are_the_same_account_and_website() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let raw = os_integrations::http::client(&Default::default()).unwrap();
    let mut seen = Vec::new();
    for text in [false, true] {
        s.mock.set_text_ids(text);
        let body = raw
            .get(format!("{}/api/v1/account", s.server.base_url("evnxt")))
            .bearer_auth(mock::KEY_GOOD)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let wire: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(wire["data"]["websites"][0]["id"].is_u64(), !text);
        assert_eq!(wire["data"]["account"]["id"].is_u64(), !text);

        let mut info = c.account().await.unwrap();
        info.websites.iter_mut().for_each(|w| w.quota = None);
        assert_eq!((info.websites.len(), info.skipped_websites), (5, 0));
        let site = info.websites[0].clone();
        let p = s.package(&format!("form-{text}"), 2, 1 + u64::from(text));
        let key = IdempotencyKey::new();
        let t = c.announce(&site.id, &key, &p.request).await.unwrap();
        let mut websites = vec![t.website_id.clone()];
        for n in 1..=2 {
            let part = send_part(&c, &t.upload_id, &p, n).await.unwrap();
            websites.push(part.website_id);
        }
        let done = c.complete(&t.upload_id).await.unwrap();
        websites.push(done.website_id);
        websites.push(c.status(&t.upload_id).await.unwrap().website_id);
        assert!(websites
            .iter()
            .all(|w| w.as_deref() == Some(mock::SITE_EXAMPLE)));

        let mut journal =
            os_store::registry::evnxt::EvnxtJournal::open(&s.dir.path().join("crawls")).unwrap();
        let mut entry = os_store::registry::evnxt::JournalEntry::new(
            key,
            &info.account,
            &site,
            p.request.clone(),
            p.path.clone(),
            now(),
        );
        entry.upload_id = Some(t.upload_id);
        entry.state = Some(done.state);
        journal.put(&entry).unwrap();
        assert!(journal
            .find_content(
                mock::ACCOUNT_GOOD,
                mock::SITE_EXAMPLE,
                &p.request.content_sha256
            )
            .unwrap()
            .is_some());
        seen.push(info);
    }
    assert_eq!(seen[0], seen[1]);
    assert_eq!(seen[0].websites[1].display_name(), "shop.example.org");
    assert!(seen[0].websites[3].display_name().starts_with("Müller"));
}

// spec: CLOUD-001
#[tokio::test]
async fn ids_of_any_other_type_are_invalid() {
    for bad in [json!(3.5), json!(-1), json!(null), json!(true), json!([35])] {
        let s = Site::start().await;
        let c = s.client(mock::KEY_GOOD);
        let id = announce(&c, &s.package("a", 1, 1)).await.unwrap().upload_id;
        s.mock.set_id_json(mock::SITE_EXAMPLE, bad.clone());
        let info = c.account().await.unwrap();
        assert_eq!(info.skipped_websites, 1, "{bad}");
        assert!(info.websites.iter().all(|w| w.id != mock::SITE_EXAMPLE));
        assert_eq!(info.websites.len(), 4);
        assert_eq!(c.status(&id).await, Err(EvnxtError::UnexpectedResponse));
        s.mock.set_id_json(mock::ACCOUNT_GOOD, bad.clone());
        assert_eq!(c.account().await, Err(EvnxtError::UnexpectedResponse));
    }
}

// spec: CLOUD-014
#[tokio::test]
async fn a_new_version_is_accepted_without_quota_and_replaces_only_when_ready() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_KLEIN);
    let v1 = upload(&c, &s.package("v1", 1, 1)).await;
    let used = || s.mock.used("acc-klein", mock::SITE_EXAMPLE).unwrap();
    assert_eq!(used(), 10, "Kontingent jetzt verbraucht");
    // Anderer Crawl derselben Website: zählt, also abgelehnt.
    let e = announce(&c, &s.package("x", 1, 2)).await.unwrap_err();
    assert_eq!(code(&e), "quota_exhausted");

    s.mock.set_state(&v1, "ready");
    let v2 = upload(&c, &s.package("v2", 1, 1)).await;
    s.mock.set_failed(&v2, "processing_failed", "nicht lesbar");
    assert_eq!(used(), 10);
    assert_eq!(c.status(&v1).await.unwrap().state, UploadState::Ready);

    let v3 = upload(&c, &s.package("v3", 1, 1)).await;
    s.mock.set_state(&v3, "processing");
    assert_eq!(c.status(&v1).await.unwrap().state, UploadState::Ready);
    s.mock.set_state(&v3, "ready");
    let gone = c.status(&v1).await.unwrap_err();
    assert_eq!(code(&gone), "not_found");
    assert_eq!(gone.action(), ErrorAction::UploadUnknown);
    assert_eq!(used(), 10);

    // Auswertung gelöscht: derselbe Inhalt wird neu angenommen und nicht gezählt.
    s.mock.remove_upload(&v3);
    let again = upload(&c, &s.package("v3", 1, 1)).await;
    assert_ne!(again, v3);
    assert_eq!(used(), 10);

    // Gleicher Crawl heißt: Beginn auf die Sekunde gleich.
    let mut p = s.package("v4", 1, 1);
    p.request.manifest.started_at = now().plus(Duration::from_millis(999));
    let id = announce(&c, &p).await.unwrap().upload_id;
    c.abort(&id).await.unwrap();
    p.request.manifest.started_at = now().plus(Duration::from_secs(1));
    assert_eq!(
        code(&announce(&c, &p).await.unwrap_err()),
        "quota_exhausted"
    );
}

// spec: CLOUD-014
#[tokio::test]
async fn a_crawl_counts_once_per_website_while_any_version_survives() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_KLEIN);
    let used = |site| s.mock.used("acc-klein", site).unwrap();
    let v1 = upload(&c, &s.package("v1", 1, 1)).await;
    s.mock.set_state(&v1, "processing");
    // Die vorige Fassung wird noch verarbeitet: angenommen trotz verbrauchtem Kontingent, nicht erneut gezählt.
    let v2 = upload(&c, &s.package("v2", 1, 1)).await;
    assert_eq!(used(mock::SITE_EXAMPLE), 10);
    s.mock.set_failed(&v1, "processing_failed", "");
    assert_eq!(used(mock::SITE_EXAMPLE), 10, "eine Fassung lebt noch");
    s.mock.set_failed(&v2, "processing_failed", "");
    assert_eq!(used(mock::SITE_EXAMPLE), 9, "alle gescheitert");
    upload(&c, &s.package("v3", 1, 1)).await;
    assert_eq!(used(mock::SITE_EXAMPLE), 10);

    // Derselbe Crawl an einer zweiten Website zählt dort.
    let mut p = s.package("v3", 1, 1);
    p.request.manifest.final_url = Some("https://shop.example.org/".into());
    let id = c
        .announce(mock::SITE_SHOP, &IdempotencyKey::new(), &p.request)
        .await
        .unwrap()
        .upload_id;
    send_part(&c, &id, &p, 1).await.unwrap();
    c.complete(&id).await.unwrap();
    assert_eq!(used(mock::SITE_SHOP), 10);
    assert_eq!(used(mock::SITE_EXAMPLE), 10);
}

// Eine Adresse kommt unverändert an oder gar nicht.
// spec: CLOUD-013
#[tokio::test]
async fn a_report_address_is_never_shortened_or_altered() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 1, 1);
    let id = upload(&c, &p).await;
    s.mock.set_state(&id, "ready");
    let long = format!("https://evnxt.de/audits/{}", "a".repeat(1500));
    let with_key = format!("https://evnxt.de/?k={}", mock::KEY_GOOD);
    let too_long = format!("https://evnxt.de/{}", "a".repeat(2048));
    for (address, usable) in [
        (long.as_str(), true),
        // Fremder Host: Darüber entscheidet der Ablauf mit einer Meldung.
        ("https://evnxt.example.test/x", true),
        (too_long.as_str(), false),
        (with_key.as_str(), false),
        ("https://evnxt.de/a b", false),
        ("kein-url", false),
        ("", false),
    ] {
        s.mock.set_report_url(&id, address);
        let expected = usable.then_some(address);
        let status = c.status(&id).await.unwrap();
        assert_eq!(status.report_url.as_deref(), expected);
        let EvnxtError::Service(e) = announce(&c, &p).await.unwrap_err() else {
            panic!()
        };
        assert_eq!(e.report_url(), expected);
        assert_eq!(e.existing_upload(), Some(id.as_str()));
        assert_no_key(&format!("{status:?} {e:?}"), mock::KEY_GOOD);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// F7: je Fehlercode ein Test

/// Der Dienst antwortet auf F2 mit `code`; geprüft werden Zuordnung, Verhalten und „keine eigene Wiederholung“.
async fn forced(
    code: &str,
    status: u16,
    fields: serde_json::Value,
) -> os_model::evnxt::ServiceError {
    let s = Site::start().await;
    s.mock
        .fail_next(Endpoint::Announce, status, code, "Meldung", fields);
    let e = announce(&s.client(mock::KEY_GOOD), &s.package("a", 1, 1))
        .await
        .unwrap_err();
    assert_eq!(s.mock.requests().len(), 1);
    assert_eq!(e.to_string(), format!("{status} Meldung"));
    let EvnxtError::Service(e) = e else {
        panic!("{e:?}")
    };
    assert_eq!(e.code.as_str(), code);
    assert!(!matches!(e.code, ErrorCode::Unknown(_)));
    e
}

// spec: CLOUD-012
#[tokio::test]
async fn f7_unauthenticated() {
    let e = forced("unauthenticated", 401, json!({})).await;
    assert_eq!(e.action(), ErrorAction::HaltUntilReconnect);
}

// spec: CLOUD-012
#[tokio::test]
async fn f7_key_revoked_midway_continues_with_a_new_key_of_the_same_account() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 2, 1);
    let id = announce(&c, &p).await.unwrap().upload_id;
    s.mock.set_scenario(Scenario::RevokedMidway);
    send_part(&c, &id, &p, 1).await.unwrap();
    let e = send_part(&c, &id, &p, 2).await.unwrap_err();
    assert_eq!(code(&e), "key_revoked");
    assert_eq!(e.action(), ErrorAction::HaltUntilReconnect);
    let new = s.client(mock::KEY_GOOD_NEW);
    send_part(&new, &id, &p, 2).await.unwrap();
    new.complete(&id).await.unwrap();
    // Ein anderes Konto sieht den Upload nicht.
    let e = s.client(mock::KEY_OTHER).status(&id).await.unwrap_err();
    assert_eq!(code(&e), "not_found");
}

// spec: CLOUD-001
#[tokio::test]
async fn f7_insufficient_scope() {
    let e = forced(
        "insufficient_scope",
        403,
        json!({"required_scope": "crawl:write"}),
    )
    .await;
    assert_eq!(e.required_scope(), Some("crawl:write"));
    assert_eq!(e.action(), ErrorAction::HaltUntilReconnect);
}

// spec: CLOUD-012
#[tokio::test]
async fn f7_quota_exhausted() {
    let s = Site::start().await;
    s.mock.set_scenario(Scenario::QuotaExhausted);
    let c = s.client(mock::KEY_GOOD);
    let e = announce(&c, &s.package("a", 1, 1)).await.unwrap_err();
    assert_eq!(e.action(), ErrorAction::QuotaExhausted);
    let EvnxtError::Service(e) = e else { panic!() };
    assert_eq!((e.status, e.code.as_str()), (402, "quota_exhausted"));
    assert_eq!(e.renews_at().unwrap().to_db(), "2026-12-31T23:00:00.000Z");
    assert_eq!(s.mock.requests().len(), 1);
    assert_eq!(s.mock.crawl_bytes(), 0);
    // Ohne gemeldete Erneuerung fehlt sie.
    let e = announce(&s.client(mock::KEY_OHNE_ERNEUERUNG), &s.package("a", 1, 1))
        .await
        .unwrap_err();
    let EvnxtError::Service(e) = e else { panic!() };
    assert_eq!(e.renews_at(), None);
}

// spec: CLOUD-012
#[tokio::test]
async fn f7_rate_limit_exceeded() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    s.mock.set_scenario(Scenario::Throttle);
    let e = c.account().await.unwrap_err();
    assert_eq!(code(&e), "rate_limit_exceeded");
    assert_eq!(
        e.action(),
        ErrorAction::Retry {
            after: Some(Duration::from_secs(2))
        }
    );
    s.mock.set_scenario(Scenario::Ok);
    s.mock.throttle_next(Endpoint::Account, "7200");
    assert_eq!(
        c.account().await.unwrap_err().action(),
        ErrorAction::HaltFor(Duration::from_secs(7200))
    );
    assert_eq!(s.mock.requests().len(), 2);
}

// spec: CLOUD-012
#[tokio::test]
async fn f7_validation_failed() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let mut p = s.package("a", 1, 1);
    p.request.sha256 = "ABC".into();
    let e = announce(&c, &p).await.unwrap_err();
    assert_eq!(code(&e), "validation_failed");
    assert_eq!(e.action(), ErrorAction::Reject);
    let EvnxtError::Service(e) = e else { panic!() };
    assert!(e.fields["sha256"][0].is_string(), "je Feld eine Liste");

    let p = s.package("b", 2, 2);
    let id = announce(&c, &p).await.unwrap().upload_id;
    let mut short = p.part(1);
    short.len -= 1;
    let e = c.upload_part(&id, 1, &short, |_| {}).await.unwrap_err();
    let EvnxtError::Service(e) = e else { panic!() };
    assert_eq!(e.code, ErrorCode::ValidationFailed);
    assert_eq!(e.expected_bytes(), Some(PART));
}

// spec: CLOUD-012
#[tokio::test]
async fn f7_not_found_depends_on_the_endpoint() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 1, 1);
    s.mock.set_scenario(Scenario::ServiceOff);
    let e = c.account().await.unwrap_err();
    assert_eq!(code(&e), "not_found");
    assert_eq!(e.action(), ErrorAction::ServiceUnavailable);
    s.mock.set_scenario(Scenario::Ok);
    let e = c
        .announce("site-unbekannt", &IdempotencyKey::new(), &p.request)
        .await
        .unwrap_err();
    assert_eq!(code(&e), "not_found");
    assert_eq!(e.action(), ErrorAction::ReloadWebsites);
    s.mock.fail_next_plain(Endpoint::Account, 404);
    assert_eq!(
        c.account().await.unwrap_err().action(),
        ErrorAction::ServiceUnavailable
    );
    for e in [
        send_part(&c, "upl-9", &p, 1).await.unwrap_err(),
        c.status("upl-9").await.unwrap_err(),
        c.complete("upl-9").await.unwrap_err(),
        c.abort("upl-9").await.unwrap_err(),
    ] {
        assert_eq!(code(&e), "not_found");
        assert_eq!(e.action(), ErrorAction::UploadUnknown);
    }
}

// spec: CLOUD-012
#[tokio::test]
async fn f7_invalid_state_names_the_state_of_an_expired_or_aborted_upload() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("b", 2, 2);
    let id = announce(&c, &p).await.unwrap().upload_id;
    s.mock.set_scenario(Scenario::Expired);
    send_part(&c, &id, &p, 1).await.unwrap();
    assert_eq!(c.status(&id).await.unwrap().state, UploadState::Expired);
    let aborted = announce(&c, &p).await.unwrap().upload_id;
    c.abort(&aborted).await.unwrap();
    for (e, state) in [
        (send_part(&c, &id, &p, 2).await, UploadState::Expired),
        (c.complete(&id).await, UploadState::Expired),
        (send_part(&c, &aborted, &p, 1).await, UploadState::Aborted),
    ] {
        let EvnxtError::Service(e) = e.unwrap_err() else {
            panic!()
        };
        assert_eq!((e.status, e.code.as_str()), (409, "invalid_state"));
        assert_eq!(e.state(), Some(state));
        assert_eq!(e.action(), ErrorAction::QueryStatus);
    }
}

// spec: CLOUD-003
#[tokio::test]
async fn f7_not_available() {
    let s = Site::start().await;
    let mut p = s.package("a", 1, 1);
    p.request.manifest.start_url = "https://gesperrt.test/".into();
    let e = s
        .client(mock::KEY_GOOD)
        .announce(mock::SITE_LOCKED, &IdempotencyKey::new(), &p.request)
        .await
        .unwrap_err();
    assert_eq!(code(&e), "not_available");
    assert_eq!(e.action(), ErrorAction::Reject);
}

// spec: CLOUD-012
#[tokio::test]
async fn f7_temporarily_unavailable() {
    let e = forced("temporarily_unavailable", 503, json!({})).await;
    assert_eq!(e.action(), ErrorAction::Retry { after: None });
    let wait = os_model::evnxt::ServiceError {
        retry_after: Some(Duration::from_secs(30)),
        ..e
    };
    assert_eq!(
        wait.action(),
        ErrorAction::Retry {
            after: Some(Duration::from_secs(30))
        }
    );
}

// Höchstens drei offene Anmeldungen je Website; eine Wiederholung zählt nicht dazu, ein Abbruch macht Platz.
// spec: CLOUD-012
#[tokio::test]
async fn a_fourth_open_upload_per_website_is_throttled() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let mut ids = Vec::new();
    for n in 1..=3 {
        let p = s.package(&format!("p{n}"), 1, n);
        ids.push(announce(&c, &p).await.unwrap().upload_id);
    }
    let mut p = s.package("p4", 1, 4);
    let e = announce(&c, &p).await.unwrap_err();
    assert_eq!(code(&e), "rate_limit_exceeded");
    assert!(matches!(e.action(), ErrorAction::Retry { after: Some(_) }));
    c.abort(&ids[0]).await.unwrap();
    announce(&c, &p).await.unwrap();
    p.request.manifest.start_url = "https://shop.example.org/".into();
    c.announce(mock::SITE_SHOP, &IdempotencyKey::new(), &p.request)
        .await
        .unwrap();
}

// spec: CLOUD-010
#[tokio::test]
async fn f7_too_large() {
    let s = Site::start().await;
    s.mock.set_limits(1000, PART);
    let e = announce(&s.client(mock::KEY_GOOD), &s.package("a", 2, 1))
        .await
        .unwrap_err();
    assert_eq!(e.action(), ErrorAction::Reject);
    let EvnxtError::Service(e) = e else { panic!() };
    assert_eq!((e.status, e.code.as_str()), (413, "too_large"));
    assert_eq!(e.max_bytes(), Some(1000));
}

// spec: CLOUD-014
#[tokio::test]
async fn f7_already_exists() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 1, 1);
    let id = s.mock.seed_ready(
        "acc-good",
        mock::SITE_EXAMPLE,
        serde_json::to_value(&p.request).unwrap(),
    );
    let before = used(&s);
    let e = announce(&c, &p).await.unwrap_err();
    assert_eq!(e.action(), ErrorAction::UseExisting);
    let EvnxtError::Service(e) = e else { panic!() };
    assert_eq!((e.status, e.code.as_str()), (409, "already_exists"));
    assert_eq!(e.existing_upload(), Some(id.as_str()));
    assert_eq!(e.state(), Some(UploadState::Ready));
    assert_eq!(
        e.report_url(),
        Some(format!("https://evnxt.de/audits/{id}").as_str())
    );
    // Noch nicht ausgewertet: `null`.
    s.mock.set_state(&id, "processing");
    let EvnxtError::Service(e) = announce(&c, &p).await.unwrap_err() else {
        panic!()
    };
    assert_eq!(e.state(), Some(UploadState::Processing));
    assert_eq!(e.report_url(), None);
    assert_eq!(s.mock.crawl_bytes(), 0);
    assert_eq!(used(&s), before);
}

// spec: CLOUD-012
#[tokio::test]
async fn f7_unsupported_file() {
    let e = forced("unsupported_file", 422, json!({})).await;
    assert_eq!(e.action(), ErrorAction::Reject);
}

// spec: CLOUD-018
#[tokio::test]
async fn f7_source_not_stored() {
    let e = forced("source_not_stored", 422, json!({})).await;
    assert_eq!(e.action(), ErrorAction::Reject);
}

// spec: CLOUD-010
#[tokio::test]
async fn f7_crawl_not_finished() {
    let s = Site::start().await;
    let mut p = s.package("a", 1, 1);
    p.request.manifest.state = "Paused".into();
    let e = announce(&s.client(mock::KEY_GOOD), &p).await.unwrap_err();
    assert_eq!(code(&e), "crawl_not_finished");
    assert_eq!(e.action(), ErrorAction::Reject);
}

// spec: CLOUD-010
#[tokio::test]
async fn f7_domain_mismatch() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let mut p = s.package("a", 1, 1);
    p.request.manifest.start_url = "https://notexample.org/".into();
    let e = announce(&c, &p).await.unwrap_err();
    assert_eq!(code(&e), "domain_mismatch");
    assert_eq!(e.action(), ErrorAction::ReloadWebsites);
    // Das Ziel der Weiterleitung genügt.
    p.request.manifest.final_url = Some("https://example.org/".into());
    announce(&c, &p).await.unwrap();
    // Website ohne bestätigte Domain: Upload möglich.
    p.request.manifest.start_url = "https://unbestaetigt.test/".into();
    c.announce(mock::SITE_UNVERIFIED, &IdempotencyKey::new(), &p.request)
        .await
        .unwrap();
}

// spec: CLOUD-012
#[tokio::test]
async fn f2_idempotency_mismatch() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let key = IdempotencyKey::new();
    let (a, b) = (s.package("a", 1, 1), s.package("b", 1, 2));
    c.announce(mock::SITE_EXAMPLE, &key, &a.request)
        .await
        .unwrap();
    let e = c
        .announce(mock::SITE_EXAMPLE, &key, &b.request)
        .await
        .unwrap_err();
    assert_eq!(code(&e), "idempotency_mismatch");
    assert_eq!(e.action(), ErrorAction::Reject);
    assert_eq!(s.mock.uploads().len(), 1);
}

// spec: CLOUD-012
#[tokio::test]
async fn f3_part_checksum_mismatch() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 1, 1);
    let id = announce(&c, &p).await.unwrap().upload_id;
    s.mock.fail_next(
        Endpoint::Part,
        422,
        "part_checksum_mismatch",
        "falsch",
        json!({}),
    );
    let e = send_part(&c, &id, &p, 1).await.unwrap_err();
    assert_eq!(e.action(), ErrorAction::ResendPart);
    send_part(&c, &id, &p, 1).await.unwrap();

    // Der Mock prüft wirklich: Header und Rumpf passen nicht zusammen.
    let raw = os_integrations::http::client(&Default::default()).unwrap();
    let q = s.package("b", 1, 2);
    let id = announce(&c, &q).await.unwrap().upload_id;
    let response = raw
        .put(format!(
            "{}/api/v1/crawl-uploads/{id}/parts/1",
            s.server.base_url("evnxt")
        ))
        .bearer_auth(mock::KEY_GOOD)
        .header("X-Part-SHA256", "0".repeat(64))
        .body(std::fs::read(&q.path).unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 422);
    let body = response.text().await.unwrap();
    assert!(body.contains("part_checksum_mismatch"), "{body}");
    assert!(s.mock.upload(&id).unwrap().parts.is_empty());
}

// spec: CLOUD-012
#[tokio::test]
async fn f5_parts_missing() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let p = s.package("a", 2, 1);
    let id = announce(&c, &p).await.unwrap().upload_id;
    send_part(&c, &id, &p, 2).await.unwrap();
    let e = c.complete(&id).await.unwrap_err();
    assert_eq!(code(&e), "parts_missing");
    assert_eq!(e.action(), ErrorAction::QueryStatus);
    assert_eq!(c.status(&id).await.unwrap().next_part, Some(1));
}

// spec: CLOUD-012
#[tokio::test]
async fn f5_checksum_mismatch() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    // Einmal echt (falsch angemeldete Prüfsumme), einmal über das Szenario.
    let mut p = s.package("a", 1, 1);
    p.request.sha256 = "0".repeat(64);
    for (p, scenario) in [
        (p, Scenario::Ok),
        (s.package("b", 1, 2), Scenario::HashMismatch),
    ] {
        s.mock.set_scenario(scenario);
        let id = announce(&c, &p).await.unwrap().upload_id;
        send_part(&c, &id, &p, 1).await.unwrap();
        let e = c.complete(&id).await.unwrap_err();
        assert_eq!(code(&e), "checksum_mismatch");
        assert_eq!(e.action(), ErrorAction::Reject);
        let status = c.status(&id).await.unwrap();
        assert_eq!(status.reason, Some(FailReason::ChecksumMismatch));
    }
    assert_eq!(used(&s), 3);
}

// spec: CLOUD-012
#[tokio::test]
async fn f6_already_completed() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    let id = upload(&c, &s.package("a", 1, 1)).await;
    let e = c.abort(&id).await.unwrap_err();
    assert_eq!(code(&e), "already_completed");
    assert_eq!(e.action(), ErrorAction::QueryStatus);
    assert_eq!(c.status(&id).await.unwrap().state, UploadState::Received);
}

// spec: CLOUD-012
#[tokio::test]
async fn unknown_codes_and_answers_without_a_code_follow_the_status() {
    let s = Site::start().await;
    let c = s.client(mock::KEY_GOOD);
    s.mock
        .fail_next(Endpoint::Account, 503, "wartung", "Wartung", json!([]));
    let e = c.account().await.unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::Unknown("wartung".into())));
    assert_eq!(e.action(), ErrorAction::Retry { after: None });
    s.mock
        .fail_next(Endpoint::Account, 418, "teekanne", "Nein", json!({}));
    assert_eq!(c.account().await.unwrap_err().action(), ErrorAction::Reject);
    s.mock.fail_next_plain(Endpoint::Account, 502);
    let e = c.account().await.unwrap_err();
    assert_eq!(e.code(), Some(&ErrorCode::Missing));
    assert_eq!(e.action(), ErrorAction::Retry { after: None });
    assert!(!e.to_string().contains("<html>"));
}

// ---------------------------------------------------------------------------------------------------------------
// Mock (INTEG-019)

// spec: INTEG-019
#[tokio::test]
async fn the_four_required_scenarios_are_reachable_by_header() {
    let s = Site::start().await;
    let raw = os_integrations::http::client(&Default::default()).unwrap();
    for (scenario, status) in [
        ("ok", 200),
        ("empty", 200),
        ("error", 401),
        ("throttle", 429),
    ] {
        let response = raw
            .get(format!("{}/api/v1/account", s.server.base_url("evnxt")))
            .header("X-Scenario", scenario)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), status, "{scenario}");
        let v: serde_json::Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
        if scenario == "empty" {
            assert_eq!(v["data"]["websites"], json!([]));
        }
    }
    assert!(os_testsite::mocks::registry()
        .iter()
        .any(|m| m.name() == "evnxt" && m.base_url_key().is_none()));
}

// Ohne Aufruf des Clients geht keine Anfrage an evnxt; Schlüssel ablegen und Client anlegen senden nichts.
// spec: CLOUD-002
#[tokio::test]
async fn nothing_is_sent_without_an_explicit_call() {
    let s = Site::start().await;
    let credentials = EvnxtCredentials::new(Arc::new(MemorySecretStore::new()));
    credentials
        .connect(EvnxtKey::new(mock::KEY_GOOD).unwrap(), true)
        .unwrap();
    let _client = s.client(mock::KEY_GOOD);
    credentials.disconnect().unwrap();
    assert!(s.mock.requests().is_empty());
}

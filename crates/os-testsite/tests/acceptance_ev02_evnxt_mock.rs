// acceptance: independent
//! Unabhängige Prüfung des evnxt-Mocks gegen den Vertrag (`docs/spec/12-evnxt.md`, Abschnitt F), ohne den Client des
//! Produkts: Die Anfragen gehen als Rohtext über TCP. Ein Mock, der vom Vertrag abweicht, entwertet jeden Test, der
//! gegen ihn läuft.
use std::sync::Arc;

use os_testsite::mocks::evnxt::{
    EvnxtMock, Scenario, KEY_BAD, KEY_GOOD, KEY_KLEIN, KEY_OHNE_ANGABE, KEY_OHNE_ERNEUERUNG,
    KEY_OTHER, KEY_READONLY, SITE_EXAMPLE, SITE_LOCKED, SITE_SHOP,
};
use os_testsite::mocks::MockServer;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SHA_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const SHA_DE: &str = "959a45d44e6fcf58361ed004681556fe50129f2109e817dec098c00c9e5d2578";
const SHA_ABCA: &str = "5c3f67b7fa84dfbe1118387cad14793929845a5bc7c0080c4d8309d37baa68d0";
const SHA_BCDE: &str = "aaaaf2863e043b9df604158ad5c16ff1adaf3fd7e9fcea5dcb322b6762b3b59a";
/// SHA-256 der Datei `abcabcde`.
const SHA_FILE: &str = "eee8f00b315f5772c26d2f5050290c345b8f36dbe0b752a7b4b9a98714ae0e90";

struct Answer {
    status: u16,
    head: String,
    body: Value,
}

impl Answer {
    fn data(&self) -> &Value {
        assert!(self.status < 300, "{} {}", self.status, self.body);
        &self.body["data"]
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim())
    }
    /// Prüft Status, Code und die Form `{"error": {"code", "message", …}}`.
    #[track_caller]
    fn error(&self, status: u16, code: &str) -> &Value {
        let e = &self.body["error"];
        assert_eq!(
            (self.status, e["code"].as_str()),
            (status, Some(code)),
            "{}",
            self.body
        );
        assert!(e["message"].is_string());
        assert!(self.body.get("data").is_none());
        &e["fields"]
    }
}

struct Mock {
    mock: EvnxtMock,
    server: MockServer,
}

impl Mock {
    /// Teilgröße 3 Bytes; die Testdatei `abcabcde` hat damit drei Teile.
    async fn start() -> Mock {
        let mock = EvnxtMock::default();
        mock.set_limits(1_000, 3);
        let server = MockServer::start(vec![Arc::new(mock.clone())])
            .await
            .unwrap();
        Mock { mock, server }
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Answer {
        let mut head = format!(
            "{method} /evnxt/api/v1/{path} HTTP/1.1\r\nHost: evnxt.test\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        for (n, v) in headers {
            head.push_str(&format!("{n}: {v}\r\n"));
        }
        head.push_str("\r\n");
        let mut s = tokio::net::TcpStream::connect(self.server.addr())
            .await
            .unwrap();
        s.write_all(head.as_bytes()).await.unwrap();
        s.write_all(body).await.unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).await.unwrap();
        let text = String::from_utf8(raw).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        Answer {
            status: head.split(' ').nth(1).unwrap().parse().unwrap(),
            head: head.into(),
            body: serde_json::from_str(body).unwrap_or(Value::Null),
        }
    }

    async fn get(&self, key: &str, path: &str) -> Answer {
        self.send("GET", path, &[("Authorization", &bearer(key))], b"")
            .await
    }

    async fn announce(&self, site: &str, idem: &str, body: &Value) -> Answer {
        self.send(
            "POST",
            &format!("websites/{site}/crawl-uploads"),
            &[
                ("Authorization", &bearer(KEY_GOOD)),
                ("Content-Type", "application/json"),
                ("Idempotency-Key", idem),
            ],
            body.to_string().as_bytes(),
        )
        .await
    }

    async fn part(&self, id: &str, n: u32, body: &str, sha: &str) -> Answer {
        self.send(
            "PUT",
            &format!("crawl-uploads/{id}/parts/{n}"),
            &[
                ("Authorization", &bearer(KEY_GOOD)),
                ("Content-Type", "application/octet-stream"),
                ("X-Part-SHA256", sha),
            ],
            body.as_bytes(),
        )
        .await
    }

    async fn act(&self, method: &str, path: &str) -> Answer {
        self.send(method, path, &[("Authorization", &bearer(KEY_GOOD))], b"")
            .await
    }

    async fn complete(&self, id: &str) -> Answer {
        self.act("POST", &format!("crawl-uploads/{id}/complete"))
            .await
    }

    /// Anmeldung, alle Teile, Abschluss.
    async fn whole(&self, site: &str, idem: &str, body: &Value) -> String {
        let a = self.announce(site, idem, body).await;
        let id = a.data()["upload_id"].as_str().unwrap().to_string();
        for (n, data, sha) in [(1, "abc", SHA_ABC), (2, "abc", SHA_ABC), (3, "de", SHA_DE)] {
            self.part(&id, n, data, sha).await.data();
        }
        assert_eq!(self.complete(&id).await.data()["state"], "received");
        id
    }

    fn used(&self, site: &str) -> u64 {
        self.mock.used("acc-good", site).unwrap()
    }
}

fn bearer(key: &str) -> String {
    format!("Bearer {key}")
}

fn uuid(n: u8) -> String {
    format!("0f8fad5b-d9cb-469f-a165-7086772895{n:02x}")
}

/// Anmeldung für den Crawl `crawl` in der Fassung `content`.
fn request(crawl: u8, content: char) -> Value {
    json!({
        "encoding": "zstd", "unpacked_bytes": 100, "size_bytes": 8,
        "sha256": SHA_FILE, "content_sha256": content.to_string().repeat(64), "scope": "evnxt",
        "manifest": {
            "format": "ospider", "read_api_version": 1, "schema_version": 9, "app_version": "1.2.0",
            "crawl_id": format!("01938f5e-7a10-7cc3-98c4-dc0c0c0739{crawl:02x}"),
            "start_url": "https://example.org/", "final_url": "https://shop.example.org/",
            "started_at": "2026-12-22T08:00:00.000Z", "finished_at": "2026-12-22T08:10:00.000Z",
            "url_count": 12, "state": "Completed"
        }
    })
}

// spec: CLOUD-001, CLOUD-003
// acceptance: independent
#[tokio::test]
async fn f1_has_the_agreed_shape_for_every_account() {
    let m = Mock::start().await;
    let a = m.get(KEY_GOOD, "account").await;
    let d = a.data();
    assert_eq!(a.status, 200);
    assert!(d["account"]["id"].is_u64() && d["account"]["name"].is_string());
    assert_eq!(d["scopes"], json!(["crawl:read", "crawl:write"]));
    for f in ["max_bytes", "max_unpacked_bytes", "part_bytes"] {
        assert!(d["uploads"][f].is_u64(), "{f}");
    }
    for top in ["quota", "package", "plan"] {
        assert!(
            d.get(top).is_none(),
            "Kontingent und Paket hängen an der Website"
        );
    }
    let sites = d["websites"].as_array().unwrap();
    assert!(!sites.is_empty());
    for w in sites {
        assert!(w["id"].is_u64() && w["name"].is_string() && w["domain"].is_string());
        assert!(w["uploads_allowed"].is_boolean());
        assert_eq!(w["quota"]["unit"], "uploads_per_month");
        assert!(
            w["quota"]["used"].is_u64()
                && w["quota"]["limit"].is_u64()
                && w["quota"]["renews_at"].is_string()
        );
    }
    assert!(sites.iter().any(|w| w["uploads_allowed"] == false));
    // `readonly`: F1 ist für jeden gültigen Schlüssel erlaubt.
    assert_eq!(
        m.get(KEY_READONLY, "account").await.data()["scopes"],
        json!(["crawl:read"])
    );
    assert_ne!(
        m.get(KEY_OTHER, "account").await.data()["account"]["id"],
        d["account"]["id"]
    );
    let klein = m.get(KEY_KLEIN, "account").await;
    let q = &klein.data()["websites"][0]["quota"];
    assert!(
        q["used"].as_u64() < q["limit"].as_u64()
            && q["used"].as_u64().unwrap() * 10 >= q["limit"].as_u64().unwrap() * 8,
        "fast verbraucht: {q}"
    );
    assert!(
        m.get(KEY_OHNE_ANGABE, "account").await.data()["websites"][0]
            .get("quota")
            .is_none()
    );
    let w = m.get(KEY_OHNE_ERNEUERUNG, "account").await;
    let q = &w.data()["websites"][0]["quota"];
    assert!(q["used"].is_u64() && q.get("renews_at").is_none());
    m.get(KEY_BAD, "account")
        .await
        .error(401, "unauthenticated");
    m.send("GET", "account", &[], b"")
        .await
        .error(401, "unauthenticated");
}

// spec: INTEG-019
// acceptance: independent
#[tokio::test]
async fn the_four_required_scenarios_answer_per_header() {
    let m = Mock::start().await;
    let auth = bearer(KEY_GOOD);
    let ask = |scenario: &'static str| {
        let (m, auth) = (&m, &auth);
        async move {
            m.send(
                "GET",
                "account",
                &[("Authorization", auth), ("X-Scenario", scenario)],
                b"",
            )
            .await
        }
    };
    assert_eq!(ask("ok").await.status, 200);
    assert_eq!(ask("empty").await.data()["websites"], json!([]));
    assert!((400..429).contains(&ask("error").await.status));
    let t = ask("throttle").await;
    t.error(429, "rate_limit_exceeded");
    assert_eq!(t.header("retry-after"), Some("2"));
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn announcing_is_idempotent_and_checks_its_input() {
    let m = Mock::start().await;
    let r = request(1, 'c');
    let a = m.announce(SITE_EXAMPLE, &uuid(1), &r).await;
    assert_eq!(a.status, 201);
    let d = a.data().clone();
    assert_eq!(
        (&d["state"], &d["part_bytes"], &d["parts"], &d["next_part"]),
        (&json!("announced"), &json!(3), &json!(3), &json!(1))
    );
    assert_eq!(d["confirmed_parts"], json!([]));
    assert_eq!(
        d["website_id"].as_u64(),
        Some(SITE_EXAMPLE.parse::<u64>().unwrap())
    );
    assert!(d["expires_at"].is_string());
    let again = m.announce(SITE_EXAMPLE, &uuid(1), &r).await;
    assert_eq!((again.status, again.data()), (201, &d));
    m.announce(SITE_EXAMPLE, &uuid(1), &request(1, 'd'))
        .await
        .error(409, "idempotency_mismatch");
    m.announce(SITE_EXAMPLE, "keine-uuid", &r)
        .await
        .error(422, "validation_failed");
    m.announce("gibt-es-nicht", &uuid(2), &r)
        .await
        .error(404, "not_found");
    m.announce(SITE_LOCKED, &uuid(2), &r)
        .await
        .error(403, "not_available");
    // Alle Felder aus F2 sind nötig.
    for field in [
        "encoding",
        "unpacked_bytes",
        "size_bytes",
        "sha256",
        "content_sha256",
        "scope",
    ] {
        let mut r = request(2, 'e');
        r.as_object_mut().unwrap().remove(field);
        m.announce(SITE_EXAMPLE, &uuid(3), &r)
            .await
            .error(422, "validation_failed");
    }
    let mut r = request(2, 'e');
    r["size_bytes"] = json!(1_001);
    let a = m.announce(SITE_EXAMPLE, &uuid(3), &r).await;
    assert_eq!(a.error(413, "too_large")["max_bytes"], 1_000);
    for (field, value, code) in [
        ("state", json!("Paused"), "crawl_not_finished"),
        ("format", json!("fremd"), "unsupported_file"),
        ("read_api_version", json!(2), "unsupported_file"),
    ] {
        let mut r = request(2, 'e');
        r["manifest"][field] = value;
        m.announce(SITE_EXAMPLE, &uuid(3), &r)
            .await
            .error(422, code);
    }
    let mut r = request(2, 'e');
    r["manifest"]["start_url"] = json!("https://fremd.test/");
    r["manifest"]["final_url"] = Value::Null;
    m.announce(SITE_EXAMPLE, &uuid(3), &r)
        .await
        .error(422, "domain_mismatch");
    let f = m
        .send(
            "POST",
            &format!("websites/{SITE_EXAMPLE}/crawl-uploads"),
            &[
                ("Authorization", &bearer(KEY_READONLY)),
                ("Idempotency-Key", &uuid(4)),
            ],
            request(2, 'e').to_string().as_bytes(),
        )
        .await;
    assert_eq!(
        f.error(403, "insufficient_scope")["required_scope"],
        "crawl:write"
    );
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn parts_come_in_any_order_and_are_checked() {
    let m = Mock::start().await;
    let a = m.announce(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    let id = a.data()["upload_id"].as_str().unwrap().to_string();
    m.part(&id, 1, "abc", SHA_DE)
        .await
        .error(422, "part_checksum_mismatch");
    let e = m.part(&id, 1, "de", SHA_DE).await;
    let fields = e.error(422, "validation_failed");
    assert_eq!(
        (&fields["part"], &fields["expected_bytes"]),
        (&json!("size"), &json!(3))
    );
    for n in [0, 4] {
        let e = m.part(&id, n, "abc", SHA_ABC).await;
        assert_eq!(e.error(422, "validation_failed"), &json!({"part": "range"}));
    }
    let d = m.part(&id, 3, "de", SHA_DE).await;
    assert_eq!(d.data()["confirmed_parts"], json!([3]));
    assert_eq!(d.data()["next_part"], 1);
    let before = d.data().clone();
    assert_eq!(m.part(&id, 3, "de", SHA_DE).await.data(), &before);
    m.complete(&id).await.error(409, "parts_missing");
    m.part(&id, 1, "abc", SHA_ABC).await.data();
    m.part(&id, 2, "abc", SHA_ABC).await.data();
    assert_eq!(m.used(SITE_EXAMPLE), 3, "die Anmeldung zählt nicht");
    let done = m.complete(&id).await;
    assert_eq!(done.data()["state"], "received");
    assert_eq!(m.used(SITE_EXAMPLE), 4);
    // Wiederholbar, ohne erneut zu zählen.
    assert_eq!(m.complete(&id).await.data(), done.data());
    assert_eq!(m.used(SITE_EXAMPLE), 4);
    assert_eq!(m.mock.upload(&id).unwrap().file(), b"abcabcde");
    m.act("DELETE", &format!("crawl-uploads/{id}"))
        .await
        .error(409, "already_completed");
    let e = m.part(&id, 1, "abc", SHA_ABC).await;
    assert_eq!(e.error(409, "invalid_state")["state"], "received");
    m.mock.set_state(&id, "ready");
    let s = m.act("GET", &format!("crawl-uploads/{id}")).await;
    assert!(s.data()["report_url"]
        .as_str()
        .unwrap()
        .starts_with("https://"));
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn aborting_is_repeatable_and_unknown_uploads_are_404() {
    let m = Mock::start().await;
    let a = m.announce(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    let path = format!("crawl-uploads/{}", a.data()["upload_id"].as_str().unwrap());
    for _ in 0..2 {
        assert_eq!(m.act("DELETE", &path).await.data()["state"], "aborted");
    }
    assert_eq!(m.used(SITE_EXAMPLE), 3);
    // Uploads eines anderen Kontos sind unbekannt.
    m.get(KEY_OTHER, &path).await.error(404, "not_found");
    m.act("GET", "crawl-uploads/gibt-es-nicht")
        .await
        .error(404, "not_found");
    m.mock.set_scenario(Scenario::ServiceOff);
    m.get(KEY_GOOD, "account").await.error(404, "not_found");
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn a_wrong_file_checksum_fails_the_completion_without_counting() {
    let m = Mock::start().await;
    let mut r = request(1, 'c');
    r["sha256"] = json!(SHA_ABC);
    let a = m.announce(SITE_EXAMPLE, &uuid(1), &r).await;
    let id = a.data()["upload_id"].as_str().unwrap().to_string();
    for (n, data, sha) in [(1, "abc", SHA_ABC), (2, "abc", SHA_ABC), (3, "de", SHA_DE)] {
        m.part(&id, n, data, sha).await.data();
    }
    m.complete(&id).await.error(422, "checksum_mismatch");
    assert_eq!(m.used(SITE_EXAMPLE), 3);
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn at_most_three_announcements_per_website_are_open() {
    let m = Mock::start().await;
    for n in 1..=3 {
        let content = char::from(b'a' + n);
        m.announce(SITE_EXAMPLE, &uuid(n), &request(n, content))
            .await
            .data();
    }
    let a = m.announce(SITE_EXAMPLE, &uuid(4), &request(4, 'f')).await;
    a.error(429, "rate_limit_exceeded");
    assert!(a.header("retry-after").is_some());
    m.announce(SITE_SHOP, &uuid(5), &request(4, 'f'))
        .await
        .data();
}

// spec: CLOUD-014
// acceptance: independent
#[tokio::test]
async fn unchanged_content_points_to_the_existing_upload() {
    let m = Mock::start().await;
    let id = m.whole(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    m.mock.set_state(&id, "ready");
    let a = m.announce(SITE_EXAMPLE, &uuid(2), &request(1, 'c')).await;
    assert_eq!(a.error(409, "already_exists")["upload_id"], json!(id));
    assert_eq!(m.used(SITE_EXAMPLE), 4);
}

// spec: CLOUD-014
// acceptance: independent
#[tokio::test]
async fn already_exists_names_state_and_report() {
    // F7: `upload_id`, `state`, `report_url` (`null`, solange der vorhandene Upload nicht `ready` ist).
    let m = Mock::start().await;
    let id = m.whole(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    let a = m.announce(SITE_EXAMPLE, &uuid(2), &request(1, 'c')).await;
    let fields = a.error(409, "already_exists");
    assert_eq!(fields["state"], "received");
    assert_eq!(fields.get("report_url"), Some(&Value::Null));
    m.mock.set_state(&id, "ready");
    let a = m.announce(SITE_EXAMPLE, &uuid(3), &request(1, 'c')).await;
    let fields = a.error(409, "already_exists");
    assert_eq!(fields["state"], "ready");
    assert!(fields["report_url"]
        .as_str()
        .is_some_and(|u| u.starts_with("https://")));
}

// spec: CLOUD-014
// acceptance: independent
#[tokio::test]
async fn the_same_crawl_is_recognised_by_id_start_url_and_start_second() {
    let m = Mock::start().await;
    let first = m.whole(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    m.mock.set_state(&first, "ready");
    // Derselbe Zeitpunkt auf die Sekunde, andere Schreibweise.
    let mut same = request(1, 'd');
    same["manifest"]["started_at"] = json!("2026-12-22T09:00:00.450+01:00");
    let id = m.whole(SITE_EXAMPLE, &uuid(2), &same).await;
    m.mock.set_state(&id, "ready");
    assert_eq!(m.used(SITE_EXAMPLE), 4, "derselbe Crawl");
    // Andere Start-URL oder anderer Beginn: neuer Upload.
    let mut other = request(1, 'e');
    other["manifest"]["start_url"] = json!("https://example.org/anders");
    m.whole(SITE_EXAMPLE, &uuid(3), &other).await;
    assert_eq!(m.used(SITE_EXAMPLE), 5);
    let mut other = request(1, 'f');
    other["manifest"]["started_at"] = json!("2026-12-22T08:00:01.000Z");
    m.whole(SITE_EXAMPLE, &uuid(4), &other).await;
    assert_eq!(m.used(SITE_EXAMPLE), 6);
}

// spec: CLOUD-014
// acceptance: independent
#[tokio::test]
async fn a_crawl_whose_report_was_deleted_is_accepted_again_without_counting() {
    let m = Mock::start().await;
    let first = m.whole(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    m.mock.set_state(&first, "ready");
    m.mock.remove_upload(&first);
    let again = m.whole(SITE_EXAMPLE, &uuid(2), &request(1, 'c')).await;
    assert_ne!(first, again);
    assert_eq!(m.used(SITE_EXAMPLE), 4);
}

// spec: CLOUD-014
// acceptance: independent
#[tokio::test]
async fn a_new_version_of_an_evaluated_crawl_replaces_it_without_counting() {
    let m = Mock::start().await;
    let old = m.whole(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    m.mock.set_state(&old, "ready");
    m.mock.edit_account("acc-good", |a| {
        for w in &mut a.websites {
            let q = w.quota.as_mut().unwrap();
            q.limit = q.used.max(4);
        }
    });
    // Kontingent verbraucht: neuer Crawl abgelehnt, neue Fassung angenommen.
    let e = m.announce(SITE_EXAMPLE, &uuid(2), &request(2, 'd')).await;
    assert!(e.error(402, "quota_exhausted")["renews_at"].is_string());
    let new = m.whole(SITE_EXAMPLE, &uuid(3), &request(1, 'e')).await;
    assert_eq!(m.used(SITE_EXAMPLE), 4);
    let state = |id: String| {
        let m = &m;
        async move { m.act("GET", &format!("crawl-uploads/{id}")).await }
    };
    assert_eq!(state(old.clone()).await.data()["state"], "ready");
    m.mock
        .set_failed(&new, "processing_failed", "Auswertung gescheitert");
    let failed = state(new).await;
    assert_eq!(failed.data()["reason"], "processing_failed");
    assert_eq!(failed.data()["message"], "Auswertung gescheitert");
    assert_eq!(
        state(old.clone()).await.data()["state"],
        "ready",
        "vorige bleibt stehen"
    );
    assert_eq!(m.used(SITE_EXAMPLE), 4);
    let third = m.whole(SITE_EXAMPLE, &uuid(4), &request(1, 'f')).await;
    m.mock.set_state(&third, "ready");
    state(old).await.error(404, "not_found");
    assert_eq!(m.used(SITE_EXAMPLE), 4);
}

// spec: CLOUD-014
// acceptance: independent
#[tokio::test]
async fn a_new_version_does_not_count_while_the_previous_is_still_processed() {
    // Zählung im Einzelnen: „das gilt auch, wenn die vorige Fassung noch verarbeitet wird“.
    let m = Mock::start().await;
    let first = m.whole(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    m.mock.set_state(&first, "processing");
    assert_eq!(m.used(SITE_EXAMPLE), 4);
    let second = m.whole(SITE_EXAMPLE, &uuid(2), &request(1, 'd')).await;
    assert_eq!(m.used(SITE_EXAMPLE), 4, "derselbe Crawl zählt nie doppelt");
    // Eine Fassung bleibt abgeschlossen: weiter einmal gezählt. Scheitern alle, kommt das Kontingent zurück.
    m.mock.set_failed(&first, "processing_failed", "x");
    assert_eq!(m.used(SITE_EXAMPLE), 4);
    m.mock.set_failed(&second, "processing_failed", "x");
    assert_eq!(m.used(SITE_EXAMPLE), 3);
}

// spec: CLOUD-014
// acceptance: independent
#[tokio::test]
async fn the_same_crawl_counts_at_each_website_and_a_failed_one_is_returned() {
    let m = Mock::start().await;
    let a = m.whole(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    m.whole(SITE_SHOP, &uuid(2), &request(1, 'c')).await;
    assert_eq!((m.used(SITE_EXAMPLE), m.used(SITE_SHOP)), (4, 4));
    m.mock.set_failed(&a, "no_pages", "Keine Seiten");
    assert_eq!((m.used(SITE_EXAMPLE), m.used(SITE_SHOP)), (3, 4));
    // Ein anderer Crawl derselben Website zählt immer.
    m.whole(SITE_SHOP, &uuid(3), &request(2, 'd')).await;
    assert_eq!(m.used(SITE_SHOP), 5);
}

// spec: CLOUD-014
// acceptance: independent
#[tokio::test]
async fn an_exhausted_quota_does_not_stop_a_counted_crawl_that_is_still_processed() {
    // F2: „auch bei verbrauchtem Kontingent angenommen, sofern der Crawl für diese Website schon gezählt ist“.
    let m = Mock::start().await;
    let first = m.whole(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    m.mock.set_state(&first, "processing");
    m.mock.edit_account("acc-good", |a| {
        for w in &mut a.websites {
            w.quota.as_mut().unwrap().limit = 4;
        }
    });
    m.announce(SITE_EXAMPLE, &uuid(2), &request(2, 'd'))
        .await
        .error(402, "quota_exhausted");
    m.whole(SITE_EXAMPLE, &uuid(3), &request(1, 'e')).await;
    assert_eq!(m.used(SITE_EXAMPLE), 4);
}

// ---------------------------------------------------------------------------------------------------------------
// Echte Antworten des Dienstes als Vorlage

fn template(name: &str) -> (u16, Value) {
    let all: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/evnxt/antworten.json")).unwrap();
    let t = all
        .iter()
        .find(|t| t["name"] == name)
        .unwrap_or_else(|| panic!("Vorlage {name}"));
    (
        t["status"].as_u64().unwrap() as u16,
        serde_json::from_str(t["raw"].as_str().unwrap()).unwrap(),
    )
}

/// Abweichungen in Feldern und JSON-Typen; zusätzliche Felder des Mocks sind erlaubt (unbekannte ignoriert die App).
fn deviations(path: &str, real: &Value, mock: &Value, out: &mut Vec<String>) {
    let kind = |v: &Value| match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "Zahl",
        Value::String(_) => "Text",
        Value::Array(_) => "Liste",
        Value::Object(_) => "Objekt",
    };
    if kind(real) != kind(mock) {
        out.push(format!("{path}: Dienst {}, Mock {mock}", kind(real)));
        return;
    }
    match (real, mock) {
        (Value::Object(r), Value::Object(m)) => {
            for (k, v) in r {
                match m.get(k) {
                    Some(m) => deviations(&format!("{path}.{k}"), v, m, out),
                    None => out.push(format!("{path}.{k}: fehlt im Mock")),
                }
            }
        }
        (Value::Array(r), Value::Array(m)) => match (r.first(), m.first()) {
            (Some(r), Some(m)) => deviations(&format!("{path}[]"), r, m, out),
            (None, Some(_)) | (Some(_), None) => {
                out.push(format!("{path}: Dienst {real:?}, Mock {mock}"))
            }
            (None, None) => {}
        },
        _ => {}
    }
}

fn compare(name: &str, a: &Answer, out: &mut Vec<String>) {
    let (status, body) = template(name);
    if a.status != status {
        out.push(format!("{name}: Status {} statt {status}", a.status));
    }
    deviations(name, &body, &a.body, out);
    let code = |v: &Value| v["error"]["code"].clone();
    if code(&body) != code(&a.body) {
        out.push(format!("{name}: Code {}", code(&a.body)));
    }
}

// spec: CLOUD-012, CLOUD-013
// acceptance: independent
#[tokio::test]
async fn success_answers_have_the_form_of_the_real_service() {
    let m = Mock::start().await;
    let mut out = Vec::new();
    compare("f1_account", &m.get(KEY_GOOD, "account").await, &mut out);
    // Zwei Teile wie in der Vorlage.
    m.mock.set_limits(1_000, 4);
    let a = m.announce(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    compare("f2_announced", &a, &mut out);
    let id = a.data()["upload_id"].as_str().unwrap().to_string();
    let path = format!("crawl-uploads/{id}");
    compare("f3_part", &m.part(&id, 1, "abca", SHA_ABCA).await, &mut out);
    m.part(&id, 2, "bcde", SHA_BCDE).await.data();
    compare("f4_all_parts", &m.act("GET", &path).await, &mut out);
    compare("f5_received", &m.complete(&id).await, &mut out);
    m.mock.set_state(&id, "processing");
    compare("f4_processing", &m.act("GET", &path).await, &mut out);
    m.mock.set_state(&id, "ready");
    compare("f4_ready", &m.act("GET", &path).await, &mut out);
    m.mock.set_failed(&id, "source_not_stored", "x");
    compare("f4_failed", &m.act("GET", &path).await, &mut out);
    let a = m.announce(SITE_EXAMPLE, &uuid(2), &request(2, 'd')).await;
    let path = format!("crawl-uploads/{}", a.data()["upload_id"].as_str().unwrap());
    compare("f6_aborted", &m.act("DELETE", &path).await, &mut out);
    assert!(
        out.is_empty(),
        "Mock weicht vom Dienst ab:\n{}",
        out.join("\n")
    );
}

// spec: CLOUD-012, CLOUD-014
// acceptance: independent
#[tokio::test]
async fn error_answers_have_the_form_of_the_real_service() {
    let m = Mock::start().await;
    let mut out = Vec::new();
    compare(
        "unauthenticated",
        &m.get(KEY_BAD, "account").await,
        &mut out,
    );
    compare(
        "f2_not_found",
        &m.announce("99", &uuid(1), &request(1, 'c')).await,
        &mut out,
    );
    let mut bad = request(1, 'c');
    bad["size_bytes"] = json!("viel");
    bad["sha256"] = json!("kurz");
    compare(
        "f2_validation_failed",
        &m.announce(SITE_EXAMPLE, &uuid(1), &bad).await,
        &mut out,
    );
    let a = m.announce(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    let id = a.data()["upload_id"].as_str().unwrap().to_string();
    compare(
        "f3_validation_failed_size",
        &m.part(&id, 1, "de", SHA_DE).await,
        &mut out,
    );
    compare(
        "f3_validation_failed_range",
        &m.part(&id, 9, "abc", SHA_ABC).await,
        &mut out,
    );
    compare(
        "f3_part_checksum_mismatch",
        &m.part(&id, 1, "abc", SHA_DE).await,
        &mut out,
    );
    m.part(&id, 1, "abc", SHA_ABC).await.data();
    compare("f5_parts_missing", &m.complete(&id).await, &mut out);
    m.part(&id, 2, "abc", SHA_ABC).await.data();
    m.part(&id, 3, "de", SHA_DE).await.data();
    m.complete(&id).await.data();
    compare(
        "f2_already_exists_received",
        &m.announce(SITE_EXAMPLE, &uuid(2), &request(1, 'c')).await,
        &mut out,
    );
    m.mock.set_state(&id, "ready");
    compare(
        "f2_already_exists_ready",
        &m.announce(SITE_EXAMPLE, &uuid(3), &request(1, 'c')).await,
        &mut out,
    );
    compare(
        "f6_already_completed",
        &m.act("DELETE", &format!("crawl-uploads/{id}")).await,
        &mut out,
    );
    m.mock.set_scenario(Scenario::QuotaExhausted);
    compare(
        "f2_quota_exhausted",
        &m.announce(SITE_EXAMPLE, &uuid(4), &request(2, 'd')).await,
        &mut out,
    );
    assert!(
        out.is_empty(),
        "Mock weicht vom Dienst ab:\n{}",
        out.join("\n")
    );
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test]
async fn upload_ids_are_uuids_as_text() {
    let m = Mock::start().await;
    let a = m.announce(SITE_EXAMPLE, &uuid(1), &request(1, 'c')).await;
    let id = a.data()["upload_id"].as_str().unwrap();
    let groups: Vec<usize> = id.split('-').map(str::len).collect();
    assert_eq!(groups, [8, 4, 4, 4, 12], "{id}");
    assert!(id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
}

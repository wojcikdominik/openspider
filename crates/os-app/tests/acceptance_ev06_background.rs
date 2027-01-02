//! Unabhängige Abnahme EV-06, App-Kern: Senden im Hintergrund, Neustart, Verwerfen, Kontowechsel, zwei Websites, Verlauf
//! (12-evnxt.md CLOUD-001, CLOUD-012, CLOUD-013, CLOUD-014, CLOUD-017), gegen den evnxt-Mock und eine Fixture-Site.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_ev06_support;

use std::time::Duration;

use acceptance_ev06_support::*;
use os_testsite::mocks::evnxt::*;
use serde_json::{json, Value};

/// Nummern aller übertragenen Teile ab Anfrage `from`.
fn parts_since(service: &Service, from: usize) -> Vec<u32> {
    service.mock.requests()[from..]
        .iter()
        .filter_map(|r| r.part)
        .collect()
}

fn send(r: &Ready) -> Value {
    Ui::send_args(&r.crawl, ACCOUNT_GOOD, SITE_EXAMPLE)
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_app_stays_usable_while_a_crawl_is_sent() {
    let r = ready().await;
    r.service.mock.set_limits(2_000_000_000, 2_048);
    r.service
        .mock
        .set_slow_part(128, Duration::from_millis(200));
    r.service.mock.set_scenario(Scenario::SlowPart);
    let started = r.ui.call("evnxt.send", send(&r)).await;
    assert_eq!(started["state"], "running", "der Befehl wartet nicht");
    let s =
        r.ui.send_until(&r.crawl, "Übertragung", |s| s["phase"] == "transfer")
            .await;
    assert!(
        s["totalBytes"].as_u64().unwrap() > 0,
        "Fortschritt in Bytes: {s}"
    );
    // Verwaltung, Konfiguration und ein ganzer Crawl gehen währenddessen.
    r.ui.call("crawls.list", json!({"show": "all"})).await;
    r.ui.call("config.get", Value::Null).await;
    let (second, _) = r.ui.crawl(spider(START)).await;
    assert_ne!(second, r.crawl);
    let s = r.ui.sends().await;
    assert_eq!(s[0]["state"], "running", "gesendet wird immer noch: {s:?}");
    r.service.mock.set_scenario(Scenario::Ok);
    assert_eq!(r.ui.send_ended(&r.crawl).await["state"], "sent");
    // Fortschritt und Ende stehen auch in den Ereignissen des Fensters.
    until("Ereignis zum Ende", || {
        r.ui.app.flush_tick();
        r.ui.events.text().contains("\"state\":\"sent\"")
    })
    .await;
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_crawl_is_not_sent_twice_at_once() {
    let r = ready().await;
    half_sent(&r).await;
    let e = r.ui.try_call("evnxt.send", send(&r)).await.unwrap_err();
    assert_eq!(code(&e), "already_sending");
    assert_eq!(r.service.count(Endpoint::Announce), 1);
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quitting_midway_offers_to_continue_and_sends_only_what_is_missing() {
    let mut r = ready().await;
    let confirmed = half_sent(&r).await;
    let time = r.ui.time.clone();
    r.ui.quit().await;
    assert_eq!(
        r.service.count(Endpoint::Abort),
        0,
        "Beenden bricht nicht ab"
    );
    assert!(!r.home.packages().is_empty(), "die Kopie bleibt");

    r.service.mock.set_scenario(Scenario::Ok);
    r.ui = r.home.start_at(&r.service, time);
    r.ui.settled().await;
    let u = r.ui.upload_until(&r.crawl, SITE_EXAMPLE, "halted").await;
    assert_eq!(
        (&u["canResume"], &u["canDiscard"]),
        (&json!(true), &json!(true))
    );
    let before = r.service.mock.requests().len();
    r.ui.time.advance(Duration::from_secs(120)).await;
    assert!(
        parts_since(&r.service, before).is_empty(),
        "ohne Klick geht nichts weiter"
    );

    let before = r.service.mock.requests().len();
    r.ui.call(
        "evnxt.resume",
        json!({"crawlId": r.crawl, "websiteId": SITE_EXAMPLE}),
    )
    .await;
    let s = r.ui.send_ended(&r.crawl).await;
    assert_eq!(s["state"], "sent", "{s}");
    let sent = parts_since(&r.service, before);
    assert!(!sent.is_empty());
    assert!(
        sent.iter().all(|p| !confirmed.contains(p)),
        "bestätigt {confirmed:?}, danach gesendet {sent:?}"
    );
    let first = r.service.mock.requests()[before..]
        .iter()
        .find(|q| q.upload_id.is_some())
        .unwrap()
        .endpoint;
    assert_eq!(first, Endpoint::Status, "erst der Stand, dann die Teile");
    let uploads = r.service.mock.uploads();
    assert_eq!(uploads.len(), 1);
    assert_eq!(
        uploads[0].request["sha256"],
        sha256_hex([uploads[0].file().as_slice()])
    );
    assert_eq!(r.service.mock.used(ACCOUNT_GOOD, SITE_EXAMPLE), Some(4));
    until("Kopie entfernt", || r.home.packages().is_empty()).await;
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_changed_local_copy_is_built_again_instead_of_continued() {
    let mut r = ready().await;
    half_sent(&r).await;
    r.ui.quit().await;
    let copies = r.home.packages();
    assert!(!copies.is_empty());
    for p in &copies {
        let mut bytes = std::fs::read(p).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0xff;
        std::fs::write(p, bytes).unwrap();
    }
    r.service.mock.set_scenario(Scenario::Ok);
    r.ui = r.home.start(&r.service);
    r.ui.settled().await;
    r.ui.upload_until(&r.crawl, SITE_EXAMPLE, "halted").await;
    r.ui.call(
        "evnxt.resume",
        json!({"crawlId": r.crawl, "websiteId": SITE_EXAMPLE}),
    )
    .await;
    let s = r.ui.send_ended(&r.crawl).await;
    assert_eq!(s["state"], "sent", "{s}");
    let done: Vec<_> = r
        .service
        .mock
        .uploads()
        .into_iter()
        .filter(|u| u.state == "received")
        .collect();
    assert_eq!(done.len(), 1);
    assert_eq!(
        done[0].request["sha256"],
        sha256_hex([done[0].file().as_slice()])
    );
    assert_eq!(r.service.mock.used(ACCOUNT_GOOD, SITE_EXAMPLE), Some(4));
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn discarding_after_a_restart_removes_the_copy_and_keeps_the_crawl() {
    let mut r = ready().await;
    half_sent(&r).await;
    let time = r.ui.time.clone();
    r.ui.quit().await;
    r.service.mock.set_scenario(Scenario::Ok);
    r.ui = r.home.start_at(&r.service, time);
    r.ui.settled().await;
    r.ui.upload_until(&r.crawl, SITE_EXAMPLE, "halted").await;
    let answer =
        r.ui.call(
            "evnxt.discard",
            json!({"crawlId": r.crawl, "websiteId": SITE_EXAMPLE}),
        )
        .await;
    assert_eq!(answer["alreadyTransferred"], false);
    until("Kopie entfernt", || r.home.packages().is_empty()).await;
    until("Abbruch gemeldet", || r.service.count(Endpoint::Abort) == 1).await;
    assert_eq!(r.service.mock.uploads()[0].state, "aborted");
    assert_eq!(r.service.mock.used(ACCOUNT_GOOD, SITE_EXAMPLE), Some(3));
    assert!(r.file.is_file(), "der Crawl bleibt");
    for u in r.ui.uploads(&r.crawl).await {
        assert_eq!(u["canResume"], false, "{u}");
        assert!(u["pending"].is_null(), "{u}");
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelling_while_sending_cleans_up_and_counts_nothing() {
    let r = ready().await;
    half_sent(&r).await;
    r.service.mock.set_scenario(Scenario::Ok);
    r.ui.call("evnxt.cancel", json!({"crawlId": r.crawl})).await;
    let s = r.ui.send_ended(&r.crawl).await;
    assert_eq!(s["state"], "cancelled", "{s}");
    until("Kopie entfernt", || r.home.packages().is_empty()).await;
    assert!(r
        .service
        .mock
        .uploads()
        .iter()
        .all(|u| u.state != "received"));
    assert_eq!(r.service.mock.used(ACCOUNT_GOOD, SITE_EXAMPLE), Some(3));
}

// spec: CLOUD-001
// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn disconnecting_aborts_a_running_upload_and_hides_everything() {
    let r = ready().await;
    half_sent(&r).await;
    r.service.mock.set_scenario(Scenario::Ok);
    r.ui.call("evnxt.disconnect", Value::Null).await;
    until("Kopie entfernt", || r.home.packages().is_empty()).await;
    assert!(r
        .service
        .mock
        .uploads()
        .iter()
        .all(|u| u.state != "received"));
    let s = r.ui.call("evnxt.status", Value::Null).await;
    assert_eq!(s["state"], "disconnected");
    assert!(s["account"].is_null());
    let before = r.service.mock.requests().len();
    r.ui.time.advance(Duration::from_secs(600)).await;
    assert_eq!(r.service.mock.requests().len(), before, "danach 0 Anfragen");
}

// spec: CLOUD-017
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn withdrawing_consent_stops_a_running_upload_at_once() {
    let r = ready().await;
    half_sent(&r).await;
    r.service.mock.set_scenario(Scenario::Ok);
    let bytes = r.service.mock.crawl_bytes();
    r.ui.call("evnxt.consentWithdraw", Value::Null).await;
    let s = r.ui.send_ended(&r.crawl).await;
    assert_ne!(s["state"], "sent", "{s}");
    r.ui.time.advance(Duration::from_secs(300)).await;
    assert_eq!(r.service.mock.crawl_bytes(), bytes, "kein weiteres Byte");
    until("Kopie entfernt", || r.home.packages().is_empty()).await;
    assert!(r
        .service
        .mock
        .uploads()
        .iter()
        .all(|u| u.state != "received"));
}

// spec: CLOUD-001
// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_account_never_hears_about_the_upload_of_the_first() {
    let mut r = ready().await;
    half_sent(&r).await;
    let time = r.ui.time.clone();
    r.ui.quit().await;
    r.service.mock.set_scenario(Scenario::Ok);
    r.ui = r.home.start_at(&r.service, time);
    r.ui.settled().await;
    r.ui.connect(KEY_OTHER).await;
    r.ui.agree().await;
    let own = r.service.mock.uploads()[0].id.clone();
    let u = r.ui.uploads(&r.crawl).await;
    let u = u.iter().find(|u| u["websiteId"] == SITE_EXAMPLE).unwrap();
    assert_eq!(u["ownAccount"], false);
    assert_eq!(u["canResume"], false, "{u}");
    assert_eq!(u["canDiscard"], true, "{u}");
    let answer =
        r.ui.try_call(
            "evnxt.resume",
            json!({"crawlId": r.crawl, "websiteId": SITE_EXAMPLE}),
        )
        .await;
    assert_eq!(code(&answer.unwrap_err()), "other_account");
    r.ui.time.advance(Duration::from_secs(600)).await;
    r.ui.call(
        "evnxt.discard",
        json!({"crawlId": r.crawl, "websiteId": SITE_EXAMPLE}),
    )
    .await;
    r.ui.time.advance(Duration::from_secs(600)).await;
    let foreign = r
        .service
        .mock
        .requests()
        .into_iter()
        .filter(|q| q.account.as_deref() == Some(ACCOUNT_OTHER))
        .filter(|q| q.upload_id.as_deref() == Some(own.as_str()) || q.path.contains(&own))
        .count();
    assert_eq!(foreign, 0);
    until("Kopie entfernt", || r.home.packages().is_empty()).await;
}

// spec: CLOUD-001
// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn changing_the_account_while_sending_never_continues_the_upload() {
    let r = ready().await;
    half_sent(&r).await;
    r.service.mock.set_scenario(Scenario::Ok);
    let bytes = r.service.mock.crawl_bytes();
    r.ui.connect(KEY_OTHER).await;
    r.ui.agree().await;
    r.ui.time.advance(Duration::from_secs(600)).await;
    let u = r.ui.uploads(&r.crawl).await;
    assert!(u.iter().all(|u| u["canResume"] == false), "{u:?}");
    assert_eq!(r.service.mock.crawl_bytes(), bytes, "kein weiteres Byte");
    assert!(r
        .service
        .mock
        .requests()
        .iter()
        .all(|q| q.account.as_deref() != Some(ACCOUNT_OTHER) || q.upload_id.is_none()));
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_revoked_key_halts_and_a_new_key_of_the_same_account_continues() {
    let r = ready().await;
    r.service.mock.set_limits(2_000_000_000, 1_024);
    r.service.mock.set_scenario(Scenario::RevokedMidway);
    r.ui.call("evnxt.send", send(&r)).await;
    let s =
        r.ui.send_until(&r.crawl, "angehalten", |s| s["halted"].is_object())
            .await;
    assert_eq!(s["halted"]["reason"], "keyInvalid", "{s}");
    assert!(s["halted"]["until"].is_null(), "keine weiteren Versuche");
    let before = r.service.mock.requests().len();
    r.ui.time.advance(Duration::from_secs(600)).await;
    let later = r.service.mock.requests()[before..]
        .iter()
        .filter(|q| q.upload_id.is_some())
        .count();
    assert_eq!(later, 0, "keine weiteren Versuche");
    let confirmed: Vec<u32> = r.service.mock.uploads()[0].parts.keys().copied().collect();

    let before = r.service.mock.requests().len();
    r.ui.connect(KEY_GOOD_NEW).await;
    let _ =
        r.ui.try_call(
            "evnxt.resume",
            json!({"crawlId": r.crawl, "websiteId": SITE_EXAMPLE}),
        )
        .await;
    let s =
        r.ui.send_until(&r.crawl, "übertragen", |s| s["state"] == "sent")
            .await;
    assert!(s["error"].is_null());
    assert!(parts_since(&r.service, before)
        .iter()
        .all(|p| !confirmed.contains(p)));
    assert_eq!(r.service.mock.uploads().len(), 1);
}

// spec: CLOUD-013
// spec: CLOUD-014
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_crawl_at_two_websites_has_two_entries_and_two_reports() {
    let r = ready_for("http://shop.example.org/").await;
    for site in [SITE_SHOP, SITE_EXAMPLE] {
        r.ui.call("evnxt.send", Ui::send_args(&r.crawl, ACCOUNT_GOOD, site))
            .await;
        let s =
            r.ui.send_until(&r.crawl, "übertragen", |s| {
                s["websiteId"] == site && s["state"] != "running"
            })
            .await;
        assert_eq!(s["state"], "sent", "{s}");
    }
    let all = r.ui.uploads(&r.crawl).await;
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(r.service.mock.used(ACCOUNT_GOOD, SITE_SHOP), Some(4));
    assert_eq!(r.service.mock.used(ACCOUNT_GOOD, SITE_EXAMPLE), Some(4));
    let id_of = |site: &str| {
        let all = r.service.mock.uploads();
        all.into_iter().find(|u| u.website == site).unwrap().id
    };
    // Nur der Eintrag der betroffenen Website ändert sich.
    r.service.mock.set_state(&id_of(SITE_SHOP), "ready");
    r.service
        .mock
        .set_report_url(&id_of(SITE_SHOP), "https://127.0.0.1/shop");
    r.service
        .mock
        .set_failed(&id_of(SITE_EXAMPLE), "no_pages", "no pages");
    let shop = r.ui.polled(&r.crawl, SITE_SHOP, "ready").await;
    let main = r.ui.polled(&r.crawl, SITE_EXAMPLE, "failed").await;
    assert_eq!(main["reason"], "no_pages");
    assert_eq!(shop["hasReport"], true);
    assert_eq!(main["hasReport"], false);
    // Unverändert an A noch einmal: nichts übertragen; B gilt als ungezählt und lässt sich neu senden.
    let bytes = r.service.mock.crawl_bytes();
    r.ui.call(
        "evnxt.send",
        Ui::send_args(&r.crawl, ACCOUNT_GOOD, SITE_SHOP),
    )
    .await;
    let s =
        r.ui.send_until(&r.crawl, "unverändert", |s| {
            s["websiteId"] == SITE_SHOP && s["state"] != "running"
        })
        .await;
    assert_eq!(s["state"], "alreadyThere", "{s}");
    assert_eq!(r.service.mock.crawl_bytes(), bytes);
    assert_eq!(r.service.mock.used(ACCOUNT_GOOD, SITE_SHOP), Some(4));
}

// spec: CLOUD-013
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_an_https_address_of_the_service_is_opened() {
    // Dienst ist im Test `127.0.0.1`. Je Adresse eine frische App: Ein Endzustand wird nicht noch einmal abgefragt.
    for (address, opens) in [
        ("https://127.0.0.1/bericht", true),
        ("https://boese.test/bericht", false),
        ("https://127.0.0.1.example.test/bericht", false),
        ("https://nutzer:wort@127.0.0.1/bericht", false),
        ("http://127.0.0.1/bericht", false),
        ("javascript:alert(1)", false),
    ] {
        let r = ready().await;
        r.ui.call("evnxt.send", send(&r)).await;
        assert_eq!(r.ui.send_ended(&r.crawl).await["state"], "sent");
        let id = r.service.mock.uploads()[0].id.clone();
        r.service.mock.set_state(&id, "ready");
        r.service.mock.set_report_url(&id, address);
        r.ui.polled(&r.crawl, SITE_EXAMPLE, "ready").await;
        let answer =
            r.ui.try_call(
                "evnxt.openReport",
                json!({"crawlId": r.crawl, "websiteId": SITE_EXAMPLE}),
            )
            .await;
        assert_eq!(answer.is_ok(), opens, "{address}: {answer:?}");
        let opened = r.ui.browser.opened();
        assert_eq!(opened.len(), usize::from(opens), "{address}: {opened:?}");
    }
}

// spec: CLOUD-013
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn processing_for_a_day_is_no_error_and_is_polled_at_most_every_30_seconds() {
    let r = ready().await;
    r.ui.call("evnxt.send", send(&r)).await;
    assert_eq!(r.ui.send_ended(&r.crawl).await["state"], "sent");
    let id = r.service.mock.uploads()[0].id.clone();
    r.service.mock.set_state(&id, "processing");
    let before = r.service.count(Endpoint::Status);
    for _ in 0..60 {
        r.ui.time.advance(Duration::from_secs(5)).await;
    }
    let polls = r.service.count(Endpoint::Status) - before;
    assert!((5..=11).contains(&polls), "{polls} Abfragen in 5 Minuten");
    for _ in 0..24 {
        r.ui.time.advance(Duration::from_secs(3600)).await;
    }
    let u =
        r.ui.upload_until(&r.crawl, SITE_EXAMPLE, "processing")
            .await;
    assert!(u["reason"].is_null() && u["pending"].is_null(), "{u}");
    // Wechsel ohne Neustart, danach Ruhe.
    r.service.mock.set_state(&id, "ready");
    r.ui.polled(&r.crawl, SITE_EXAMPLE, "ready").await;
    let before = r.service.count(Endpoint::Status);
    for _ in 0..5 {
        r.ui.time.advance(Duration::from_secs(60)).await;
    }
    assert_eq!(r.service.count(Endpoint::Status), before, "Endzustand");
}

// spec: CLOUD-013
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_history_survives_a_restart_and_goes_with_the_crawl() {
    let mut r = ready().await;
    r.ui.call("evnxt.send", send(&r)).await;
    assert_eq!(r.ui.send_ended(&r.crawl).await["state"], "sent");
    let time = r.ui.time.clone();
    r.ui.quit().await;
    let closed = r.service.mock.requests().len();
    time.advance(Duration::from_secs(600)).await;
    assert_eq!(r.service.mock.requests().len(), closed, "geschlossene App");

    r.ui = r.home.start_at(&r.service, time);
    r.ui.settled().await;
    r.ui.upload_until(&r.crawl, SITE_EXAMPLE, "transferred")
        .await;
    r.ui.operation("crawls.delete", json!({"ids": [r.crawl]}))
        .await;
    assert!(r.ui.uploads(&r.crawl).await.is_empty(), "Verlauf entfernt");
    assert_eq!(
        r.service.count(Endpoint::Abort),
        0,
        "der Upload bleibt in evnxt"
    );
    assert!(!r.service.mock.uploads()[0].removed);
}

// spec: CLOUD-013
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_upload_removed_by_the_service_is_no_error() {
    let r = ready().await;
    r.ui.call("evnxt.send", send(&r)).await;
    assert_eq!(r.ui.send_ended(&r.crawl).await["state"], "sent");
    let id = r.service.mock.uploads()[0].id.clone();
    r.service.mock.remove_upload(&id);
    let u = r.ui.polled(&r.crawl, SITE_EXAMPLE, "gone").await;
    assert!(u["reason"].is_null() && u["pending"].is_null(), "{u}");
    assert_eq!(u["hasReport"], false);
}

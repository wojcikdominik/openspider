//! Unabhängige Abnahmetests zu EV-03: Die unveränderten Antworten des Dienstes (`tests/fixtures/evnxt/antworten.json`) steuern den
//! Ablauf so, wie Abschnitt F und CLOUD-012 bis CLOUD-014 es verlangen.
// acceptance: independent

mod acceptance_ev03_support;
use acceptance_ev03_support::*;

use os_integrations::evnxt::{
    openable_report, Control, HaltReason, Phase, SendError, SendOrder, SendOutcome, Standing,
};
use os_model::evnxt::{FailReason, UploadState};
use os_model::Clock;
use serde_json::Value;
use std::time::Duration;

const UPLOAD: &str = "7bf7435a-4617-442b-bd28-a5a94f0258a2";
/// Konto- und Website-Kennung aus F1, dort JSON-Zahlen.
const ONE: &str = "1";

fn answer(name: &str) -> Act {
    let all: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/evnxt/antworten.json")).unwrap();
    let found = all
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("{name} fehlt"));
    Act::Raw(
        found["status"].as_u64().unwrap() as u16,
        found["raw"].as_str().unwrap().to_string(),
    )
}

/// Ein Crawl mit zwei Teilen zu 8 MiB; der Dienst antwortet nur aus der Vorlage. `replies` geht dem guten Fall vor.
async fn world(replies: &[(Ep, u32, &str)]) -> World {
    let w = World::with(Recipe {
        bulk: 9_000_000,
        ..Recipe::default()
    })
    .await;
    w.evnxt.consent().grant(ONE, w.clock.now()).unwrap();
    for (ep, part, name) in replies {
        let (ep, part) = (*ep, *part);
        w.server
            .fault(1, answer(name), move |_, s| s.ep == ep && s.part == part);
    }
    // Der Rest des guten Falls.
    for (ep, part, name) in [
        (Ep::Account, 0, "f1_account"),
        (Ep::Announce, 0, "f2_announced"),
        (Ep::Part, 1, "f3_part"),
        (Ep::Part, 2, "f4_all_parts"),
        (Ep::Complete, 0, "f5_received"),
        (Ep::Abort, 0, "f6_aborted"),
    ] {
        w.server
            .fault(100, answer(name), move |_, s| s.ep == ep && s.part == part);
    }
    w
}

fn order(w: &World) -> SendOrder {
    SendOrder {
        account_id: ONE.into(),
        website_id: ONE.into(),
        ..w.order()
    }
}

async fn send(w: &World) -> Result<SendOutcome, SendError> {
    w.send_order(order(w), &Control::default()).await
}

fn puts(w: &World, part: u32) -> usize {
    w.server
        .puts()
        .get(&(UPLOAD.to_string(), part))
        .copied()
        .unwrap_or(0)
}

// spec: CLOUD-012
// spec: CLOUD-013
// acceptance: independent
// Kennungen als Zahl; nach dem Abschluss sind `confirmed_parts` leer und `next_part` `null`: Kein Teil wird erneut gesendet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_real_answers_lead_from_the_account_to_ready() {
    let w = world(&[
        (Ep::Status, 0, "f4_processing"),
        (Ep::Status, 0, "f4_ready"),
    ])
    .await;
    let outcome = send(&w).await.unwrap();
    let SendOutcome::Sent(entry) = &outcome else {
        panic!("{outcome:?}")
    };
    assert_eq!(
        (
            entry.account_id.as_str(),
            entry.website_id.as_str(),
            entry.upload_id.as_deref()
        ),
        (ONE, ONE, Some(UPLOAD))
    );
    let paths: Vec<String> = w
        .server
        .book()
        .requests
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert_eq!(
        paths,
        [
            "GET /api/v1/account".to_string(),
            "POST /api/v1/websites/1/crawl-uploads".into(),
            format!("PUT /api/v1/crawl-uploads/{UPLOAD}/parts/1"),
            format!("PUT /api/v1/crawl-uploads/{UPLOAD}/parts/2"),
            format!("POST /api/v1/crawl-uploads/{UPLOAD}/complete"),
        ]
    );
    let first = &w.server.seen(Ep::Part)[0];
    assert_eq!(first.body.len(), 8_388_608, "Teilgröße des Dienstes");
    w.assert_no_leftovers();

    let connection = w.connect(KEY);
    let mut standings = Vec::new();
    for _ in 0..2 {
        w.clock.advance(Duration::from_secs(60));
        within(w.evnxt.poll(&connection, ONE)).await.unwrap();
        let history = w.evnxt.journal().history().unwrap();
        standings.push(Standing::of(&history[0].current, None));
    }
    assert_eq!(standings, [Standing::Processing, Standing::Ready]);
    assert_eq!((puts(&w, 1), puts(&w, 2)), (1, 1));
    // Die Adresse der Vorlage ist keine des Dienstes und würde nicht geöffnet.
    let history = w.evnxt.journal().history().unwrap();
    let service = url::Url::parse("https://evnxt.de").unwrap();
    if let Some(address) = &history[0].current.report_url {
        assert!(openable_report(address, &service).is_none(), "{address}");
    }
    w.server.assert_contract();
}

// spec: CLOUD-010
// spec: CLOUD-014
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_refusals_of_the_announcement_transfer_nothing() {
    for name in [
        "f2_already_exists_received",
        "f2_already_exists_ready",
        "f2_quota_exhausted",
        "f2_validation_failed",
        "f2_not_found",
    ] {
        let w = world(&[(Ep::Announce, 0, name)]).await;
        let result = send(&w).await;
        assert_eq!(
            w.server.count(Ep::Announce),
            1,
            "{name}: keine Wiederholung"
        );
        assert_eq!(w.server.count(Ep::Part), 0, "{name}");
        w.assert_no_leftovers();
        let ok = match name {
            "f2_already_exists_received" => matches!(&result,
                Ok(SendOutcome::AlreadyThere(e)) if e.upload_id.as_deref() == Some(UPLOAD)
                    && e.state == Some(UploadState::Received)),
            "f2_already_exists_ready" => matches!(&result,
                Ok(SendOutcome::AlreadyThere(e)) if e.upload_id.as_deref() == Some(UPLOAD)
                    && e.state == Some(UploadState::Ready)),
            "f2_quota_exhausted" => matches!(&result,
                Err(SendError::QuotaExhausted { renews_at: Some(t) })
                    if t.to_db() == "2026-12-31T23:00:00.000Z"),
            "f2_not_found" => matches!(result, Err(SendError::WebsiteUnknown)),
            _ => matches!(&result, Err(e) if e.code() == "validation_failed"),
        };
        assert!(ok, "{name}: {result:?}");
    }
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_answers_to_parts_and_completion_are_followed() {
    // Falsche Prüfsumme: derselbe Teil noch einmal.
    let w = world(&[(Ep::Part, 1, "f3_part_checksum_mismatch")]).await;
    assert!(matches!(send(&w).await, Ok(SendOutcome::Sent(_))));
    assert_eq!((puts(&w, 1), puts(&w, 2)), (2, 1));

    // Falsche Größe oder Nummer: endgültig, gemeldet, aufgeräumt.
    for name in ["f3_validation_failed_size", "f3_validation_failed_range"] {
        let w = world(&[(Ep::Part, 1, name)]).await;
        let error = send(&w).await.unwrap_err();
        assert_eq!(error.code(), "validation_failed", "{name}: {error:?}");
        assert_eq!((puts(&w, 1), puts(&w, 2)), (1, 0), "{name}");
        assert_eq!(w.server.count(Ep::Abort), 1, "{name}");
        w.assert_no_leftovers();
    }

    // Beim Abschluss fehlt Teil 2: Zustand abfragen und nur ihn senden.
    let w = world(&[
        (Ep::Complete, 0, "f5_parts_missing"),
        (Ep::Status, 0, "f3_part"),
    ])
    .await;
    let result = send(&w).await;
    assert!(matches!(result, Ok(SendOutcome::Sent(_))), "{result:?}");
    assert_eq!((puts(&w, 1), puts(&w, 2)), (1, 2));
    assert_eq!(w.server.count(Ep::Complete), 2);
    w.assert_no_leftovers();
}

// spec: CLOUD-012
// acceptance: independent
// Der Dienst hat den Abschluss schon bestätigt: Der Abbruch zeigt „übertragen“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_real_already_completed_ends_as_transferred() {
    let w = world(&[
        (Ep::Abort, 0, "f6_already_completed"),
        (Ep::Status, 0, "f4_processing"),
    ])
    .await;
    let (control, _) = watching(|s| s.phase == Phase::Complete);
    let result = w.send_order(order(&w), &control).await;
    assert!(
        matches!(&result, Ok(SendOutcome::Sent(e)) if e.state == Some(UploadState::Processing)),
        "{result:?}"
    );
    w.assert_no_leftovers();

    // Vor dem Abschluss: abgebrochen.
    let w = world(&[]).await;
    let (control, _) = watching(|s| s.phase == Phase::Complete);
    let result = w.send_order(order(&w), &control).await;
    assert!(matches!(result, Err(SendError::Cancelled)), "{result:?}");
    assert_eq!(w.server.count(Ep::Abort), 1);
    w.assert_no_leftovers();
}

// spec: CLOUD-013
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_real_failure_is_kept_with_its_reason_and_not_counted() {
    let w = world(&[]).await;
    // Die Vorlage nennt einen anderen Upload; die Kennung wird auf unseren gesetzt.
    w.server.clear_faults();
    let Act::Raw(status, body) = answer("f4_failed") else {
        panic!()
    };
    let body = body.replace("ba121a59-8b87-4224-b221-c647f3e56c91", UPLOAD);
    for (ep, act) in [
        (Ep::Account, answer("f1_account")),
        (Ep::Announce, answer("f2_announced")),
        (Ep::Part, answer("f3_part")),
        (Ep::Complete, answer("f5_received")),
        (Ep::Status, Act::Raw(status, body)),
    ] {
        w.server.fault_on(ep, 100, act);
    }
    send(&w).await.unwrap();
    w.clock.advance(Duration::from_secs(60));
    within(w.evnxt.poll(&w.connect(KEY), ONE)).await.unwrap();
    let entry = w.evnxt.journal().history().unwrap().remove(0).current;
    assert_eq!(Standing::of(&entry, None), Standing::Failed);
    assert_eq!(entry.reason, Some(FailReason::SourceNotStored));
    assert!(!entry.counted);
    // Endzustand: keine weitere Abfrage.
    w.clock.advance(Duration::from_secs(60));
    within(w.evnxt.poll(&w.connect(KEY), ONE)).await.unwrap();
    assert_eq!(w.server.count(Ep::Status), 1);
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_real_401_halts_without_retry() {
    let w = world(&[(Ep::Account, 0, "unauthenticated")]).await;
    let result = send(&w).await;
    assert!(
        matches!(&result, Err(SendError::Halted(h)) if h.reason == HaltReason::KeyInvalid && h.until.is_none()),
        "{result:?}"
    );
    assert_eq!(w.server.total(), 1);
    w.assert_no_leftovers();
}

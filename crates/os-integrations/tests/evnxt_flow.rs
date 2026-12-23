//! EV-03: Ablauf „An die Cloud senden“ gegen den evnxt-Mock, mit echter Kopie und simulierter Zeit.
mod evnxt_flow_support;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use evnxt_flow_support::*;
use os_integrations::evnxt::{
    Confirmation, ConsentSource, Control, Discarded, Halt, HaltReason, Phase, SendError,
    SendOutcome, Standing, WatchEnd,
};
use os_model::evnxt::{FailReason, UploadState};
use os_model::Clock;
use os_store::share::{KnownSecret, NotSendable, ShareError};
use os_testsite::mocks::evnxt::{self as mock, Endpoint, Scenario};
use serde_json::json;

fn halted(result: Result<SendOutcome, SendError>) -> Halt {
    match result {
        Err(SendError::Halted(halt)) => halt,
        other => panic!("angehalten erwartet: {other:?}"),
    }
}

fn upload_id(outcome: &SendOutcome) -> String {
    outcome.entry().upload_id.clone().unwrap()
}

/// Bricht das Future ab, sobald `n` Teile angekommen sind: Der Prozess endet mitten in der Übertragung.
async fn killed_after(s: &Setup, crawl: &Crawl, n: usize) {
    let connection = s.connect(mock::KEY_GOOD);
    let control = Control::default();
    let send = s.evnxt.send(&connection, order(crawl), &control);
    tokio::select! {
        r = send => panic!("zu früh fertig: {r:?}"),
        () = async {
            while s.mock.uploads().first().is_none_or(|u| u.parts.len() < n) {
                tokio::task::yield_now().await;
            }
        } => {}
    }
    // Der Mock verarbeitet noch, was schon unterwegs war.
    tokio::time::sleep(Duration::from_millis(100)).await;
}

// ---------------------------------------------------------------------------------------------------------------
// CLOUD-010

// spec: CLOUD-010
// spec: CLOUD-012
#[tokio::test]
async fn a_completed_crawl_arrives_once_and_leaves_nothing_behind() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let before = crawl.bytes();
    let phases: Arc<Mutex<Vec<Phase>>> = Arc::default();
    let seen = phases.clone();
    let control = Control::new(move |status| {
        let mut seen = seen.lock().unwrap();
        if seen.last() != Some(&status.phase) {
            seen.push(status.phase);
        }
    });
    let outcome = s.send_with(&crawl, &control).await.unwrap();

    let SendOutcome::Sent(entry) = &outcome else {
        panic!("{outcome:?}")
    };
    let uploads = s.mock.uploads();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0].website, mock::SITE_EXAMPLE);
    let file = uploads[0].file();
    assert_eq!(file.len() as u64, entry.request.size_bytes);
    assert_eq!(mock::sha256_hex([file.as_slice()]), entry.request.sha256);
    assert!(uploads[0].parts.len() > 4, "{}", uploads[0].parts.len());
    assert_eq!(uploads[0].request["manifest"]["state"], "Completed");
    assert_eq!(uploads[0].request["manifest"]["url_count"], 1);
    assert!(uploads[0].request["manifest"]["final_url"].is_null());

    assert_eq!(
        *phases.lock().unwrap(),
        [
            Phase::Preflight,
            Phase::Copy,
            Phase::Checksum,
            Phase::Announce,
            Phase::Transfer,
            Phase::Complete
        ]
    );
    assert_eq!(s.used(), 4);
    assert_eq!(crawl.bytes(), before, "Original unverändert");
    assert_eq!(s.temp_files(), [""; 0]);
    let saved = s.entries(&crawl);
    assert_eq!(saved.len(), 1);
    assert!(saved[0].counted && saved[0].package.is_none());
    assert_eq!(Standing::of(&saved[0], None), Standing::Transferred);
    assert_eq!(s.mock.count(Endpoint::Account), 1);
}

// spec: CLOUD-010
// spec: CLOUD-018
#[tokio::test]
async fn crawls_that_cannot_be_sent_cause_no_request() {
    let s = Setup::new().await;
    for (seed, key, value) in [
        (1, "state", "Paused"),
        (2, "state", "Failed"),
        (3, "state", "Incomplete"),
        (4, "state", "Running"),
        (5, "mode", "list"),
    ] {
        let crawl = s.crawl(seed);
        crawl.set_meta(key, value);
        let e = s.send(&crawl).await.unwrap_err();
        assert!(matches!(e, SendError::NotSendable(_)), "{value}: {e:?}");
    }
    let crawl = s.crawl(6);
    crawl.edit("DELETE FROM page_html");
    assert!(matches!(
        s.send(&crawl).await,
        Err(SendError::NotSendable(NotSendable::NoHtmlPages))
    ));
    let crawl = s.crawl(7);
    crawl.edit("DELETE FROM http_headers");
    assert!(matches!(
        s.send(&crawl).await,
        Err(SendError::NotSendable(NotSendable::HeadersNotStored))
    ));
    assert!(s.mock.requests().is_empty());
    assert_eq!(s.temp_files(), [""; 0]);
}

// spec: CLOUD-010
#[tokio::test]
async fn login_and_private_addresses_need_their_own_confirmation() {
    let s = Setup::new().await;
    let crawl = Crawl::with_config(s.dir.path(), 1, "http://127.0.0.1/", |c| {
        c.auth.profile_refs = vec!["intern".into()];
    });
    let mut order = order(&crawl);
    order.website_id = mock::SITE_LOOPBACK.into();
    let connection = s.connect(mock::KEY_GOOD);
    let result = s
        .evnxt
        .send(&connection, order.clone(), &Control::default())
        .await;
    let Err(SendError::ConfirmationMissing(missing)) = result else {
        panic!("{result:?}")
    };
    assert_eq!(missing, [Confirmation::Login, Confirmation::PrivateAddress]);
    assert!(s.mock.requests().is_empty());

    order.confirmed.extend(missing);
    s.evnxt
        .send(&connection, order, &Control::default())
        .await
        .unwrap();
    assert_eq!(s.mock.uploads()[0].website, mock::SITE_LOOPBACK);
}

// spec: CLOUD-010
#[tokio::test]
async fn website_rules_apply_before_anything_is_built() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    for (site, code) in [
        (mock::SITE_SHOP, "domain_mismatch"),
        ("gibt-es-nicht", "website_unknown"),
        (mock::SITE_LOCKED, "not_available"),
    ] {
        let mut order = order(&crawl);
        order.website_id = site.into();
        let e = s
            .evnxt
            .send(&s.connect(mock::KEY_GOOD), order, &Control::default())
            .await
            .unwrap_err();
        assert_eq!(e.code(), code);
    }
    assert_eq!(s.writes(), 0);
    assert_eq!(s.temp_files(), [""; 0]);
}

// spec: CLOUD-010
#[tokio::test]
async fn a_redirected_start_url_matches_by_its_target() {
    let s = Setup::new().await;
    let crawl = Crawl::new(s.dir.path(), 1, "https://alt.example/");
    crawl.edit(
        "UPDATE urls SET redirect_url = 'https://zwischen.example/' WHERE id = 1;
         INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length, redirect_url)
         VALUES (2, 'https://zwischen.example/', 'https://zwischen.example/', 'https://zwischen.example', 0, 'done', 'link', 0,
                 25, 'https://www.example.org/')",
    );
    s.send(&crawl).await.unwrap();
    assert_eq!(
        s.mock.uploads()[0].request["manifest"]["final_url"],
        "https://www.example.org/"
    );
}

// spec: CLOUD-010
#[tokio::test]
async fn an_exhausted_quota_stops_before_the_copy_or_at_the_announcement() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    s.mock.set_scenario(Scenario::QuotaExhausted);
    let e = s.send(&crawl).await.unwrap_err();
    let SendError::QuotaExhausted { renews_at } = e else {
        panic!("{e:?}")
    };
    assert_eq!(renews_at.unwrap().to_db(), "2026-12-31T23:00:00.000Z");
    assert_eq!(s.mock.count(Endpoint::Announce), 1, "keine Wiederholung");
    assert_eq!((s.mock.crawl_bytes(), s.used()), (0, 3));
    assert_eq!(s.temp_files(), [""; 0]);
    let entry = s.entries(&crawl).remove(0);
    assert_eq!(Standing::of(&entry, None), Standing::Pending);
    assert_eq!(entry.detail.as_deref(), Some("Kontingent verbraucht"));

    s.mock.set_scenario(Scenario::Ok);
    s.mock.edit_account(GOOD, |a| {
        a.websites[0].quota.as_mut().unwrap().used = 100;
    });
    let built = Arc::new(AtomicU32::new(0));
    let count = built.clone();
    let control = Control::new(move |status| {
        if status.phase == Phase::Copy {
            count.fetch_add(1, Ordering::SeqCst);
        }
    });
    let e = s.send_with(&crawl, &control).await.unwrap_err();
    assert_eq!(e.code(), "quota_exhausted");
    assert_eq!(built.load(Ordering::SeqCst), 0, "keine Kopie gebaut");
    assert_eq!(s.mock.count(Endpoint::Announce), 1);
}

// spec: CLOUD-010
#[tokio::test]
async fn a_copy_above_the_limit_is_neither_announced_nor_kept() {
    let s = Setup::new().await;
    s.mock.set_limits(1_000, PART);
    let e = s.send(&s.crawl(1)).await.unwrap_err();
    let SendError::TooLarge { size, limit } = e else {
        panic!("{e:?}")
    };
    assert!(size > 1_000 && limit == Some(1_000));
    s.mock.set_limits(100_000_000, PART);
    s.mock.set_max_unpacked(5_000);
    assert_eq!(s.send(&s.crawl(2)).await.unwrap_err().code(), "too_large");
    assert_eq!(s.writes(), 0);
    assert_eq!(s.temp_files(), [""; 0]);
}

// spec: CLOUD-012
#[tokio::test]
async fn a_busy_file_ends_with_a_message_or_is_waited_for() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    crawl.set_meta("owner_pid", "4242");
    crawl.set_meta("heartbeat_at", &s.clock.now().to_db());
    assert_eq!(s.send(&crawl).await.unwrap_err().code(), "file_busy");
    assert!(s.mock.requests().is_empty());

    // Der Besitzer meldet sich nicht mehr; nach 10 s simulierter Zeit gilt die Datei als frei.
    let mut waiting = order(&crawl);
    waiting.wait_if_busy = true;
    s.evnxt
        .send(&s.connect(mock::KEY_GOOD), waiting, &Control::default())
        .await
        .unwrap();
    assert!(s.clock.slept().len() >= 10);
}

// ---------------------------------------------------------------------------------------------------------------
// CLOUD-011, CLOUD-017

// spec: CLOUD-017
#[tokio::test]
async fn without_consent_nothing_is_requested_and_withdrawal_stops_a_transfer() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    s.evnxt.consent().withdraw(GOOD).unwrap();
    assert!(matches!(
        s.send(&crawl).await,
        Err(SendError::ConsentMissing)
    ));
    assert!(s.mock.requests().is_empty());

    let mut once = order(&crawl);
    once.consent = ConsentSource::ThisCall;
    let connection = s.connect(mock::KEY_GOOD);
    s.evnxt
        .send(&connection, once, &Control::default())
        .await
        .unwrap();
    assert!(!s.evnxt.consent().is_granted(GOOD), "nichts gespeichert");

    s.evnxt.consent().grant(GOOD, s.clock.now()).unwrap();
    // Zurückgenommen in einem anderen Prozess, während der zweite Crawl läuft.
    let other_process = s.restarted();
    let control = Control::new(move |status| {
        if status.phase == Phase::Transfer {
            other_process.consent().withdraw(GOOD).unwrap();
        }
    });
    let second = s.crawl(2);
    let e = s.send_with(&second, &control).await.unwrap_err();
    assert!(matches!(e, SendError::ConsentMissing), "{e:?}");
    assert_eq!(s.mock.uploads()[1].state, "aborted");
    assert_eq!(s.temp_files(), [""; 0]);
}

// spec: CLOUD-011
#[tokio::test]
async fn known_secrets_in_the_source_refuse_the_upload_without_naming_them() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    for secret in [mock::KEY_GOOD, "kennwort-des-kunden"] {
        crawl.set_html(&format!("<p>{secret}</p>"));
        let mut order = order(&crawl);
        order.secrets = vec![KnownSecret::new("Basic", "kennwort-des-kunden")];
        let e = s
            .evnxt
            .send(&s.connect(mock::KEY_GOOD), order, &Control::default())
            .await
            .unwrap_err();
        assert_eq!(e.code(), "secrets_found");
        let text = format!("{e} {e:?}");
        assert!(
            text.contains("page_html") && !text.contains(secret),
            "{text}"
        );
    }
    assert_eq!(s.writes(), 0);
    assert_eq!(s.temp_files(), [""; 0]);
}

// spec: CLOUD-011
#[tokio::test]
async fn site_cookies_in_the_source_are_asked_about() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let value = "a1b2c3d4e5f60718293a4b5c6d7e8f90";
    crawl.set_html(&format!("<p>{value}</p>"));
    crawl.edit(&format!(
        "INSERT INTO cookies (url_id, position, origin, name, value, secure, http_only, raw)
         VALUES (1, 0, 'https://example.org', 'sid', '{value}', 0, 0, 'sid={value}')"
    ));
    let e = s.send(&crawl).await.unwrap_err();
    assert!(
        matches!(&e, SendError::ConfirmationMissing(m) if m[..] == [Confirmation::SiteCookies])
    );
    assert_eq!(s.writes(), 0);

    for (answer, uploads) in [(false, 0), (true, 1)] {
        let control = watching(move |control, status| {
            if !status.question.is_empty() {
                assert!(!format!("{status:?}").contains("a1b2c3d4"));
                control.answer(answer);
            }
        });
        let mut asking = order(&crawl);
        asking.ask_about_cookies = true;
        let result = s
            .evnxt
            .send(&s.connect(mock::KEY_GOOD), asking, &control)
            .await;
        assert_eq!(result.is_ok(), answer);
        assert_eq!(s.mock.uploads().len(), uploads);
        assert_eq!(s.temp_files(), [""; 0]);
    }
}

// Eine Bestätigung zu Cookies gilt nicht für eigene Header und umgekehrt; gefragt wird nur, was noch fehlt.
// spec: CLOUD-011
#[tokio::test]
async fn harmless_own_headers_have_their_own_confirmation() {
    let s = Setup::new().await;
    let value = "a1b2c3d4e5f60718293a4b5c6d7e8f90";
    let crawl = Crawl::with_config(s.dir.path(), 1, "https://example.org/", |c| {
        c.http.headers = vec![os_model::HeaderEntry {
            name: "X-Env".into(),
            value: "staging1".into(),
            host: None,
        }];
    });
    crawl.set_html(&format!("<p>staging1 {value}</p>"));
    crawl.edit(&format!(
        "INSERT INTO cookies (url_id, position, origin, name, value, secure, http_only, raw)
         VALUES (1, 0, 'https://example.org', 'sid', '{value}', 0, 0, 'sid={value}')"
    ));
    let send = |confirmed: &[Confirmation], control: Control, ask: bool| {
        let mut order = order(&crawl);
        order.confirmed = confirmed.iter().copied().collect();
        order.ask_about_cookies = ask;
        let connection = s.connect(mock::KEY_GOOD);
        let evnxt = &s.evnxt;
        async move { evnxt.send(&connection, order, &control).await }
    };
    use Confirmation::{OwnHeaders, SiteCookies};
    for (given, open) in [
        (&[][..], &[SiteCookies, OwnHeaders][..]),
        (&[SiteCookies][..], &[OwnHeaders][..]),
        (&[OwnHeaders][..], &[SiteCookies][..]),
    ] {
        // Ohne Bedienung gilt die fehlende Bestätigung als Nein.
        let e = send(given, Control::default(), false).await.unwrap_err();
        assert!(
            matches!(&e, SendError::ConfirmationMissing(m) if m[..] == *open),
            "{given:?}: {e:?}"
        );
        let asked = Arc::new(Mutex::new(0));
        let seen = asked.clone();
        let control = watching(move |control, status| {
            if !status.question.is_empty() {
                let shown = format!("{status:?}");
                assert!(!shown.contains("staging1") && !shown.contains("a1b2c3d4"));
                *seen.lock().unwrap() = status.question.len();
                control.answer(false);
            }
        });
        send(given, control, true).await.unwrap_err();
        assert_eq!(*asked.lock().unwrap(), open.len(), "{given:?}");
    }
    assert_eq!(s.writes(), 0);
    assert_eq!(s.temp_files(), [""; 0]);
    send(&[SiteCookies, OwnHeaders], Control::default(), false)
        .await
        .unwrap();
    assert_eq!(s.mock.uploads().len(), 1);
}

// ---------------------------------------------------------------------------------------------------------------
// CLOUD-012: Fehlertabelle

// spec: CLOUD-012
#[tokio::test]
async fn too_little_space_builds_nothing_and_a_full_disk_leaves_nothing() {
    let s = Setup::with(|mut env| {
        env.free_space = Arc::new(|_: &std::path::Path| Ok(2 << 30));
        env
    })
    .await;
    let e = s.send(&s.crawl(1)).await.unwrap_err();
    let SendError::NoSpace { needed, free } = e else {
        panic!("{e:?}")
    };
    assert!(needed > free && free == 2 << 30);
    assert_eq!(s.temp_files(), [""; 0]);

    let s = Setup::with(|mut env| {
        env.build = Arc::new(|request: &os_store::share::CopyRequest<'_>| {
            std::fs::write(request.dest.with_extension("zst.part"), "halb").unwrap();
            Err(ShareError::DiskFull)
        });
        env
    })
    .await;
    let crawl = s.crawl(1);
    let before = crawl.bytes();
    let e = s.send(&crawl).await.unwrap_err();
    assert_eq!(e.code(), "disk_full");
    assert_eq!(s.temp_files(), [""; 0]);
    assert_eq!(crawl.bytes(), before);
    assert_eq!(s.writes(), 0);
}

// Eine neue Version der Bereinigungsregeln ändert die Inhaltskennung jedes Crawls: Die neue Fassung wird übertragen und ersetzt
// die alte, zählt aber nicht erneut.
// spec: CLOUD-014
#[tokio::test]
async fn new_cleaning_rules_replace_the_upload_without_counting_again() {
    let old_rules = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let old = old_rules.clone();
    let s = Setup::with(move |mut env| {
        env.build = Arc::new(move |request: &os_store::share::CopyRequest<'_>| {
            let mut copy = os_store::share::build_copy(request)?;
            if old.load(Ordering::SeqCst) {
                // Dieselbe Kopie, wie sie eine frühere Regelversion gekennzeichnet hätte.
                copy.content_sha256 = "3".repeat(64);
            }
            Ok(copy)
        });
        env
    })
    .await;
    let crawl = s.crawl(1);
    let first = s.send(&crawl).await.unwrap();
    assert!(matches!(first, SendOutcome::Sent(_)));
    let used = s.used();
    s.ready(&upload_id(&first));

    old_rules.store(false, Ordering::SeqCst);
    let second = s.send(&crawl).await.unwrap();
    assert!(matches!(second, SendOutcome::Sent(_)), "{second:?}");
    assert_ne!(upload_id(&first), upload_id(&second));
    assert_eq!(s.used(), used, "derselbe Crawl zählt nie doppelt");

    // Mit unveränderten Regeln fließt danach nichts mehr.
    let sent = s.parts_sent().len();
    let third = s.send(&crawl).await.unwrap();
    assert!(!matches!(third, SendOutcome::Sent(_)), "{third:?}");
    assert_eq!((s.parts_sent().len(), s.used()), (sent, used));
}

// spec: CLOUD-012
#[tokio::test]
async fn changing_or_deleting_the_original_after_the_snapshot_has_no_effect() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let path = crawl.path.clone();
    let control = Control::new(move |status| {
        if status.phase == Phase::Transfer {
            let _ = std::fs::remove_file(&path);
        }
    });
    let outcome = s.send_with(&crawl, &control).await.unwrap();
    assert!(matches!(outcome, SendOutcome::Sent(_)));
    assert!(!crawl.path.exists());
}

// spec: CLOUD-012
#[tokio::test]
async fn an_outage_of_half_an_hour_halts_and_continues_with_the_missing_parts() {
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::DropAfterHalf);
    let (mock, mut total) = (s.mock.clone(), Duration::ZERO);
    s.clock.on_sleep(move |d| {
        total += d;
        if total > secs(1800) {
            mock.set_scenario(Scenario::Ok);
        }
    });
    let halts: Arc<Mutex<Vec<Halt>>> = Arc::default();
    let seen = halts.clone();
    let control = Control::new(move |status| seen.lock().unwrap().extend(status.halted));
    let outcome = s.send_with(&s.crawl(1), &control).await.unwrap();

    let halts = halts.lock().unwrap().clone();
    assert!(halts.len() > 20 && halts.iter().all(|h| h.reason == HaltReason::Connection));
    assert_eq!(control.status().halted, None);
    let slept = s.clock.slept();
    for (n, wait) in slept[..5].iter().enumerate() {
        let base = f64::from(1u32 << n);
        let wait = wait.as_secs_f64();
        assert!((0.8 * base..=1.2 * base).contains(&wait), "{n}: {wait}");
    }
    assert!(slept[5..].iter().all(|d| *d == secs(60)));
    // Nur der abgerissene Teil kam mehrfach; kein bestätigter ein zweites Mal.
    let upload = s.mock.upload(&upload_id(&outcome)).unwrap();
    let half = upload.parts.len().div_ceil(2) as u32;
    for n in (1..=upload.parts.len() as u32).filter(|n| *n != half + 1) {
        assert_eq!(s.parts_sent().iter().filter(|p| **p == n).count(), 1, "{n}");
    }
    assert_eq!(
        mock::sha256_hex([upload.file().as_slice()]),
        outcome.entry().request.sha256
    );
}

// spec: CLOUD-012
#[tokio::test]
async fn retry_now_ends_a_halt_and_max_halt_ends_the_operation() {
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::DropAfterHalf);
    let crawl = s.crawl(1);
    let mut limited = order(&crawl);
    limited.max_halt = Some(secs(600));
    let connection = s.connect(mock::KEY_GOOD);
    let result = s
        .evnxt
        .send(&connection, limited, &Control::default())
        .await;
    assert_eq!(halted(result).reason, HaltReason::Connection);
    let long = s.clock.slept().iter().filter(|d| **d == secs(60)).count();
    assert_eq!(long, 10, "10 min nach den Wiederholungen");
    let entry = s.entries(&crawl).remove(0);
    assert_eq!(Standing::of(&entry, None), Standing::Halted);
    assert_eq!(s.temp_files().len(), 1);

    let mock = s.mock.clone();
    let control = watching(move |control, status| {
        if status.halted.is_some() {
            mock.set_scenario(Scenario::Ok);
            control.retry_now();
        }
    });
    s.evnxt
        .resume(&connection, resume_order(&crawl), &control)
        .await
        .unwrap();
    assert_eq!(s.temp_files(), [""; 0]);
}

// spec: CLOUD-012
#[tokio::test]
async fn throttling_waits_as_told_and_long_waits_halt() {
    let s = Setup::new().await;
    s.mock.throttle_next(Endpoint::Announce, "2");
    s.mock.throttle_next(Endpoint::Part, "7");
    s.mock.throttle_next(Endpoint::Complete, "7200");
    let halts: Arc<Mutex<Vec<Halt>>> = Arc::default();
    let seen = halts.clone();
    let control = Control::new(move |status| seen.lock().unwrap().extend(status.halted));
    let start = s.clock.now();
    s.send_with(&s.crawl(1), &control).await.unwrap();
    assert_eq!(s.clock.slept(), [secs(2), secs(7), secs(7200)]);
    let halt = halts.lock().unwrap()[0];
    assert_eq!(halt.reason, HaltReason::Throttled);
    assert_eq!(halt.until, Some(start.plus(secs(7209))));
}

// spec: CLOUD-012
#[tokio::test]
async fn server_errors_are_repeated_in_every_step() {
    let s = Setup::new().await;
    for endpoint in [Endpoint::Account, Endpoint::Announce, Endpoint::Part] {
        s.mock.fail_next_plain(endpoint, 502);
        s.mock
            .fail_next(endpoint, 503, "temporarily_unavailable", "", json!({}));
    }
    s.mock.fail_next_plain(Endpoint::Complete, 500);
    s.send(&s.crawl(1)).await.unwrap();
    assert_eq!(s.clock.slept().len(), 7);
    assert_eq!((s.mock.uploads().len(), s.used()), (1, 4));
}

// spec: CLOUD-012
#[tokio::test]
async fn a_part_with_a_wrong_checksum_is_sent_again_at_most_five_times() {
    for (failures, ok) in [(5, true), (6, false)] {
        let s = Setup::new().await;
        for _ in 0..failures {
            s.mock.fail_next(
                Endpoint::Part,
                422,
                "part_checksum_mismatch",
                "Prüfsumme des Teils falsch",
                json!({}),
            );
        }
        let crawl = s.crawl(1);
        let result = s.send(&crawl).await;
        assert_eq!(result.is_ok(), ok, "{result:?}");
        if !ok {
            assert_eq!(result.unwrap_err().code(), "part_checksum_mismatch");
            assert_eq!(s.parts_sent(), [1; 6]);
            assert_eq!(s.mock.uploads()[0].state, "aborted");
            let entry = s.entries(&crawl).remove(0);
            assert_eq!(Standing::of(&entry, None), Standing::Failed);
            assert_eq!(s.temp_files(), [""; 0]);
        }
    }
}

// spec: CLOUD-012
#[tokio::test]
async fn a_revoked_key_halts_until_the_same_account_connects_again() {
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::RevokedMidway);
    let crawl = s.crawl(1);
    let halt = halted(s.send(&crawl).await);
    assert_eq!((halt.reason, halt.until), (HaltReason::KeyInvalid, None));
    assert_eq!(s.parts_sent(), [1, 2], "keine weiteren Versuche");
    assert!(s.clock.slept().is_empty());
    let id = s.mock.uploads()[0].id.clone();

    let before = s.mock.requests().len();
    let result = s.resume(mock::KEY_OTHER, &crawl).await;
    assert!(matches!(result, Err(SendError::OtherAccount)), "{result:?}");
    let new = s.mock.requests().split_off(before);
    assert!(new.iter().all(|r| r.endpoint == Endpoint::Account));
    assert_eq!(s.temp_files().len(), 1, "bleibt fortsetzbar");

    let outcome = s.resume(mock::KEY_GOOD_NEW, &crawl).await.unwrap();
    assert_eq!(upload_id(&outcome), id);
    assert_eq!(s.parts_sent().iter().filter(|n| **n == 1).count(), 1);
    assert_eq!(s.used(), 4);
}

// spec: CLOUD-012
#[tokio::test]
async fn a_withdrawn_right_halts() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    s.mock.fail_next(
        Endpoint::Part,
        403,
        "insufficient_scope",
        "",
        json!({"required_scope": "crawl:write"}),
    );
    assert_eq!(
        halted(s.send(&crawl).await).reason,
        HaltReason::ScopeMissing
    );
    s.resume(mock::KEY_GOOD, &crawl).await.unwrap();

    let mut readonly = order(&s.crawl(2));
    readonly.account_id = mock::ACCOUNT_READONLY.into();
    let e = s
        .evnxt
        .send(
            &s.connect(mock::KEY_READONLY),
            readonly,
            &Control::default(),
        )
        .await
        .unwrap_err();
    assert_eq!(e.to_string(), "Der Schlüssel erlaubt kein Senden");
}

// spec: CLOUD-012
#[tokio::test]
async fn lost_answers_lead_to_one_upload_counted_once() {
    for (scenario, endpoint) in [
        (Scenario::LostCreateResponse, Endpoint::Announce),
        (Scenario::LostCompleteResponse, Endpoint::Complete),
    ] {
        let s = Setup::new().await;
        s.mock.set_scenario(scenario);
        s.send(&s.crawl(1)).await.unwrap();
        assert_eq!((s.mock.uploads().len(), s.used()), (1, 4), "{scenario:?}");
        if endpoint == Endpoint::Announce {
            let keys: Vec<_> = s
                .mock
                .requests()
                .into_iter()
                .filter_map(|r| r.idempotency_key)
                .collect();
            assert_eq!(keys.len(), 2);
            assert_eq!(keys[0], keys[1]);
        } else {
            assert_eq!(s.mock.count(Endpoint::Complete), 1, "Zustand abgefragt");
            assert_eq!(s.mock.count(Endpoint::Status), 1);
        }
    }
}

// spec: CLOUD-012
#[tokio::test]
async fn an_expired_or_unknown_upload_starts_again_and_counts_once() {
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::Expired);
    let crawl = s.crawl(1);
    let outcome = s.send(&crawl).await.unwrap();
    let uploads = s.mock.uploads();
    assert_eq!(uploads.len(), 2);
    assert_ne!(uploads[0].idempotency_key, uploads[1].idempotency_key);
    assert_eq!(upload_id(&outcome), uploads[1].id);
    assert_eq!(s.used(), 4);
    assert_eq!(s.entries(&crawl).len(), 1);

    let s = Setup::new().await;
    let mock = s.mock.clone();
    let done = AtomicU32::new(0);
    let control = Control::new(move |status| {
        if status.phase == Phase::Transfer
            && status.done_bytes == 0
            && done.fetch_add(1, Ordering::SeqCst) == 0
        {
            mock.remove_upload(&mock::upload_id(1));
        }
    });
    let outcome = s.send_with(&s.crawl(1), &control).await.unwrap();
    assert_eq!(upload_id(&outcome), mock::upload_id(2));
    assert_eq!(s.used(), 4);
}

// spec: CLOUD-012
#[tokio::test]
async fn a_service_that_was_switched_off_is_not_an_unknown_upload_or_website() {
    for phase in [Phase::Announce, Phase::Transfer, Phase::Complete] {
        let s = Setup::new().await;
        let (mock, waking) = (s.mock.clone(), s.mock.clone());
        s.clock.on_sleep(move |_| waking.set_scenario(Scenario::Ok));
        let halts: Arc<Mutex<Vec<HaltReason>>> = Arc::default();
        let seen = halts.clone();
        let entered = AtomicU32::new(0);
        let control = Control::new(move |status| {
            seen.lock().unwrap().extend(status.halted.map(|h| h.reason));
            if status.phase == phase && entered.fetch_add(1, Ordering::SeqCst) == 0 {
                mock.set_scenario(Scenario::ServiceOff);
            }
        });
        let outcome = s.send_with(&s.crawl(1), &control).await.unwrap();
        assert_eq!(upload_id(&outcome), mock::upload_id(1), "{phase:?}");
        assert_eq!(s.mock.uploads().len(), 1);
        assert_eq!(halts.lock().unwrap()[0], HaltReason::ServiceOff);
        assert_eq!(s.clock.slept()[0], secs(60));
    }
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::ServiceOff);
    let e = s.send(&s.crawl(1)).await.unwrap_err();
    assert!(matches!(e, SendError::ServiceUnavailable));

    for code in ["not_found", ""] {
        let s = Setup::new().await;
        s.mock
            .fail_next(Endpoint::Announce, 404, code, "", json!({}));
        let e = s.send(&s.crawl(1)).await.unwrap_err();
        assert!(matches!(e, SendError::WebsiteUnknown), "{e:?}");
        assert_eq!(s.temp_files(), [""; 0]);
    }
}

// spec: CLOUD-012
#[tokio::test]
async fn a_wrong_checksum_at_the_end_fails_and_can_be_sent_again() {
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::HashMismatch);
    let crawl = s.crawl(1);
    let e = s.send(&crawl).await.unwrap_err();
    assert!(matches!(e, SendError::ChecksumMismatch));
    let entry = s.entries(&crawl).remove(0);
    assert_eq!(entry.reason, Some(FailReason::ChecksumMismatch));
    assert_eq!(Standing::of(&entry, None), Standing::Failed);
    assert_eq!(s.temp_files(), [""; 0]);
    assert_eq!(s.used(), 3);

    s.mock.set_scenario(Scenario::Ok);
    s.send(&crawl).await.unwrap();
    assert_eq!(s.used(), 4);
}

// spec: CLOUD-012
#[tokio::test]
async fn parts_missing_at_the_end_are_sent_later() {
    let s = Setup::new().await;
    s.mock.fail_next(
        Endpoint::Complete,
        409,
        "parts_missing",
        "Es fehlen Teile",
        json!({"missing": [2]}),
    );
    s.send(&s.crawl(1)).await.unwrap();
    assert_eq!(s.mock.count(Endpoint::Complete), 2);
    assert_eq!(s.used(), 4);
}

// spec: CLOUD-012
#[tokio::test]
async fn final_rejections_are_not_repeated() {
    for (status, code) in [
        (422, "validation_failed"),
        (422, "unsupported_file"),
        (422, "source_not_stored"),
        (422, "crawl_not_finished"),
        (422, "domain_mismatch"),
        (403, "not_available"),
        (413, "too_large"),
        (422, "etwas_neues"),
    ] {
        let s = Setup::new().await;
        s.mock.fail_next(
            Endpoint::Announce,
            status,
            code,
            "Meldung des Dienstes",
            json!({"max_bytes": 5}),
        );
        let e = s.send(&s.crawl(1)).await.unwrap_err();
        assert_eq!(e.code(), code);
        assert_eq!(s.writes(), 1, "{code}");
        assert_eq!(s.temp_files(), [""; 0]);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// CLOUD-012: Abbruch

// spec: CLOUD-012
#[tokio::test]
async fn cancelling_in_any_phase_leaves_no_file_and_no_completed_upload() {
    for phase in [
        Phase::Preflight,
        Phase::Copy,
        Phase::Checksum,
        Phase::Announce,
        Phase::Transfer,
        Phase::Complete,
    ] {
        let s = Setup::new().await;
        let crawl = s.crawl(1);
        let e = s.send_with(&crawl, &cancel_in(phase)).await.unwrap_err();
        assert!(matches!(e, SendError::Cancelled), "{phase:?}: {e:?}");
        assert_eq!(s.temp_files(), [""; 0], "{phase:?}");
        assert!(
            s.mock.uploads().iter().all(|u| u.state == "aborted"),
            "{phase:?}"
        );
        assert_eq!(s.used(), 3);
        assert!(s.entries(&crawl).iter().all(|e| !e.is_unfinished()));
        // Danach ist der Weg frei.
        s.send(&crawl).await.unwrap();
        assert_eq!(s.used(), 4);
    }
}

// spec: CLOUD-012
#[tokio::test]
async fn cancelling_after_a_lost_announcement_reports_the_same_upload() {
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::LostCreateResponse);
    let control = Control::default();
    let cancel = control.clone();
    s.clock.on_sleep(move |_| cancel.cancel());
    let crawl = s.crawl(1);
    let e = s.send_with(&crawl, &control).await.unwrap_err();
    assert!(matches!(e, SendError::Cancelled));
    let uploads = s.mock.uploads();
    assert_eq!((uploads.len(), uploads[0].state.as_str()), (1, "aborted"));
}

// spec: CLOUD-012
#[tokio::test]
async fn cancelling_after_the_confirmed_end_shows_the_upload_as_transferred() {
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::LostCompleteResponse);
    let control = Control::default();
    let cancel = control.clone();
    s.clock.on_sleep(move |_| cancel.cancel());
    let outcome = s.send_with(&s.crawl(1), &control).await.unwrap();
    assert!(matches!(&outcome, SendOutcome::Sent(e) if e.counted));
    assert_eq!(Standing::of(outcome.entry(), None), Standing::Transferred);
    assert_eq!(s.used(), 4);
    assert_eq!(s.temp_files(), [""; 0]);
}

// spec: CLOUD-012
#[tokio::test]
async fn an_abort_without_network_is_reported_at_the_next_contact() {
    let s = Setup::new().await;
    s.mock.set_scenario(Scenario::DropAfterHalf);
    let control = Control::default();
    let cancel = control.clone();
    s.clock.on_sleep(move |_| cancel.cancel());
    let crawl = s.crawl(1);
    let e = s.send_with(&crawl, &control).await.unwrap_err();
    assert!(matches!(e, SendError::Cancelled));
    assert_eq!(s.temp_files(), [""; 0]);
    assert!(s.entries(&crawl)[0].abort_pending);
    assert_eq!(s.mock.uploads()[0].state, "announced");

    // Ein anderes Konto erfährt nichts davon.
    s.mock.set_scenario(Scenario::Ok);
    let before = s.mock.requests().len();
    s.evnxt
        .poll(&s.connect(mock::KEY_OTHER), mock::ACCOUNT_OTHER)
        .await
        .unwrap();
    assert_eq!(s.mock.requests().len(), before);

    s.restarted()
        .poll(&s.connect(mock::KEY_GOOD), GOOD)
        .await
        .unwrap();
    assert_eq!(s.mock.uploads()[0].state, "aborted");
    let entry = s.entries(&crawl).remove(0);
    assert!(!entry.abort_pending);
    assert_eq!(Standing::of(&entry, None), Standing::Aborted);
}

// ---------------------------------------------------------------------------------------------------------------
// CLOUD-012: Absturz, Fortsetzen, Sperren

// spec: CLOUD-012
#[tokio::test]
async fn after_a_crash_only_the_missing_parts_are_sent() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    killed_after(&s, &crawl, 2).await;
    let confirmed = s.mock.uploads()[0].parts.len();
    let sent_before = s.parts_sent().len();

    let restarted = s.restarted();
    let resumable = restarted.tidy().unwrap();
    assert_eq!(resumable.len(), 1);
    assert_eq!(resumable[0].crawl_id(), crawl.id);
    assert_eq!(Standing::of(&resumable[0], None), Standing::Halted);
    let outcome = restarted
        .resume(
            &s.connect(mock::KEY_GOOD),
            resume_order(&crawl),
            &Control::default(),
        )
        .await
        .unwrap();
    let total = s.mock.upload(&upload_id(&outcome)).unwrap().parts.len();
    assert_eq!(s.parts_sent().len() - sent_before, total - confirmed);
    assert_eq!((s.mock.uploads().len(), s.used()), (1, 4));
    assert_eq!(s.temp_files(), [""; 0]);
    assert!(restarted.tidy().unwrap().is_empty());
}

// spec: CLOUD-012
#[tokio::test]
async fn a_changed_copy_is_not_continued() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    killed_after(&s, &crawl, 1).await;
    let package = s.entries(&crawl)[0].package.clone().unwrap();
    let mut bytes = std::fs::read(&package).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&package, bytes).unwrap();
    let sent = s.parts_sent().len();

    let result = s.resume(mock::KEY_GOOD, &crawl).await;
    assert!(matches!(result, Err(SendError::CopyLost)), "{result:?}");
    assert_eq!(s.parts_sent().len(), sent);
    assert_eq!(s.temp_files(), [""; 0]);
    assert_eq!(s.mock.uploads()[0].state, "aborted");
    let result = s.resume(mock::KEY_GOOD, &crawl).await;
    assert!(matches!(result, Err(SendError::NothingToResume)));
}

// spec: CLOUD-012
#[tokio::test]
async fn a_lost_copy_is_rebuilt_when_the_order_allows_it() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    killed_after(&s, &crawl, 1).await;
    std::fs::remove_file(s.entries(&crawl)[0].package.as_ref().unwrap()).unwrap();
    let mut resume = resume_order(&crawl);
    resume.rebuild = Some(order(&crawl));
    let outcome = s
        .evnxt
        .resume(&s.connect(mock::KEY_GOOD), resume, &Control::default())
        .await
        .unwrap();
    assert!(matches!(outcome, SendOutcome::Sent(_)));
    assert_eq!(s.used(), 4);
    assert_eq!(s.mock.uploads()[0].state, "aborted");
}

// spec: CLOUD-012
#[tokio::test]
async fn an_upload_confirmed_before_the_crash_is_finished_without_sending() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    s.mock.set_scenario(Scenario::LostCompleteResponse);
    // Der Prozess endet, nachdem der Dienst bestätigt hat und bevor die Antwort ankam.
    {
        let connection = s.connect(mock::KEY_GOOD);
        let control = Control::default();
        let stop = Arc::new(tokio::sync::Notify::new());
        let signal = stop.clone();
        s.clock.on_sleep(move |_| signal.notify_one());
        tokio::select! {
            biased;
            () = stop.notified() => {}
            r = s.evnxt.send(&connection, order(&crawl), &control) => panic!("{r:?}"),
        }
    }
    let sent = s.parts_sent().len();
    let outcome = s.resume(mock::KEY_GOOD, &crawl).await.unwrap();
    assert!(outcome.entry().counted);
    assert_eq!((s.parts_sent().len(), s.used()), (sent, 4));
    assert_eq!(s.temp_files(), [""; 0]);
}

// spec: CLOUD-012
#[tokio::test]
async fn leftovers_disappear_after_a_day_or_when_nobody_knows_them() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    killed_after(&s, &crawl, 1).await;
    let temp = s.dir.path().join(".evnxt").join("tmp");
    let orphan = s.crawl(2);
    std::fs::write(
        temp.join(format!("{}.ospider.zst.snapshot", orphan.id)),
        "Rest",
    )
    .unwrap();

    s.clock.advance(secs(24 * 3600 - 60));
    assert_eq!(s.restarted().tidy().unwrap().len(), 1);
    assert_eq!(s.temp_files().len(), 1, "Rest eines Baus entfernt");
    s.clock.advance(secs(60));
    assert!(s.restarted().tidy().unwrap().is_empty());
    assert_eq!(s.temp_files(), [""; 0]);
    let entry = s.entries(&crawl).remove(0);
    assert_eq!(Standing::of(&entry, None), Standing::Expired);
}

// spec: CLOUD-012
#[tokio::test]
async fn one_crawl_is_sent_once_even_from_two_processes() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let (other, connection) = (s.restarted(), s.connect(mock::KEY_GOOD));
    let (a, b) = (Control::default(), Control::default());
    let (first, second) = tokio::join!(
        s.evnxt.send(&connection, order(&crawl), &a),
        other.send(&connection, order(&crawl), &b),
    );
    let results = [first, second];
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(results
        .iter()
        .any(|r| matches!(r, Err(SendError::AlreadySending))));
    assert_eq!((s.mock.uploads().len(), s.used()), (1, 4));
}

// spec: CLOUD-012
#[tokio::test]
async fn two_crawls_of_one_account_run_one_after_the_other() {
    let s = Setup::new().await;
    let (one, two) = (s.crawl(1), s.crawl(2));
    let (other, connection) = (s.restarted(), s.connect(mock::KEY_GOOD));
    let (a, b) = (Control::default(), Control::default());
    let (first, second) = tokio::join!(
        s.evnxt.send(&connection, order(&one), &a),
        other.send(&connection, order(&two), &b),
    );
    first.unwrap();
    second.unwrap();
    let order: Vec<String> = s
        .mock
        .requests()
        .into_iter()
        .filter_map(|r| r.upload_id)
        .collect();
    let mut runs = order.clone();
    runs.dedup();
    assert_eq!(runs.len(), 2, "verschränkt: {order:?}");
    assert_eq!(s.used(), 5);
}

// spec: CLOUD-015
#[tokio::test]
async fn waiting_for_a_busy_account_ends_after_the_given_time() {
    let s = Setup::new().await;
    let (one, two) = (s.crawl(1), s.crawl(2));
    let (other, connection) = (s.restarted(), s.connect(mock::KEY_GOOD));
    // Die erste Übertragung kommt während des Tests nicht voran und hält das Konto.
    s.mock.set_scenario(Scenario::SlowPart);
    s.mock.set_slow_part(1, secs(3600));
    let first = Control::default();
    let mut limited = order(&two);
    limited.max_halt = Some(secs(600));
    let waiting = async {
        while s.mock.count(Endpoint::Part) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let before = s.clock.slept().len();
        let result = other
            .send(&connection, limited.clone(), &Control::default())
            .await;
        let slept = s.clock.slept()[before..].to_vec();
        first.cancel();
        (result, slept)
    };
    let (ended, (result, slept)) =
        tokio::join!(s.evnxt.send(&connection, order(&one), &first), waiting);
    assert!(matches!(ended, Err(SendError::Cancelled)), "{ended:?}");
    let e = result.unwrap_err();
    assert!(matches!(e, SendError::AccountBusy), "{e}");
    assert_eq!(e.code(), "account_busy");
    assert_eq!(slept.iter().sum::<Duration>(), secs(600));
    assert!(s.entries(&two).is_empty() && s.temp_files().is_empty());
    assert_eq!(s.mock.count(Endpoint::Announce), 1);

    s.mock.set_scenario(Scenario::Ok);
    other
        .send(&connection, limited, &Control::default())
        .await
        .unwrap();
}

// spec: CLOUD-012
#[tokio::test]
async fn discarding_removes_the_copy_and_tells_the_service() {
    let s = Setup::new().await;
    let (one, two) = (s.crawl(1), s.crawl(2));
    killed_after(&s, &one, 1).await;
    let connection = s.connect(mock::KEY_GOOD);
    let result = s
        .evnxt
        .discard(Some(&connection), &one.id, None)
        .await
        .unwrap();
    assert_eq!(result, Discarded::Done);
    assert_eq!(s.mock.uploads()[0].state, "aborted");
    assert_eq!(s.temp_files(), [""; 0]);

    // Ohne Verbindung folgt die Meldung mit dem nächsten Senden.
    s.mock.set_scenario(Scenario::RevokedMidway);
    halted(s.send(&two).await);
    s.evnxt
        .discard(None, &two.id, Some(mock::SITE_EXAMPLE))
        .await
        .unwrap();
    assert_eq!(s.temp_files(), [""; 0]);
    assert_eq!(s.mock.uploads()[1].state, "announced");
    s.evnxt
        .send(
            &s.connect(mock::KEY_GOOD_NEW),
            order(&s.crawl(3)),
            &Control::default(),
        )
        .await
        .unwrap();
    assert_eq!(s.mock.uploads()[1].state, "aborted");
}

// ---------------------------------------------------------------------------------------------------------------
// CLOUD-014

// spec: CLOUD-014
#[tokio::test]
async fn unchanged_content_points_to_the_existing_upload() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let id = upload_id(&s.send(&crawl).await.unwrap());
    let bytes = s.mock.crawl_bytes();
    s.clock.advance(secs(60));
    let again = s.send(&crawl).await.unwrap();
    assert!(matches!(&again, SendOutcome::AlreadyThere(_)));
    assert_eq!(upload_id(&again), id);
    assert_eq!((s.mock.crawl_bytes(), s.used()), (bytes, 4));
    assert_eq!(s.entries(&crawl).len(), 1);
    assert_eq!(s.temp_files(), [""; 0]);

    // In evnxt gelöscht: Der Verlauf merkt es, der Crawl wird neu angenommen.
    s.mock.remove_upload(&id);
    s.clock.advance(secs(60));
    let new = s.send(&crawl).await.unwrap();
    assert!(matches!(&new, SendOutcome::Sent(_)));
    assert_ne!(upload_id(&new), id);
    assert_eq!(s.used(), 4, "nicht noch einmal gezählt");
}

// spec: CLOUD-014
#[tokio::test]
async fn an_upload_from_another_computer_is_adopted() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let id = upload_id(&s.send(&crawl).await.unwrap());
    s.ready(&id);
    let bytes = s.mock.crawl_bytes();

    let elsewhere = tempfile::tempdir().unwrap();
    let other = s.restarted_at(elsewhere.path());
    let mut order = order(&crawl);
    order.consent = ConsentSource::ThisCall;
    let outcome = other
        .send(&s.connect(mock::KEY_GOOD), order, &Control::default())
        .await
        .unwrap();
    assert!(matches!(&outcome, SendOutcome::AlreadyThere(_)));
    assert_eq!(upload_id(&outcome), id);
    assert_eq!(s.mock.crawl_bytes(), bytes);
    let entry = other.journal().for_crawl(&crawl.id).unwrap().remove(0);
    assert_eq!(Standing::of(&entry, None), Standing::Ready);
    assert!(entry.report_url.is_some() && entry.package.is_none());
}

// spec: CLOUD-014
#[tokio::test]
async fn a_new_version_replaces_the_old_one_without_counting_even_without_quota() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let connection = s.connect(mock::KEY_GOOD);
    let old = upload_id(&s.send(&crawl).await.unwrap());
    s.ready(&old);
    s.clock.advance(secs(30));
    s.evnxt.poll(&connection, GOOD).await.unwrap();
    s.mock.edit_account(GOOD, |a| {
        a.websites[0].quota.as_mut().unwrap().used = 100;
    });

    crawl.set_html(&noise(99));
    let new = upload_id(&s.send(&crawl).await.unwrap());
    assert_ne!(new, old);
    assert_eq!(s.used(), 100, "zählt nicht erneut");
    let history = s.evnxt.journal().history().unwrap();
    assert_eq!(history.len(), 1, "ein Eintrag je Crawl");
    assert_eq!(history[0].current.upload_id.as_deref(), Some(&*new));
    assert_eq!(
        history[0]
            .previous_ready
            .as_ref()
            .and_then(|e| e.upload_id.as_deref()),
        Some(&*old)
    );

    // Gescheiterte Verarbeitung: Die vorige Auswertung bleibt erreichbar.
    s.mock.set_failed(&new, "processing_failed", "Leider nicht");
    s.clock.advance(secs(30));
    s.evnxt.poll(&connection, GOOD).await.unwrap();
    let history = s.evnxt.journal().history().unwrap();
    assert_eq!(Standing::of(&history[0].current, None), Standing::Failed);
    assert_eq!(history[0].current.detail.as_deref(), Some("Leider nicht"));
    assert!(history[0].previous_ready.is_some());

    // Die nächste Fassung wird bereit; die alte steht danach als „nicht mehr in evnxt“ da.
    crawl.set_html(&noise(100));
    let third = upload_id(&s.send(&crawl).await.unwrap());
    s.ready(&third);
    s.clock.advance(secs(30));
    s.evnxt.poll(&connection, GOOD).await.unwrap();
    let entry = |id: &str| {
        s.entries(&crawl)
            .into_iter()
            .find(|e| e.upload_id.as_deref() == Some(id))
            .unwrap()
    };
    assert_eq!(Standing::of(&entry(&third), None), Standing::Ready);
    assert_eq!(Standing::of(&entry(&old), None), Standing::Gone);
}

// spec: CLOUD-014
#[tokio::test]
async fn a_cancelled_new_version_does_not_hide_the_uploaded_one() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let id = upload_id(&s.send(&crawl).await.unwrap());
    crawl.set_html(&noise(99));
    s.send_with(&crawl, &cancel_in(Phase::Transfer))
        .await
        .unwrap_err();
    let history = s.evnxt.journal().history().unwrap();
    assert_eq!(history[0].current.upload_id.as_deref(), Some(&*id));
}

// ---------------------------------------------------------------------------------------------------------------
// CLOUD-013

// spec: CLOUD-013
#[tokio::test]
async fn watching_asks_every_thirty_seconds_until_the_end_state() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let id = upload_id(&s.send(&crawl).await.unwrap());
    let connection = s.connect(mock::KEY_GOOD);
    let times: Arc<Mutex<Vec<(Duration, usize)>>> = Arc::default();
    let (mock, log, clock) = (s.mock.clone(), times.clone(), s.clock.clone());
    let watched = id.clone();
    let mut rounds = 0;
    s.clock.on_sleep(move |_| {
        rounds += 1;
        match rounds {
            2 => mock.set_state(&watched, "processing"),
            3 => mock.set_state(&watched, "etwas_neues"),
            4 => mock.set_state(&watched, "ready"),
            _ => {}
        }
        log.lock()
            .unwrap()
            .push((clock.monotonic(), mock.count(Endpoint::Status)));
    });
    let seen: Mutex<Vec<UploadState>> = Mutex::default();
    let end = s
        .evnxt
        .watch(&connection, GOOD, &Control::default(), |changed| {
            assert_eq!(changed, [crawl.id]);
            seen.lock()
                .unwrap()
                .push(s.entries(&crawl)[0].state.clone().unwrap());
        })
        .await
        .unwrap();
    assert_eq!(end, WatchEnd::Idle);
    assert_eq!(
        *seen.lock().unwrap(),
        [
            UploadState::Processing,
            UploadState::Unknown("etwas_neues".into()),
            UploadState::Ready
        ]
    );
    // Zwischen zwei Abfragen liegen mindestens 30 s, schon ab dem Abschluss.
    let times = times.lock().unwrap().clone();
    assert_eq!(times[0].1, 0, "nicht sofort nach dem Senden");
    for pair in times.windows(2) {
        assert!(pair[1].1 - pair[0].1 <= 1);
        assert!(pair[1].0 - pair[0].0 >= secs(30));
    }
    let asked = s.mock.requests().len();
    s.clock.advance(secs(3600));
    s.evnxt.poll(&connection, GOOD).await.unwrap();
    assert_eq!(s.mock.requests().len(), asked, "Endzustand");
}

// spec: CLOUD-013
#[tokio::test]
async fn polling_stops_on_a_revoked_key_and_ignores_other_accounts() {
    let s = Setup::new().await;
    s.send(&s.crawl(1)).await.unwrap();
    s.clock.advance(secs(30));
    let before = s.mock.requests().len();
    let end = s
        .evnxt
        .watch(
            &s.connect(mock::KEY_OTHER),
            mock::ACCOUNT_OTHER,
            &Control::default(),
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(end, WatchEnd::Idle);
    assert_eq!(s.mock.requests().len(), before);

    s.mock.revoke(mock::KEY_GOOD);
    let end = s
        .evnxt
        .watch(
            &s.connect(mock::KEY_GOOD),
            GOOD,
            &Control::default(),
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(end, WatchEnd::Halted(HaltReason::KeyInvalid));
    assert_eq!(s.mock.requests().len(), before + 1);
}

// spec: CLOUD-013
#[tokio::test]
async fn a_removed_upload_is_gone_but_a_silent_service_changes_nothing() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    let id = upload_id(&s.send(&crawl).await.unwrap());
    let connection = s.connect(mock::KEY_GOOD);
    s.mock.set_scenario(Scenario::ServiceOff);
    s.clock.advance(secs(30));
    let report = s.evnxt.poll(&connection, GOOD).await.unwrap();
    assert_eq!((report.open, report.changed.len()), (1, 0));

    s.mock.set_scenario(Scenario::Ok);
    s.mock.remove_upload(&id);
    s.clock.advance(secs(30));
    let report = s.evnxt.poll(&connection, GOOD).await.unwrap();
    assert_eq!((report.open, report.changed), (0, vec![crawl.id]));
    assert_eq!(Standing::of(&s.entries(&crawl)[0], None), Standing::Gone);
}

// spec: CLOUD-001
#[tokio::test]
async fn the_key_is_in_no_file_and_no_message_of_the_flow() {
    let s = Setup::new().await;
    let crawl = s.crawl(1);
    killed_after(&s, &crawl, 1).await;
    s.mock.set_scenario(Scenario::EchoKey);
    let result = s.resume(mock::KEY_GOOD, &crawl).await;
    let text = format!("{result:?} {:?} {:?}", s.evnxt, s.entries(&crawl));
    assert!(!text.contains(mock::KEY_GOOD), "{text}");
    let mut dirs = vec![s.dir.path().to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let key = mock::KEY_GOOD.as_bytes();
            assert!(!bytes.windows(key.len()).any(|w| w == key), "{path:?}");
        }
    }
}

// spec: CLOUD-011
// spec: CLOUD-018
#[tokio::test]
async fn an_older_file_is_sent_in_the_current_schema_and_stays_as_it_is() {
    let s = Setup::new().await;
    let path = s.dir.path().join("alt.ospider");
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/crawl-files/schema-v6-html.ospider");
    std::fs::copy(fixture, &path).unwrap();
    let before = std::fs::read(&path).unwrap();
    s.mock
        .edit_account(GOOD, |a| a.websites[0].domain = "html.test".into());
    let seen = os_integrations::evnxt::rules::inspect(&path, s.clock.as_ref()).unwrap();
    assert_eq!(seen.assessment, os_store::share::Assessment::Sendable);
    let crawl = Crawl {
        path: path.clone(),
        id: seen.facts.crawl_id,
    };
    let mut order = order(&crawl);
    order.confirmed.insert(Confirmation::PrivateAddress);
    s.evnxt
        .send(&s.connect(mock::KEY_GOOD), order, &Control::default())
        .await
        .unwrap();
    assert_eq!(
        s.mock.uploads()[0].request["manifest"]["schema_version"],
        os_store::SCHEMA_VERSION
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

// ---------------------------------------------------------------------------------------------------------------
// CLOUD-013: je Crawl und Website

/// Crawl, der zu `example.org` und zu `shop.example.org` passt, und der Auftrag für die zweite Website.
fn for_two_websites(s: &Setup) -> (Crawl, os_integrations::evnxt::SendOrder) {
    let crawl = Crawl::new(s.dir.path(), 1, "https://shop.example.org/");
    let mut shop = order(&crawl);
    shop.website_id = mock::SITE_SHOP.into();
    (crawl, shop)
}

/// Stand und Upload-Kennung einer Website im Verlauf.
fn in_history(s: &Setup, website: &str) -> (Standing, String) {
    let history = s.evnxt.journal().history().unwrap();
    let mut found = history.iter().filter(|h| h.current.website_id == website);
    let h = found.next().unwrap();
    assert!(found.next().is_none(), "ein Eintrag je Website");
    (
        Standing::of(&h.current, None),
        h.current.upload_id.clone().unwrap(),
    )
}

// spec: CLOUD-013
// spec: CLOUD-014
#[tokio::test]
async fn one_crawl_at_two_websites_has_two_independent_entries() {
    let s = Setup::new().await;
    let (crawl, shop) = for_two_websites(&s);
    let connection = s.connect(mock::KEY_GOOD);
    let used =
        || [mock::SITE_EXAMPLE, mock::SITE_SHOP].map(|site| s.mock.used(GOOD, site).unwrap());
    let a = upload_id(&s.send(&crawl).await.unwrap());
    let sent = s
        .evnxt
        .send(&connection, shop, &Control::default())
        .await
        .unwrap();
    assert!(matches!(&sent, SendOutcome::Sent(_)), "eigener Upload");
    let b = upload_id(&sent);
    assert_eq!(used(), [4, 4], "zählt an jeder Website");

    // Beide werden abgefragt, jeder einmal, und beide Auswertungen sind erreichbar.
    s.ready(&a);
    s.ready(&b);
    s.clock.advance(secs(30));
    let asked = s.mock.count(Endpoint::Status);
    s.evnxt.poll(&connection, GOOD).await.unwrap();
    assert_eq!(s.mock.count(Endpoint::Status), asked + 2);
    assert_eq!(in_history(&s, mock::SITE_EXAMPLE), (Standing::Ready, a));
    let shop_entry = (Standing::Ready, b);
    assert_eq!(in_history(&s, mock::SITE_SHOP), shop_entry);

    // Eine neue Fassung an A ändert nur A.
    crawl.set_html(&noise(99));
    let newer = upload_id(&s.send(&crawl).await.unwrap());
    s.ready(&newer);
    s.clock.advance(secs(30));
    s.evnxt.poll(&connection, GOOD).await.unwrap();
    assert_eq!(in_history(&s, mock::SITE_EXAMPLE), (Standing::Ready, newer));
    assert_eq!(in_history(&s, mock::SITE_SHOP), shop_entry);
    assert_eq!(used(), [4, 4]);
}

// spec: CLOUD-013
#[tokio::test]
async fn when_every_version_fails_only_that_website_is_uncounted() {
    let s = Setup::new().await;
    let (crawl, shop) = for_two_websites(&s);
    let connection = s.connect(mock::KEY_GOOD);
    let first = upload_id(&s.send(&crawl).await.unwrap());
    crawl.set_html(&noise(99));
    let second = upload_id(&s.send(&crawl).await.unwrap());
    s.evnxt
        .send(&connection, shop.clone(), &Control::default())
        .await
        .unwrap();
    let counted = |site: &str| s.evnxt.journal().is_counted(GOOD, site, &crawl.id).unwrap();
    s.mock.set_failed(&second, "processing_failed", "");
    s.clock.advance(secs(30));
    s.evnxt.poll(&connection, GOOD).await.unwrap();
    assert!(counted(mock::SITE_EXAMPLE), "die erste Fassung zählt noch");
    s.mock.set_failed(&first, "processing_failed", "");
    s.clock.advance(secs(30));
    s.evnxt.poll(&connection, GOOD).await.unwrap();
    assert!(!counted(mock::SITE_EXAMPLE));
    assert!(counted(mock::SITE_SHOP));
    assert_eq!(s.used(), 3, "der Dienst zählt ebenso");

    // Bei verbrauchtem Kontingent sperrt die Vorprüfung jetzt A, aber nicht B.
    s.mock.edit_account(GOOD, |a| {
        for site in &mut a.websites {
            site.quota.as_mut().unwrap().used = 100;
        }
    });
    crawl.set_html(&noise(100));
    let announced = s.mock.count(Endpoint::Announce);
    let e = s.send(&crawl).await.unwrap_err();
    assert_eq!(e.code(), "quota_exhausted");
    assert_eq!(s.mock.count(Endpoint::Announce), announced);
    s.evnxt
        .send(&connection, shop, &Control::default())
        .await
        .unwrap();
}

// spec: CLOUD-013
// spec: CLOUD-012
#[tokio::test]
async fn halted_uploads_to_two_websites_are_resumed_and_discarded_separately() {
    let s = Setup::new().await;
    let (crawl, shop) = for_two_websites(&s);
    let connection = s.connect(mock::KEY_GOOD);
    let refuse = || {
        s.mock
            .fail_next(Endpoint::Part, 401, "unauthenticated", "", json!({}))
    };
    refuse();
    halted(s.send(&crawl).await);
    refuse();
    halted(
        s.evnxt
            .send(&connection, shop.clone(), &Control::default())
            .await,
    );
    assert_eq!(s.temp_files().len(), 2, "eigene Kopie je Website");
    assert_eq!(s.restarted().tidy().unwrap().len(), 2);

    // Neu senden an B verwirft nur den angefangenen Upload an B.
    refuse();
    halted(s.evnxt.send(&connection, shop, &Control::default()).await);
    let states: Vec<_> = s.mock.uploads().into_iter().map(|u| u.state).collect();
    assert_eq!(states, ["announced", "aborted", "announced"]);

    // Fortgesetzt wird der Upload der genannten Website, nicht der jüngste.
    let outcome = s.resume(mock::KEY_GOOD, &crawl).await.unwrap();
    assert_eq!(outcome.entry().website_id, mock::SITE_EXAMPLE);
    assert_eq!(upload_id(&outcome), s.mock.uploads()[0].id);
    assert_eq!(s.temp_files().len(), 1);
    assert_eq!(in_history(&s, mock::SITE_SHOP).0, Standing::Halted);

    let discard = |site| s.evnxt.discard(Some(&connection), &crawl.id, Some(site));
    assert_eq!(discard(mock::SITE_EXAMPLE).await.unwrap(), Discarded::Done);
    assert_eq!(s.temp_files().len(), 1, "andere Website unberührt");
    assert_eq!(discard(mock::SITE_SHOP).await.unwrap(), Discarded::Done);
    assert_eq!(s.temp_files(), [""; 0]);
    assert_eq!(in_history(&s, mock::SITE_SHOP).0, Standing::Aborted);
    assert_eq!(in_history(&s, mock::SITE_EXAMPLE).0, Standing::Transferred);
}

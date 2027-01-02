//! Unabhängige Abnahmetests zu EV-03: Sendeablauf an evnxt (CLOUD-010, CLOUD-012, CLOUD-014, CLOUD-017), gegen einen eigenen
//! Testserver nach Abschnitt F. Erwartungen aus `docs/spec/12-evnxt.md`.
// acceptance: independent

mod acceptance_ev03_support;
use acceptance_ev03_support::*;

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use os_integrations::evnxt::{
    ConsentSource, Control, Discarded, Environment, Evnxt, HaltReason, Phase, SendError,
    SendOutcome,
};
use os_model::evnxt::UploadState;
use os_model::Clock;
use os_store::share::{build_copy, CopyRequest, ShareError};
use os_testsite::mocks::evnxt::sha256_hex;
use serde_json::json;

const MIN: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------------------------------------------
// Der gute Fall, Feld für Feld

// spec: CLOUD-010
// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_completed_crawl_arrives_exactly_as_announced() {
    let w = World::new().await;
    let original = std::fs::read(&w.file).unwrap();
    let (control, log) = watching(|_| false);
    let outcome = w.send_order(w.order(), &control).await.unwrap();
    assert!(matches!(outcome, SendOutcome::Sent(_)), "{outcome:?}");
    w.assert_delivered_once();
    assert_eq!(std::fs::read(&w.file).unwrap(), original, "Original");

    let upload = w.server.completed().remove(0);
    assert_eq!(upload.website, SITE);
    let request = &upload.request;
    assert_eq!(request["encoding"], "zstd");
    assert_eq!(request["scope"], "evnxt");
    let unpacked = os_store::read_api::decode_page_body("zstd", &upload.file(), 1 << 30).unwrap();
    assert_eq!(request["unpacked_bytes"], unpacked.len());

    // Die empfangene Datei nennt dieselben Werte wie die Anmeldung.
    let received = w.dir.path().join("empfangen.ospider");
    std::fs::write(&received, &unpacked).unwrap();
    let crawl = os_store::CrawlFile::open(&received, os_store::OpenMode::ReadOnly).unwrap();
    let manifest: std::collections::BTreeMap<_, _> =
        crawl.manifest().unwrap().into_iter().collect();
    let of_file = |key: &str| manifest[key].clone().unwrap();
    let sent = &request["manifest"];
    for key in ["format", "crawl_id", "start_url", "state"] {
        assert_eq!(sent[key], of_file(key), "{key}");
    }
    for (key, source) in [
        ("read_api_version", "read_api_version"),
        ("schema_version", "schema_version"),
        ("url_count", "urls_total"),
    ] {
        assert_eq!(sent[key].as_u64().unwrap().to_string(), of_file(source));
    }
    assert_eq!(sent["app_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(sent["crawl_id"], w.crawl_id.to_string());
    assert!(sent["final_url"].is_null());
    // Zeitpunkte: ISO 8601 mit Offset.
    for (key, start) in [
        ("started_at", "2026-12-01T10:00:01"),
        ("finished_at", "2026-12-01T10:05:02"),
    ] {
        let value = sent[key].as_str().unwrap();
        assert!(
            value.starts_with(start) && (value.ends_with('Z') || value.ends_with("+00:00")),
            "{key} = {value}"
        );
    }
    for private in ["Vertraulich", "a.ospider"] {
        assert!(!request.to_string().contains(private));
        assert!(
            !unpacked
                .windows(private.len())
                .any(|x| x == private.as_bytes()),
            "{private} in der Datei"
        );
    }

    // Reihenfolge der Anfragen: Konto, Anmeldung, Teile, Abschluss.
    let order: Vec<Ep> = w.server.book().requests.iter().map(|r| r.ep).collect();
    let parts = upload.parts.len();
    assert!(parts >= 5, "{parts}");
    let mut expected = vec![Ep::Account, Ep::Announce];
    expected.extend(vec![Ep::Part; parts]);
    expected.push(Ep::Complete);
    assert_eq!(order, expected);
    assert_eq!(
        phases(&log),
        [
            Phase::Preflight,
            Phase::Copy,
            Phase::Checksum,
            Phase::Announce,
            Phase::Transfer,
            Phase::Complete
        ]
    );
    let entry = outcome.entry();
    assert_eq!(entry.upload_id.as_deref(), Some("up-1"));
    assert_eq!(entry.state, Some(UploadState::Received));
    assert_eq!(entry.package, None);
}

// spec: CLOUD-010
// acceptance: independent
// `final_url` ist die Adresse am Ende der Weiterleitung; sie genügt für die Zuordnung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirected_start_url_is_announced_with_its_target() {
    let w = World::with(Recipe {
        start_url: "https://alt-firma.de/".into(),
        sql: "UPDATE urls SET redirect_url='https://alt-firma.de/b', redirect_type='http', status_code=301 WHERE id=1;
              UPDATE urls SET redirect_url='https://www.example.org/', redirect_type='http', status_code=301 WHERE id=2;"
            .into(),
        ..Recipe::default()
    })
    .await;
    w.send().await.unwrap();
    w.assert_delivered_once();
    let manifest = w.server.completed()[0].request["manifest"].clone();
    assert_eq!(manifest["start_url"], "https://alt-firma.de/");
    assert_eq!(manifest["final_url"], "https://www.example.org/");
}

// ---------------------------------------------------------------------------------------------------------------
// Einwilligung (CLOUD-017)

// spec: CLOUD-017
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_consent_nothing_is_sent() {
    let w = World::new().await;
    let consent = w.evnxt.consent().clone();
    consent.withdraw(ACCOUNT).unwrap();
    assert!(matches!(w.send().await, Err(SendError::ConsentMissing)));
    // Die Einwilligung eines anderen Kontos zählt nicht.
    consent.grant(OTHER_ACCOUNT, w.clock.now()).unwrap();
    assert!(matches!(w.send().await, Err(SendError::ConsentMissing)));
    assert_eq!(w.server.total(), 0, "Anfragen ohne Einwilligung");
    assert_eq!(w.builds.load(Ordering::SeqCst), 0);
    w.assert_no_leftovers();

    // Nur für diesen Aufruf: sendet und hinterlässt keine Einwilligung.
    let mut order = w.order();
    order.consent = ConsentSource::ThisCall;
    w.send_order(order, &Control::default()).await.unwrap();
    assert!(!w.reopen().consent().is_granted(ACCOUNT));
    let before = w.server.total();
    assert!(matches!(w.send().await, Err(SendError::ConsentMissing)));
    assert_eq!(w.server.total(), before);
}

// spec: CLOUD-017
// acceptance: independent
// Zurückgenommen während der Übertragung, auch aus einem anderen Prozess: kein weiterer Teil, Abbruch gemeldet, aufgeräumt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn withdrawing_consent_stops_a_running_transfer() {
    let w = Arc::new(World::new().await);
    w.server.fault(1, Act::PauseAfter, |_, s| s.part == 2);
    let task = tokio::spawn({
        let w = w.clone();
        async move { w.send().await }
    });
    w.server.paused().await;
    w.reopen().consent().withdraw(ACCOUNT).unwrap();
    w.server.release();
    let result = task.await.unwrap();
    assert!(
        matches!(result, Err(SendError::ConsentMissing)),
        "{result:?}"
    );
    assert_eq!(w.server.count(Ep::Part), 2);
    assert_eq!(w.server.book().uploads[0].state, "aborted");
    assert_eq!(w.used(), 0);
    w.assert_no_leftovers();
}

// spec: CLOUD-017
// acceptance: independent
// Auch das Fortsetzen verlangt die Einwilligung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resuming_needs_consent_too() {
    let w = World::new().await;
    w.halted().await;
    w.evnxt.consent().withdraw(ACCOUNT).unwrap();
    let before = w.server.total();
    let result = within(
        w.evnxt
            .resume(&w.connect(KEY), w.resume_order(), &Control::default()),
    )
    .await;
    assert!(
        matches!(result, Err(SendError::ConsentMissing)),
        "{result:?}"
    );
    assert_eq!(w.server.total(), before);
}

// ---------------------------------------------------------------------------------------------------------------
// Vorprüfungen (CLOUD-010)

// spec: CLOUD-010
// spec: CLOUD-018
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unsendable_crawls_cause_no_request() {
    for sql in [
        "UPDATE crawl_meta SET value='Running' WHERE key='state'",
        "UPDATE crawl_meta SET value='Paused' WHERE key='state'",
        "UPDATE crawl_meta SET value='Incomplete' WHERE key='state'",
        "UPDATE crawl_meta SET value='Failed' WHERE key='state'",
        "UPDATE crawl_meta SET value='list' WHERE key='mode'",
        "DELETE FROM page_html",
        "DELETE FROM http_headers",
    ] {
        let w = World::with(Recipe {
            sql: sql.into(),
            ..Recipe::default()
        })
        .await;
        let result = w.send().await;
        assert!(
            matches!(result, Err(SendError::NotSendable(_))),
            "{sql}: {result:?}"
        );
        assert_eq!(w.server.count(Ep::Announce), 0, "{sql}");
        assert_eq!(w.server.count(Ep::Part), 0, "{sql}");
        assert_eq!(w.builds.load(Ordering::SeqCst), 0, "{sql}");
        w.assert_no_leftovers();
    }
}

// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_matching_and_enabled_website_is_accepted() {
    for (domain, allowed) in [
        ("notexample.org", true),
        ("shop.example.org", true),
        ("example.org.evil.de", true),
        ("org", true),
        ("example.org", false),
    ] {
        let w = World::new().await;
        {
            let mut book = w.server.book();
            book.sites[0].domain = domain.into();
            book.sites[0].allowed = allowed;
        }
        let result = w.send().await;
        // `org` ist formal eine Oberdomain; der Vergleich an der Punktgrenze passt.
        if domain == "org" {
            result.unwrap();
            continue;
        }
        let expected = match allowed {
            true => matches!(result, Err(SendError::WebsiteMismatch)),
            false => matches!(result, Err(SendError::WebsiteLocked)),
        };
        assert!(expected, "{domain}: {result:?}");
        assert_eq!(w.server.total(), 1, "{domain}: nur F1");
        assert_eq!(w.builds.load(Ordering::SeqCst), 0);
        w.assert_no_leftovers();
    }
    let w = World::new().await;
    let mut order = w.order();
    order.website_id = "website-unbekannt".into();
    let result = w.send_order(order, &Control::default()).await;
    assert!(
        matches!(result, Err(SendError::WebsiteUnknown)),
        "{result:?}"
    );
    assert_eq!(w.server.total(), 1);
}

// spec: CLOUD-010
// spec: CLOUD-012
// acceptance: independent
// Kontingent: beim Öffnen verbraucht → keine Kopie; erst bei der Anmeldung → dieselbe Meldung, keine Wiederholung, nichts übertragen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exhausted_quota_is_caught_at_both_checks() {
    let w = World::new().await;
    w.server.book().sites[0].quota = Some((10, 10));
    let first = w.send().await.unwrap_err();
    assert_eq!(w.builds.load(Ordering::SeqCst), 0, "keine Kopie");
    assert_eq!(w.server.total(), 1);
    w.assert_no_leftovers();

    let w = World::new().await;
    w.server.fault_on(
        Ep::Announce,
        1,
        Act::Fail(
            402,
            "quota_exhausted",
            json!({"renews_at": "2027-01-01T00:00:00+01:00"}),
            vec![],
        ),
    );
    let second = w.send().await.unwrap_err();
    assert_eq!(w.server.count(Ep::Announce), 1, "keine Wiederholung");
    assert_eq!(w.server.count(Ep::Part), 0);
    w.assert_no_leftovers();
    for error in [&first, &second] {
        let SendError::QuotaExhausted { renews_at } = error else {
            panic!("{error:?}")
        };
        assert_eq!(renews_at.unwrap().to_db(), "2026-12-31T23:00:00.000Z");
    }
    assert_eq!(first.to_string(), second.to_string());
}

// spec: CLOUD-010
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_copy_over_the_limit_is_never_announced() {
    for packed in [true, false] {
        let w = World::new().await;
        {
            let mut book = w.server.book();
            if packed {
                book.max_bytes = 100_000;
            } else {
                book.max_unpacked = 100_000;
            }
        }
        let result = w.send().await;
        let Err(SendError::TooLarge { size, limit }) = &result else {
            panic!("{result:?}")
        };
        assert!(*size > 100_000);
        assert_eq!(*limit, Some(100_000));
        let message = result.as_ref().unwrap_err().to_string();
        assert!(
            message.contains(&size.to_string()) && message.contains("100000"),
            "{message}"
        );
        assert_eq!(w.server.count(Ep::Announce), 0);
        w.assert_no_leftovers();
    }
}

// spec: CLOUD-012
// acceptance: independent
// Freier Platz: das Doppelte der Originalgröße plus die Startwarngrenze aus CRAWL-124 (2 GiB).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn too_little_disk_space_is_reported_before_building() {
    let w = World::new().await;
    let size = std::fs::metadata(&w.file).unwrap().len();
    let required = 2 * size + (2 << 30);
    let tight = open_evnxt(&w.root, &w.clock, &w.builds, required - 1);
    let result = within(tight.send(&w.connect(KEY), w.order(), &Control::default())).await;
    let Err(SendError::NoSpace { needed, free }) = &result else {
        panic!("{result:?}")
    };
    assert_eq!((*needed, *free), (required, required - 1));
    let message = result.as_ref().unwrap_err().to_string();
    assert!(message.contains(&needed.to_string()) && message.contains(&free.to_string()));
    assert_eq!(w.builds.load(Ordering::SeqCst), 0);
    assert_eq!(w.server.count(Ep::Announce), 0);
    w.assert_no_leftovers();

    let enough = open_evnxt(&w.root, &w.clock, &w.builds, required);
    within(enough.send(&w.connect(KEY), w.order(), &Control::default()))
        .await
        .unwrap();
}

// spec: CLOUD-012
// acceptance: independent
// Schreibfehler während des Baus: Meldung, Zwischendateien entfernt, Original unverändert, nichts angemeldet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_disk_during_the_build_leaves_nothing_behind() {
    let w = World::new().await;
    let original = std::fs::read(&w.file).unwrap();
    let full = Evnxt::with_environment(
        &w.root,
        Environment {
            clock: Arc::new(w.clock.clone()),
            free_space: Arc::new(|_: &Path| Ok(u64::MAX / 4)),
            build: Arc::new(|request: &CopyRequest<'_>| {
                for suffix in ["", ".part", ".snapshot"] {
                    let mut name = request.dest.as_os_str().to_owned();
                    name.push(suffix);
                    std::fs::write(name, "halb fertig").unwrap();
                }
                Err(ShareError::DiskFull)
            }),
        },
    )
    .unwrap();
    let result = within(full.send(&w.connect(KEY), w.order(), &Control::default())).await;
    assert!(
        matches!(result, Err(SendError::Copy(ShareError::DiskFull))),
        "{result:?}"
    );
    assert_eq!(w.server.count(Ep::Announce), 0);
    w.assert_no_leftovers();
    assert_eq!(std::fs::read(&w.file).unwrap(), original);
    // Danach gelingt das Senden.
    w.send().await.unwrap();
    w.assert_delivered_once();
}

// ---------------------------------------------------------------------------------------------------------------
// Verlorene Anfragen und Antworten, Prozessende, Ausfall

/// Zahl der Anfragen eines ungestörten Vorgangs.
async fn undisturbed() -> usize {
    let w = World::new().await;
    w.send().await.unwrap();
    w.server.total()
}

// spec: CLOUD-012
// acceptance: independent
// An jeder Stelle des Ablaufs geht einmal die Anfrage oder ihre Antwort verloren: Am Ende steht genau ein Upload, einmal gezählt, und
// kein bestätigter Teil ging zweimal über die Leitung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn any_single_lost_message_is_survived() {
    let total = undisturbed().await;
    for index in 0..total {
        for lost_answer in [false, true] {
            let w = World::new().await;
            let act = if lost_answer {
                Act::DropAfter
            } else {
                Act::DropBefore
            };
            w.server.fault_at(index, act);
            let what = format!("Anfrage {index}, Antwort verloren: {lost_answer}");
            let result = w.send().await;
            assert!(
                matches!(result, Ok(SendOutcome::Sent(_))),
                "{what}: {result:?}"
            );
            w.assert_delivered_once();
            assert_eq!(w.server.book().uploads.len(), 1, "{what}");
            let hit = w.server.book().requests[index].clone();
            for ((_, part), times) in w.server.puts() {
                let allowed = if hit.ep == Ep::Part && hit.part == part {
                    2
                } else {
                    1
                };
                assert_eq!(times, allowed, "{what}: Teil {part}");
            }
            // Eine wiederholte Anmeldung trägt denselben Schlüssel und denselben Inhalt.
            let announced = w.server.seen(Ep::Announce);
            for again in &announced {
                assert_eq!(
                    again.header("idempotency-key"),
                    announced[0].header("idempotency-key")
                );
                assert_eq!(again.json(), announced[0].json(), "{what}");
            }
            if hit.ep == Ep::Complete && lost_answer {
                assert!(
                    w.server.count(Ep::Status) + w.server.count(Ep::Complete) >= 2,
                    "Zustand abgefragt statt neu begonnen"
                );
            }
        }
    }
}

// spec: CLOUD-012
// acceptance: independent
// Die App endet, während eine beliebige Anfrage offen ist (vor oder nach ihrer Wirkung). Nach dem Neustart setzt sie fort; gesendet werden
// nur die fehlenden Teile.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_the_app_ends_anywhere_the_upload_is_resumed() {
    let total = undisturbed().await;
    for index in 0..total {
        for done in [false, true] {
            let what = format!("Ende bei Anfrage {index}, schon ausgeführt: {done}");
            let w = Arc::new(World::new().await);
            w.server.fault_at(
                index,
                if done {
                    Act::PauseAfter
                } else {
                    Act::PauseBefore
                },
            );
            let task = tokio::spawn({
                let w = w.clone();
                async move { w.send().await }
            });
            w.server.paused().await;
            task.abort();
            assert!(task.await.unwrap_err().is_cancelled());

            let evnxt = w.reopen();
            let resumable = evnxt.tidy().unwrap();
            let connection = w.connect(KEY);
            if index == 0 {
                // Vor dem Bau gibt es nichts fortzusetzen.
                assert!(resumable.is_empty(), "{what}");
                w.assert_no_leftovers();
                within(evnxt.send(&connection, w.order(), &Control::default()))
                    .await
                    .unwrap();
            } else {
                assert_eq!(resumable.len(), 1, "{what}");
                assert_eq!(resumable[0].crawl_id(), w.crawl_id);
                assert_eq!(w.packages().len(), 1, "{what}");
                let known = resumable[0].upload_id.is_some();
                let start = w.server.total();
                let result =
                    within(evnxt.resume(&connection, w.resume_order(), &Control::default())).await;
                assert!(
                    matches!(result, Ok(SendOutcome::Sent(_))),
                    "{what}: {result:?}"
                );
                let next: Vec<Ep> = w.server.book().requests[start..]
                    .iter()
                    .map(|r| r.ep)
                    .collect();
                assert_eq!(next[0], Ep::Account, "{what}");
                if known {
                    assert_eq!(next[1], Ep::Status, "{what}: vor dem Fortsetzen F4");
                }
            }
            w.assert_delivered_once();
            assert_eq!(w.server.book().uploads.len(), 1, "{what}");
            let hit = w.server.book().requests[index].clone();
            for ((_, part), times) in w.server.puts() {
                // Ein ausgeführter, der App nicht bestätigter Teil steht in der Antwort auf F4 und wird nicht wiederholt.
                let allowed = if hit.ep == Ep::Part && hit.part == part && !done {
                    2
                } else {
                    1
                };
                assert_eq!(times, allowed, "{what}: Teil {part}");
            }
            assert_eq!(w.builds.load(Ordering::SeqCst), 1, "{what}: kein neuer Bau");
        }
    }
}

// spec: CLOUD-012
// acceptance: independent
// 30 min ohne Verbindung ab jeder Phase der Übertragung: `angehalten`, Versuche alle 60 s, danach weiter ohne Verlust.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_outage_halts_and_continues() {
    let total = undisturbed().await;
    for index in [1, 2, 4, total - 1] {
        let w = World::new().await;
        w.server.fault_at(index, Act::Outage(30 * MIN));
        let (control, log) = watching(|_| false);
        let outcome = w.send_order(w.order(), &control).await.unwrap();
        assert!(matches!(outcome, SendOutcome::Sent(_)));
        w.assert_delivered_once();
        assert!(w.server.puts().values().all(|n| *n <= 2));
        let halts = halts(&log);
        assert!(
            !halts.is_empty() && halts.iter().all(|h| h.reason == HaltReason::Connection),
            "Anfrage {index}: {halts:?}"
        );
        assert_eq!(
            control.status().halted,
            None,
            "am Ende nicht mehr angehalten"
        );
        // Nach den Wiederholungen (INTEG-005) folgt alle 60 s ein Versuch.
        let refused = w.server.book().refused.clone();
        let gaps: Vec<f64> = refused
            .windows(2)
            .map(|p| (p[1] - p[0]).as_secs_f64())
            .collect();
        assert!(gaps.len() > 20, "{gaps:?}");
        assert!(
            gaps[8..].iter().all(|g| (59.0..=61.0).contains(g)),
            "Anfrage {index}: {gaps:?}"
        );
    }
}

// spec: CLOUD-012
// acceptance: independent
// Drosselung und 5xx: `Retry-After` hat Vorrang, sonst Backoff nach INTEG-005 (1, 2, 4, 8, 16 s, ±20 %).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waiting_times_follow_the_service_or_the_backoff() {
    let limit = |seconds: &str| {
        Act::Fail(
            429,
            "rate_limit_exceeded",
            json!({}),
            vec![("Retry-After", seconds.to_string())],
        )
    };
    let gaps = |w: &World, ep: Ep| -> Vec<f64> {
        let at: Vec<Duration> = w
            .server
            .seen(ep)
            .iter()
            .filter(|r| r.part <= 1)
            .map(|r| r.at)
            .collect();
        at.windows(2).map(|p| (p[1] - p[0]).as_secs_f64()).collect()
    };
    for ep in [Ep::Account, Ep::Announce, Ep::Part, Ep::Complete] {
        let w = World::new().await;
        w.server.fault_on(ep, 1, limit("2"));
        w.send().await.unwrap();
        w.assert_delivered_once();
        assert!(gaps(&w, ep)[0] >= 2.0, "{ep:?}: {:?}", gaps(&w, ep));

        for act in [
            Act::Fail(503, "temporarily_unavailable", json!({}), vec![]),
            Act::Fail(500, "unbekannter_code", json!({}), vec![]),
            Act::Plain(502),
        ] {
            let w = World::new().await;
            w.server.fault_on(ep, 5, act);
            let result = w.send().await;
            assert!(result.is_ok(), "{ep:?}: {result:?}");
            w.assert_delivered_once();
            if ep == Ep::Complete {
                // Dazwischen darf der Zustand abgefragt werden.
                continue;
            }
            for (n, gap) in gaps(&w, ep).iter().take(5).enumerate() {
                let base = f64::from(1 << n);
                assert!(
                    (0.8 * base..=1.2 * base + 0.01).contains(gap),
                    "{ep:?}, Versuch {n}: {gap} s"
                );
            }
        }
    }
    // Über einer Stunde: `angehalten` mit Zeitpunkt, vorher kein Versuch.
    let w = World::new().await;
    w.server.fault_on(Ep::Announce, 1, limit("7200"));
    let (control, log) = watching(|_| false);
    let start = w.clock.now();
    w.send_order(w.order(), &control).await.unwrap();
    let halt = halts(&log)[0];
    assert_eq!(halt.reason, HaltReason::Throttled);
    assert!(halt.until.unwrap().0 >= start.plus(Duration::from_secs(7200)).0);
    assert!(gaps(&w, Ep::Announce)[0] >= 7200.0);
}

// ---------------------------------------------------------------------------------------------------------------
// Abbruch und Verwerfen

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelling_in_any_phase_cleans_up_on_both_sides() {
    for phase in [
        Phase::Preflight,
        Phase::Copy,
        Phase::Checksum,
        Phase::Announce,
        Phase::Transfer,
        Phase::Complete,
    ] {
        let w = World::new().await;
        let (control, _) = watching(move |s| s.phase == phase);
        let result = w.send_order(w.order(), &control).await;
        assert!(
            matches!(result, Err(SendError::Cancelled)),
            "{phase:?}: {result:?}"
        );
        w.server.assert_contract();
        w.assert_no_leftovers();
        assert!(w.server.completed().is_empty(), "{phase:?}");
        assert_eq!(w.used(), 0);
        for upload in &w.server.book().uploads {
            assert_eq!(upload.state, "aborted", "{phase:?}: Abbruch gemeldet");
        }
        assert!(w.reopen().tidy().unwrap().is_empty(), "{phase:?}");
        // Derselbe Crawl lässt sich danach senden.
        w.send().await.unwrap();
        w.assert_no_leftovers();
        assert_eq!(w.used(), 1);
    }
}

// spec: CLOUD-012
// acceptance: independent
// Ist der Abschluss schon bestätigt, gilt der Upload als übertragen, nicht als abgebrochen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelling_after_a_confirmed_completion_reports_transferred() {
    let w = World::new().await;
    w.server.fault_on(Ep::Complete, 1, Act::DropAfter);
    let control = Control::default();
    w.clock.on_sleep({
        let control = control.clone();
        move |_| control.cancel()
    });
    let result = w.send_order(w.order(), &control).await;
    assert!(matches!(result, Ok(SendOutcome::Sent(_))), "{result:?}");
    w.assert_delivered_once();
    let history = w.evnxt.journal().history().unwrap();
    assert_eq!(history[0].current.state, Some(UploadState::Received));
}

// spec: CLOUD-012
// acceptance: independent
// Abbruch ohne Netz: sofort aufgeräumt; die Meldung an den Dienst folgt beim nächsten Kontakt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancellation_without_network_is_reported_later() {
    let w = World::new().await;
    w.server.fault(1, Act::Outage(60 * MIN), |_, s| s.part == 3);
    let (control, _) = watching(|s| s.halted.is_some());
    let result = w.send_order(w.order(), &control).await;
    assert!(matches!(result, Err(SendError::Cancelled)), "{result:?}");
    w.assert_no_leftovers();
    assert_eq!(w.server.count(Ep::Abort), 0);
    w.clock.advance(120 * MIN);
    let evnxt = w.reopen();
    within(evnxt.poll(&w.connect(KEY), ACCOUNT)).await.unwrap();
    assert_eq!(w.server.count(Ep::Abort), 1);
    assert_eq!(w.server.book().uploads[0].state, "aborted");
    // Einmal gemeldet, nicht noch einmal.
    within(evnxt.poll(&w.connect(KEY), ACCOUNT)).await.unwrap();
    assert_eq!(w.server.count(Ep::Abort), 1);
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_halted_upload_can_be_discarded() {
    let w = World::new().await;
    w.halted().await;
    let evnxt = w.reopen();
    let result = within(evnxt.discard(Some(&w.connect(KEY)), &w.crawl_id, Some(SITE)))
        .await
        .unwrap();
    assert_eq!(result, Discarded::Done);
    w.assert_no_leftovers();
    assert_eq!(w.server.book().uploads[0].state, "aborted");
    assert!(evnxt.tidy().unwrap().is_empty());
    let resumed =
        within(evnxt.resume(&w.connect(KEY), w.resume_order(), &Control::default())).await;
    assert!(
        matches!(resumed, Err(SendError::NothingToResume)),
        "{resumed:?}"
    );
}

// spec: CLOUD-012
// acceptance: independent
// Zwischendateien verschwinden 24 Stunden nach dem Beginn, vorher nicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn leftovers_are_removed_after_a_day() {
    let w = World::new().await;
    let begin = w.clock.monotonic();
    w.halted().await;
    let evnxt = w.reopen();
    let passed = w.clock.monotonic() - begin;
    w.clock.advance(24 * 60 * MIN - passed - 2 * MIN);
    assert_eq!(evnxt.tidy().unwrap().len(), 1);
    assert_eq!(w.packages().len(), 1);
    w.clock.advance(4 * MIN);
    assert!(evnxt.tidy().unwrap().is_empty());
    w.assert_no_leftovers();
}

// spec: CLOUD-012
// acceptance: independent
// Reste eines Baus, den ein hart beendeter Prozess hinterließ, räumt der nächste Start auf.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_app_can_end_during_the_build() {
    let w = World::new().await;
    let tmp = w.root.join(".evnxt").join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    for suffix in [
        "",
        ".part",
        ".snapshot",
        ".cookies",
        ".packing",
        ".snapshot-journal",
    ] {
        std::fs::write(
            tmp.join(format!("{}.ospider.zst{suffix}", w.crawl_id)),
            "Rest mit Crawl-Daten",
        )
        .unwrap();
    }
    assert!(w.evnxt.tidy().unwrap().is_empty());
    w.assert_no_leftovers();
}

// ---------------------------------------------------------------------------------------------------------------
// Veränderte Kopie, verfallener Upload, falsche Prüfsummen

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_local_copy_is_never_continued() {
    for damage in ["ein Byte", "gekürzt", "gelöscht"] {
        for rebuild in [false, true] {
            let w = World::new().await;
            w.halted().await;
            let package = w.packages().remove(0);
            let mut bytes = std::fs::read(&package).unwrap();
            match damage {
                "ein Byte" => {
                    let last = bytes.len() - 10;
                    bytes[last] ^= 1;
                    std::fs::write(&package, bytes).unwrap();
                }
                "gekürzt" => std::fs::write(&package, &bytes[..bytes.len() - 1]).unwrap(),
                _ => std::fs::remove_file(&package).unwrap(),
            }
            let puts = w.server.count(Ep::Part);
            let mut order = w.resume_order();
            order.rebuild = rebuild.then(|| w.order());
            let result = within(w.evnxt.resume(&w.connect(KEY), order, &Control::default())).await;
            if rebuild {
                assert!(
                    matches!(result, Ok(SendOutcome::Sent(_))),
                    "{damage}: {result:?}"
                );
                assert_eq!(w.builds.load(Ordering::SeqCst), 2);
                w.assert_delivered_once();
            } else {
                assert!(
                    matches!(result, Err(SendError::CopyLost)),
                    "{damage}: {result:?}"
                );
                assert_eq!(w.server.count(Ep::Part), puts, "{damage}");
                w.assert_no_leftovers();
            }
        }
    }
}

// spec: CLOUD-012
// acceptance: independent
// Verfallen oder unbekannt: neue Anmeldung mit neuem Wiederholungsschlüssel, von vorn, einmal gezählt, ohne neuen Bau.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_expired_upload_starts_over_and_counts_once() {
    for act in [Act::Expire, Act::Vanish] {
        for ep in [Ep::Part, Ep::Complete] {
            let w = World::new().await;
            w.server.fault(1, act.clone(), move |_, s| {
                s.ep == ep && (ep == Ep::Complete || s.part == 3)
            });
            let result = w.send().await;
            assert!(
                matches!(result, Ok(SendOutcome::Sent(_))),
                "{ep:?}: {result:?}"
            );
            w.assert_delivered_once();
            let announced = w.server.seen(Ep::Announce);
            assert_eq!(announced.len(), 2, "{ep:?}");
            assert_ne!(
                announced[0].header("idempotency-key"),
                announced[1].header("idempotency-key")
            );
            assert_eq!(announced[0].json(), announced[1].json());
            assert_eq!(w.builds.load(Ordering::SeqCst), 1);
        }
        // Verfallen, während die App angehalten war.
        let w = World::new().await;
        w.halted().await;
        w.server.fault_on(Ep::Status, 1, act);
        let result = within(
            w.evnxt
                .resume(&w.connect(KEY), w.resume_order(), &Control::default()),
        )
        .await;
        assert!(matches!(result, Ok(SendOutcome::Sent(_))), "{result:?}");
        w.assert_delivered_once();
    }
}

// spec: CLOUD-012
// acceptance: independent
// Falsche Prüfsumme eines Teils: höchstens fünfmal erneut, dann fehlgeschlagen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_damaged_part_is_resent_five_times_at_most() {
    let mismatch = || Act::Fail(422, "part_checksum_mismatch", json!({}), vec![]);
    let w = World::new().await;
    w.server.fault(5, mismatch(), |_, s| s.part == 2);
    w.send().await.unwrap();
    w.assert_delivered_once();
    assert_eq!(w.server.puts()[&("up-1".to_string(), 2)], 6);

    let w = World::new().await;
    w.server.fault(1000, mismatch(), |_, s| s.part == 2);
    let result = w.send().await;
    assert!(
        matches!(result, Err(ref e) if !matches!(e, SendError::Halted(_))),
        "{result:?}"
    );
    assert_eq!(w.server.puts()[&("up-1".to_string(), 2)], 6);
    assert!(w.server.completed().is_empty());
    w.assert_no_leftovers();
}

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wrong_total_checksum_fails_and_can_be_sent_again() {
    let w = World::new().await;
    w.server.fault_on(
        Ep::Complete,
        1,
        Act::Fail(422, "checksum_mismatch", json!({}), vec![]),
    );
    let error = w.send().await.unwrap_err();
    assert!(matches!(error, SendError::ChecksumMismatch), "{error:?}");
    assert_eq!(w.used(), 0);
    w.assert_no_leftovers();
    let standing = w.evnxt.journal().history().unwrap();
    assert_eq!(standing[0].current.state, Some(UploadState::Failed));
    w.send().await.unwrap();
    w.assert_delivered_once();
}

// ---------------------------------------------------------------------------------------------------------------
// Schlüssel und Konten

// spec: CLOUD-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_revoked_key_halts_until_the_same_account_reconnects() {
    let rights = Act::Fail(
        403,
        "insufficient_scope",
        json!({"required_scope": "crawl:write"}),
        vec![],
    );
    for (act, reason) in [
        (Act::Revoke, HaltReason::KeyInvalid),
        (rights, HaltReason::ScopeMissing),
    ] {
        let w = World::new().await;
        w.server.fault(1, act, |_, s| s.part == 3);
        let result = w.send().await;
        let Err(SendError::Halted(halt)) = &result else {
            panic!("{result:?}")
        };
        assert_eq!((halt.reason, halt.until), (reason, None));
        let puts = w.server.count(Ep::Part);
        assert_eq!(puts, 3, "keine weiteren Versuche");
        assert_eq!(w.packages().len(), 1);

        // Anderes Konto: nicht fortsetzbar, keine Anfrage zu diesem Upload.
        let evnxt = w.reopen();
        evnxt.consent().grant(OTHER_ACCOUNT, w.clock.now()).unwrap();
        let other = w.connect(KEY_OTHER);
        let start = w.server.total();
        let result = within(evnxt.resume(&other, w.resume_order(), &Control::default())).await;
        assert!(matches!(result, Err(SendError::OtherAccount)), "{result:?}");
        assert!(
            w.server.book().requests[start..]
                .iter()
                .all(|r| r.ep == Ep::Account),
            "Anfragen mit dem Schlüssel des anderen Kontos"
        );
        assert_eq!(w.packages().len(), 1, "der Upload bleibt fortsetzbar");

        // Neuer Schlüssel desselben Kontos: nur die fehlenden Teile.
        let result =
            within(evnxt.resume(&w.connect(KEY_NEW), w.resume_order(), &Control::default())).await;
        assert!(matches!(result, Ok(SendOutcome::Sent(_))), "{result:?}");
        w.assert_delivered_once();
        for ((_, part), times) in w.server.puts() {
            assert_eq!(times, if part == 3 { 2 } else { 1 }, "Teil {part}");
        }
    }
}

// spec: CLOUD-012
// acceptance: independent
// „Verwerfen“ mit einem anderen Konto: lokal aufgeräumt, 0 Anfragen zu diesem Upload; das alte Konto erfährt es später.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn discarding_with_another_account_tells_it_nothing() {
    let w = World::new().await;
    w.halted().await;
    let start = w.server.total();
    let other = w.connect(KEY_OTHER);
    within(w.evnxt.discard(Some(&other), &w.crawl_id, Some(SITE)))
        .await
        .unwrap();
    within(w.evnxt.poll(&other, OTHER_ACCOUNT)).await.unwrap();
    w.assert_no_leftovers();
    assert!(w.server.book().requests[start..]
        .iter()
        .all(|r| r.ep == Ep::Account));
    within(w.evnxt.poll(&w.connect(KEY), ACCOUNT))
        .await
        .unwrap();
    assert_eq!(w.server.book().uploads[0].state, "aborted");
}

// spec: CLOUD-012
// spec: CLOUD-001
// acceptance: independent
// Ein Auftrag für Konto 1 geht nie an Konto 2, auch wenn dessen Schlüssel verbunden ist; ohne Recht wird nichts gebaut.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_order_is_bound_to_its_account_and_needs_the_scope() {
    let w = World::new().await;
    let result = within(
        w.evnxt
            .send(&w.connect(KEY_OTHER), w.order(), &Control::default()),
    )
    .await;
    assert!(matches!(result, Err(SendError::OtherAccount)), "{result:?}");
    assert_eq!(w.server.total(), 1);
    w.server.book().scopes = vec!["crawl:read"];
    let error = w.send().await.unwrap_err();
    assert!(matches!(error, SendError::ScopeMissing), "{error:?}");
    assert_eq!(error.to_string(), "Der Schlüssel erlaubt kein Senden");
    assert_eq!(w.server.total(), 2);
    assert_eq!(w.builds.load(Ordering::SeqCst), 0);
    w.assert_no_leftovers();
}

// ---------------------------------------------------------------------------------------------------------------
// Erneut senden (CLOUD-014)

// spec: CLOUD-014
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unchanged_content_is_not_transferred_again() {
    let w = World::new().await;
    w.send().await.unwrap();
    let puts = w.server.count(Ep::Part);
    w.clock.advance(5 * MIN);
    // Geöffnet, sortiert und gefiltert: derselbe Inhalt.
    edit_crawl(
        &w.file,
        "INSERT INTO view_cache VALUES ('internal','x','y',1,x'01');",
    );
    let outcome = w.send().await.unwrap();
    let SendOutcome::AlreadyThere(entry) = &outcome else {
        panic!("{outcome:?}")
    };
    assert_eq!(entry.upload_id.as_deref(), Some("up-1"));
    assert_eq!(w.server.count(Ep::Part), puts);
    w.assert_delivered_once();

    // Ein anderer Rechner kennt den Upload nicht; der Dienst verweist darauf, und der Verlauf übernimmt ihn.
    w.server.set_state("up-1", "ready");
    let other = World::joining(Recipe::default(), w.clock.clone(), w.server.clone());
    let outcome = other.send().await.unwrap();
    let SendOutcome::AlreadyThere(entry) = &outcome else {
        panic!("{outcome:?}")
    };
    assert_eq!(entry.upload_id.as_deref(), Some("up-1"));
    assert_eq!(
        entry.report_url.as_deref(),
        Some("https://evnxt.de/auswertung/up-1")
    );
    let history = other.evnxt.journal().history().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].current.state, Some(UploadState::Ready));
    assert_eq!(w.server.count(Ep::Part), puts, "keine Crawl-Daten");
    assert_eq!(w.used(), 1);
    other.assert_no_leftovers();
}

// spec: CLOUD-014
// spec: CLOUD-010
// acceptance: independent
// Geändert bei verbrauchtem Kontingent: angenommen, nicht noch einmal gezählt. Scheitert die neue Fassung, bleibt die vorige
// erreichbar; wird eine neue `ready`, ist die alte „nicht mehr in evnxt“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_crawl_replaces_its_previous_version() {
    let w = World::new().await;
    w.server.book().sites[0].quota = Some((0, 1));
    let connection = w.connect(KEY);
    let poll = || async {
        w.clock.advance(MIN);
        within(w.evnxt.poll(&connection, ACCOUNT)).await.unwrap();
    };
    w.send().await.unwrap();
    w.server.set_state("up-1", "ready");
    poll().await;

    edit_crawl(&w.file, "UPDATE urls SET title_1='Neu' WHERE id=1;");
    let outcome = w.send().await.unwrap();
    assert!(matches!(outcome, SendOutcome::Sent(_)), "{outcome:?}");
    let uploads = w.server.book().uploads.clone();
    assert_eq!(uploads.len(), 2);
    let (old, new) = (&uploads[0].request, &uploads[1].request);
    assert_eq!(old["manifest"]["crawl_id"], new["manifest"]["crawl_id"]);
    assert_eq!(old["manifest"]["started_at"], new["manifest"]["started_at"]);
    assert_ne!(old["content_sha256"], new["content_sha256"]);
    assert_eq!(w.used(), 1);
    w.assert_no_leftovers();

    w.server.set_state("up-2", "failed");
    poll().await;
    let history = w.evnxt.journal().history().unwrap();
    assert_eq!(history.len(), 1, "ein Eintrag je Crawl");
    assert_eq!(history[0].current.upload_id.as_deref(), Some("up-2"));
    assert_eq!(history[0].current.state, Some(UploadState::Failed));
    let previous = history[0]
        .previous_ready
        .as_ref()
        .expect("vorige Auswertung");
    assert_eq!(previous.upload_id.as_deref(), Some("up-1"));

    edit_crawl(&w.file, "UPDATE urls SET title_1='Noch neuer' WHERE id=1;");
    w.send().await.unwrap();
    w.server.set_state("up-3", "ready");
    poll().await;
    poll().await;
    let entries = w.evnxt.journal().for_crawl(&w.crawl_id).unwrap();
    let old = entries
        .iter()
        .find(|e| e.upload_id.as_deref() == Some("up-1"))
        .unwrap();
    assert!(old.gone, "ersetzte Fassung: nicht mehr in evnxt");
    assert_eq!(w.used(), 1);
}

// spec: CLOUD-014
// spec: CLOUD-010
// acceptance: independent
// Ein zweiter Crawl derselben Website zählt und scheitert deshalb am verbrauchten Kontingent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_crawl_of_the_site_counts() {
    let w = World::new().await;
    w.server.book().sites[0].quota = Some((0, 2));
    w.send().await.unwrap();
    for (seed, expected) in [(2, true), (3, false)] {
        let mut order = w.order();
        order.file = w.root.join(format!("{seed}.ospider"));
        write_crawl(
            &order.file,
            &Recipe {
                seed,
                ..Recipe::default()
            },
        );
        let result = w.send_order(order, &Control::default()).await;
        assert_eq!(result.is_ok(), expected, "{result:?}");
    }
    assert_eq!(w.used(), 2);
}

// spec: CLOUD-013
// spec: CLOUD-014
// acceptance: independent
// Verlauf je Crawl und Website: Derselbe Crawl an zwei Websites steht zweimal darin, mit eigenem Stand und eigener Zählung.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_crawl_at_two_websites_has_two_histories() {
    const SECOND: &str = "website-2";
    let w = World::new().await;
    w.server.book().sites.push(Site {
        id: SECOND.into(),
        domain: "www.example.org".into(),
        allowed: true,
        quota: Some((0, 1)),
    });
    let mut to_second = w.order();
    to_second.website_id = SECOND.into();
    let connection = w.connect(KEY);
    let poll = || async {
        w.clock.advance(MIN);
        within(w.evnxt.poll(&connection, ACCOUNT)).await.unwrap();
    };
    let states = || {
        let mut states: Vec<(String, String, Option<UploadState>)> = w
            .evnxt
            .journal()
            .history()
            .unwrap()
            .into_iter()
            .map(|h| h.current)
            .map(|e| (e.website_id, e.upload_id.unwrap_or_default(), e.state))
            .collect();
        states.sort_by(|a, b| a.0.cmp(&b.0));
        states
    };
    let entry = |site: &str, id: &str, state| (site.to_string(), id.to_string(), Some(state));

    w.send().await.unwrap();
    let outcome = w
        .send_order(to_second.clone(), &Control::default())
        .await
        .unwrap();
    assert!(
        matches!(outcome, SendOutcome::Sent(_)),
        "gleicher Inhalt, andere Website: {outcome:?}"
    );
    w.server.set_state("up-1", "ready");
    w.server.set_state("up-2", "ready");
    // `set_state` ersetzt nur Fassungen derselben Website.
    poll().await;
    assert_eq!(
        states(),
        [
            entry(SITE, "up-1", UploadState::Ready),
            entry(SECOND, "up-2", UploadState::Ready)
        ]
    );

    // Neue Fassung an der ersten Website: Nur ihr Eintrag ändert sich.
    edit_crawl(&w.file, "UPDATE urls SET title_1='Neu' WHERE id=1;");
    w.send().await.unwrap();
    assert_eq!(
        states(),
        [
            entry(SITE, "up-3", UploadState::Received),
            entry(SECOND, "up-2", UploadState::Ready)
        ]
    );
    let journal = w.evnxt.journal();
    for site in [SITE, SECOND] {
        assert!(journal.is_counted(ACCOUNT, site, &w.crawl_id).unwrap());
    }
}

// spec: CLOUD-013
// spec: CLOUD-014
// acceptance: independent
// Angehalten an A, gesendet an B, gescheitert an A: Kein Vorgang der einen Website berührt Kopie, Stand oder Zählung der anderen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_websites_of_one_crawl_do_not_disturb_each_other() {
    const SECOND: &str = "website-2";
    let w = World::new().await;
    w.server.book().sites.push(Site {
        id: SECOND.into(),
        domain: "example.org".into(),
        allowed: true,
        quota: Some((0, 1)),
    });
    w.server.book().sites[0].quota = Some((0, 1));
    let connection = w.connect(KEY);
    let to = |site: &str| {
        let mut order = w.order();
        order.website_id = site.into();
        order
    };
    let state = |site: &str| {
        w.evnxt
            .journal()
            .history()
            .unwrap()
            .into_iter()
            .map(|h| h.current)
            .filter(|e| e.website_id == site)
            .map(|e| e.state)
            .collect::<Vec<_>>()
    };

    // An A angehalten; das Senden an B lässt Kopie und Eintrag von A stehen.
    w.halted().await;
    let kept = w.packages();
    w.send_order(to(SECOND), &Control::default()).await.unwrap();
    assert_eq!(w.packages(), kept, "die Kopie für A bleibt");
    assert_eq!(w.server.book().uploads[0].state, "announced");
    assert_eq!(state(SECOND), [Some(UploadState::Received)]);
    assert_eq!((w.used(), w.server.used_at(SECOND)), (0, 1));

    // Verwerfen und Fortsetzen an B betreffen A nicht.
    let mut resume_second = w.resume_order();
    resume_second.website_id = SECOND.into();
    let result = within(
        w.evnxt
            .resume(&connection, resume_second, &Control::default()),
    )
    .await;
    assert!(
        matches!(result, Err(SendError::NothingToResume)),
        "{result:?}"
    );
    within(
        w.evnxt
            .discard(Some(&connection), &w.crawl_id, Some(SECOND)),
    )
    .await
    .unwrap();
    assert_eq!(w.packages(), kept);
    assert_eq!(state(SECOND), [Some(UploadState::Received)]);
    let resumed = within(
        w.evnxt
            .resume(&connection, w.resume_order(), &Control::default()),
    )
    .await;
    assert!(matches!(resumed, Ok(SendOutcome::Sent(_))), "{resumed:?}");
    assert_eq!(w.builds.load(Ordering::SeqCst), 2);
    for ((id, part), times) in w.server.puts() {
        // Teil 3 an A ging beim Ausfall verloren.
        let expected = 1 + usize::from(id == "up-1" && part == 3);
        assert_eq!(times, expected, "{id}, Teil {part}");
    }

    // Scheitert die einzige Fassung an A, ist A ungezählt und B unverändert.
    w.server.set_state("up-1", "failed");
    w.server.set_state("up-2", "ready");
    w.clock.advance(MIN);
    within(w.evnxt.poll(&connection, ACCOUNT)).await.unwrap();
    assert_eq!(state(SITE), [Some(UploadState::Failed)]);
    assert_eq!(state(SECOND), [Some(UploadState::Ready)]);
    {
        let journal = w.evnxt.journal();
        assert!(!journal.is_counted(ACCOUNT, SITE, &w.crawl_id).unwrap());
        assert!(journal.is_counted(ACCOUNT, SECOND, &w.crawl_id).unwrap());
    }

    // Unverändert an B: Verweis auf den Upload von B. An A: neue Übertragung.
    let start = w.server.count(Ep::Part);
    let outcome = w.send_order(to(SECOND), &Control::default()).await.unwrap();
    assert!(
        matches!(&outcome, SendOutcome::AlreadyThere(e) if e.upload_id.as_deref() == Some("up-2"))
    );
    assert_eq!(w.server.count(Ep::Part), start);
    let outcome = w.send_order(to(SITE), &Control::default()).await.unwrap();
    assert!(matches!(outcome, SendOutcome::Sent(_)), "{outcome:?}");
    assert_eq!((w.used(), w.server.used_at(SECOND)), (1, 1));
    w.server.assert_contract();
    w.assert_no_leftovers();
}

// ---------------------------------------------------------------------------------------------------------------
// Gleichzeitige Vorgänge

// spec: CLOUD-012
// acceptance: independent
// Derselbe Crawl aus zwei Prozessen: genau eine Übertragung, die andere meldet „wird bereits gesendet“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_crawl_is_sent_once_at_a_time() {
    let w = Arc::new(World::new().await);
    w.server.fault(1, Act::PauseBefore, |_, s| s.part == 2);
    let first = tokio::spawn({
        let w = w.clone();
        async move { w.send().await }
    });
    w.server.paused().await;
    let start = w.server.total();
    let second = w.reopen();
    let result = within(second.send(&w.connect(KEY), w.order(), &Control::default())).await;
    let error = result.unwrap_err();
    assert!(matches!(error, SendError::AlreadySending), "{error:?}");
    assert!(error.to_string().contains("wird bereits gesendet"));
    // Aufräumen, Verwerfen und Fortsetzen fassen den laufenden Vorgang nicht an.
    assert!(second.tidy().unwrap().is_empty());
    assert_eq!(w.packages().len(), 1);
    assert!(within(second.discard(None, &w.crawl_id, Some(SITE)))
        .await
        .is_err());
    assert!(
        within(second.resume(&w.connect(KEY), w.resume_order(), &Control::default()))
            .await
            .is_err()
    );
    assert_eq!(w.server.total(), start);
    w.server.release();
    first.await.unwrap().unwrap();
    w.assert_delivered_once();
    assert_eq!(w.server.count(Ep::Announce), 1);
}

// spec: CLOUD-012
// acceptance: independent
// Je Konto läuft nur eine Übertragung; die zweite wartet und folgt danach.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_crawl_waits_for_the_first() {
    let w = Arc::new(World::new().await);
    let other_file = w.root.join("b.ospider");
    let other_id = write_crawl(
        &other_file,
        &Recipe {
            seed: 2,
            ..Recipe::default()
        },
    );
    w.server.fault(1, Act::PauseBefore, |_, s| s.part == 2);
    let first = tokio::spawn({
        let w = w.clone();
        async move { w.send().await }
    });
    w.server.paused().await;
    let (control, log) = watching(|_| false);
    let second = tokio::spawn({
        let (w, control) = (w.clone(), control.clone());
        async move {
            let mut order = w.order();
            order.file = other_file;
            within(w.reopen().send(&w.connect(KEY), order, &control)).await
        }
    });
    within(async {
        while !log.lock().unwrap().iter().any(|s| s.waiting) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    assert_eq!(w.server.count(Ep::Announce), 1);
    w.server.release();
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();
    w.server.assert_contract();
    let requests = w.server.book().requests.clone();
    let position = |ep: Ep, nth: usize| {
        requests
            .iter()
            .enumerate()
            .filter(|(_, r)| r.ep == ep)
            .nth(nth)
            .unwrap()
            .0
    };
    assert!(position(Ep::Complete, 0) < position(Ep::Announce, 1));
    assert_eq!(
        requests[position(Ep::Announce, 1)].json()["manifest"]["crawl_id"],
        other_id.to_string()
    );
    assert_eq!(w.used(), 2);
}

// spec: CLOUD-012
// acceptance: independent
// Das Original wird während der Übertragung geändert und gelöscht: Gesendet wird der Schnappschuss.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_snapshot_is_sent_even_if_the_original_disappears() {
    let w = Arc::new(World::new().await);
    w.server.fault(1, Act::PauseBefore, |_, s| s.part == 1);
    let task = tokio::spawn({
        let w = w.clone();
        async move { w.send().await }
    });
    w.server.paused().await;
    std::fs::remove_file(&w.file).unwrap();
    w.server.release();
    task.await.unwrap().unwrap();
    w.assert_delivered_once();
}

// Der Bau ohne Umweg über den Ablauf ergibt dieselbe Inhaltskennung wie die Anmeldung.
// spec: CLOUD-014
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_announced_content_id_is_that_of_the_copy() {
    let w = World::new().await;
    w.send().await.unwrap();
    let copy = build_copy(&CopyRequest {
        source: &w.file,
        dest: &w.dir.path().join("vergleich.zst"),
        secrets: &[],
        cancel: &os_model::CancelToken::new(),
        clock: &w.clock,
        progress: &|_| {},
    })
    .unwrap();
    let request = w.server.completed()[0].request.clone();
    assert_eq!(request["content_sha256"], copy.content_sha256);
    assert_eq!(
        copy.sha256,
        sha256_hex([&std::fs::read(&copy.path).unwrap()[..]])
    );
}

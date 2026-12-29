//! Unabhängige Abnahme CRAWL-149, Teil 2: der ganze Crawl wartet, Pause, Absturz und Fortsetzen während einer Host-Pause, URL-Limit,
//! Wiederholbarkeit und Einstellungen. Erwartungen nur aus der Spec (CRAWL-149 mit Klarstellungen vom 29.12.2026, CRAWL-124,
//! CRAWL-126, CRAWL-154, OUT-286); simulierte Uhr.
// acceptance: independent

mod acceptance_hostpause_support;

use std::collections::BTreeSet;
use std::time::Duration;

use acceptance_hostpause_support::*;
use os_engine::control::{waits, Listener};
use os_engine::host_pause::{HostAction, PAUSE_REASON};
use os_engine::lifecycle::check_config_change;
use os_model::{CrawlConfig, CrawlState, EndReason};

/// Beide Hosts fallen aus, nachdem jeder einige Seiten geliefert hat.
fn everything_fails(net: &Net) {
    net.fail(UP, Fault::after(8, REFUSED));
    net.fail(DOWN, Fault::after(5, REFUSED));
}

fn network_is_back(net: &Net) {
    net.heal(UP);
    net.heal(DOWN);
}

// spec: CRAWL-149
// spec: CRAWL-126
// spec: CRAWL-154
// acceptance: independent
// Kriterium 4: alle Hosts stumm → „Pausiert – keine Antwort“, Datei wie bei einem pausierten Crawl; danach ohne Nutzer weiter.
#[tokio::test(start_paused = true)]
async fn when_no_host_answers_the_whole_crawl_waits_and_continues_by_itself() {
    let site = Site::wide();
    let expected = undisturbed(&site, config()).await;
    let net = Net::new(site.build());
    everything_fails(&net);
    let run = start(&net, config(), "cli").await;
    let p = run.until_waiting().await;
    assert!(paused(&p, UP) && paused(&p, DOWN), "{p:?}");

    let file = open(&run.path);
    assert_eq!(meta(&file, "pause_reason"), PAUSE_REASON);
    assert_ne!(meta(&file, "owner_pid"), "", "der Prozess bleibt aktiv");
    let waiting = queued(&run.path);
    let failed: BTreeSet<_> = [UP, DOWN]
        .iter()
        .flat_map(|h| net.failures(h))
        .map(|r| r.url)
        .collect();
    assert!(
        failed.is_subset(&waiting),
        "Fehlschläge gehen zurück in die Warteschlange"
    );
    assert!(unanswered(&run.path).is_empty());
    let stored: BTreeSet<_> = facts(&run.path).into_iter().map(|f| f.0).collect();
    assert_eq!(stored.len(), 13, "8 + 5 beantwortete Seiten");
    assert!(stored.is_disjoint(&waiting));
    // Bekannt: 31 Seiten von site.test, 41 von down.site.test und die tieferen Seiten der beantworteten d1 und d3.
    assert_eq!(waiting.len(), 31 + 41 + 2 - 13);
    let remaining = manifest(&run.path, "queue_remaining");
    assert_eq!(remaining, Some(waiting.len().to_string()));

    network_is_back(&net);
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert_eq!(done.summary.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(facts(&done.path), expected);
    let file = open(&done.path);
    assert_eq!(meta(&file, "state"), "Completed");
    assert_ne!(meta(&file, "pause_reason"), PAUSE_REASON);
    assert_eq!(manifest(&done.path, "restricted").as_deref(), Some("0"));
}

// spec: CRAWL-149
// spec: OUT-286
// acceptance: independent
// „Fortsetzen“ aus einem anderen Prozess hebt alle Host-Pausen auf, ohne auf den nächsten Prüfabruf zu warten.
#[tokio::test(start_paused = true)]
async fn an_outside_resume_lifts_every_host_pause() {
    let site = Site::wide();
    let expected = undisturbed(&site, config()).await;
    let net = Net::new(site.build());
    everything_fails(&net);
    let mut cfg = config();
    cfg.speed.unresponsive.auto_resume = false;
    cfg.speed.unresponsive.max_pause_min = 0;
    let run = start(&net, cfg, "app").await;
    run.until_waiting().await;
    network_is_back(&net);
    let asked = net.now();
    assert!(run.handle.resume_request());
    run.until("weiter", secs(60), |p| {
        p.paused_hosts.is_empty() && !p.waiting_for_hosts
    })
    .await;
    let done = run.finish().await;
    for host in [UP, DOWN] {
        assert_slow_start(&net.since(host, asked - Duration::from_millis(1)));
    }
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert_eq!(facts(&done.path), expected);
}

// spec: CRAWL-149
// spec: OUT-286
// acceptance: independent
// Klarstellung „Crawl-Pause von außen“: „Pausieren“ macht daraus eine gewöhnliche angeforderte Pause ohne Prüfabrufe.
#[tokio::test(start_paused = true)]
async fn an_outside_pause_turns_the_wait_into_an_ordinary_pause() {
    let site = Site::wide();
    let expected = undisturbed(&site, config()).await;
    let net = Net::new(site.build());
    everything_fails(&net);
    let run = start(&net, config(), "cli").await;
    let id = run.handle.crawl_id();
    // Der Besitzer nimmt Anforderungen an (OUT-286). Sein Thread rechnet in echter Zeit, die simulierte Uhr steht so lange.
    let clock = std::sync::Arc::new(os_model::SystemClock);
    let _listener = Listener::start(&run.path, id, clock, |_| {}).unwrap();
    let reported = (0..200).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        meta(&open(&run.path), "control") == "1"
    });
    assert!(reported, "Testaufbau: Steuerkanal nicht gemeldet");
    run.until_waiting().await;
    run.handle.pause_and_wait();
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Paused);
    let paused_at = net.now();
    network_is_back(&net);
    tokio::time::sleep(minutes(20)).await;
    assert!(net.since(UP, paused_at).is_empty() && net.since(DOWN, paused_at).is_empty());
    let file = open(&done.path);
    assert_eq!(meta(&file, "state"), "Paused");
    assert_ne!(meta(&file, "pause_reason"), PAUSE_REASON);
    assert!(waits(&done.path, &id).unwrap(), "wartet auf Fortsetzen");
    assert!(unanswered(&done.path).is_empty());

    let summary = resume(&net, &done.path, None).await.wait().await.unwrap();
    assert_eq!(summary.state, CrawlState::Completed);
    assert_eq!(facts(&done.path), expected);
}

// spec: CRAWL-149
// spec: CRAWL-126
// acceptance: independent
// Pausieren mitten in der Host-Pause, einmal mit laufendem zweiten Host, einmal während der ganze Crawl wartet.
#[tokio::test(start_paused = true)]
async fn pausing_during_a_host_pause_keeps_every_waiting_url() {
    for whole_crawl in [false, true] {
        let site = if whole_crawl {
            Site::wide()
        } else {
            Site::busy_for(minutes(4))
        };
        let expected = undisturbed(&site, config()).await;
        let net = Net::new(site.build());
        let run = if whole_crawl {
            everything_fails(&net);
            let run = start(&net, config(), "cli").await;
            run.until_waiting().await;
            run
        } else {
            net.fail(DOWN, Fault::after(10, REFUSED));
            let run = start(&net, config(), "cli").await;
            run.until_paused(DOWN).await;
            tokio::time::sleep(secs(10)).await;
            run
        };
        run.handle.pause();
        let done = run.finish().await;
        assert_eq!(done.summary.state, CrawlState::Paused);
        assert!(
            unanswered(&done.path).is_empty(),
            "nichts geht als Fehler verloren"
        );
        let failed = net.failures(DOWN).into_iter().map(|r| r.url).collect();
        assert!(queued(&done.path).is_superset(&failed));
        assert_eq!(meta(&open(&done.path), "owner_pid"), "");

        // Nach dem Fortsetzen ist der Host zunächst noch stumm: Er wird neu erkannt, bis das Netz wieder da ist.
        let handle = resume(&net, &done.path, None).await;
        let mut progress = handle.watch();
        progress
            .wait_for(|p| paused(p, DOWN))
            .await
            .expect("Host wird nach dem Fortsetzen wieder pausiert");
        network_is_back(&net);
        let summary = handle.wait().await.unwrap();
        assert_eq!(summary.state, CrawlState::Completed);
        assert_eq!(facts(&done.path), expected);
        assert_eq!(net.answered_twice(), Vec::<String>::new());
    }
}

// spec: CRAWL-149
// spec: CRAWL-125
// spec: CRAWL-126
// acceptance: independent
// Absturz bzw. anderer Rechner: Der Stand der Datei während der Crawl-Pause genügt zum Fortsetzen.
#[tokio::test(start_paused = true)]
async fn a_crash_while_the_crawl_waits_loses_nothing() {
    let site = Site::wide();
    let expected = undisturbed(&site, config()).await;
    let net = Net::new(site.build());
    everything_fails(&net);
    let run = start(&net, config(), "cli").await;
    run.until_waiting().await;
    let copy = copy_of(&run.path, "absturz.ospider");
    let answered: BTreeSet<_> = facts(&copy).into_iter().map(|f| f.0).collect();

    let healthy = Net::new(site.build());
    let summary = resume(&healthy, &copy, None).await.wait().await.unwrap();
    assert_eq!(summary.state, CrawlState::Completed);
    assert_eq!(facts(&copy), expected);
    let again: Vec<_> = [UP, DOWN]
        .iter()
        .flat_map(|h| healthy.requests(h))
        .filter(|r| answered.contains(&r.url))
        .collect();
    assert!(again.is_empty(), "schon beantwortet: {again:?}");
    assert_ne!(meta(&open(&copy), "pause_reason"), PAUSE_REASON);
}

// spec: CRAWL-149
// spec: CRAWL-126
// acceptance: independent
// Die Gruppe ist in der Pause änderbar und wirkt auf die wartenden URLs.
#[tokio::test(start_paused = true)]
async fn the_settings_can_be_changed_while_paused() {
    let net = Net::new(Site::busy_for(minutes(4)).build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    let run = start(&net, config(), "cli").await;
    run.until_paused(DOWN).await;
    run.handle.pause();
    let done = run.finish().await;
    let mut cfg = open(&done.path).config().unwrap();
    cfg.speed.unresponsive.enabled = false;
    let summary = resume(&net, &done.path, Some(cfg)).await.wait().await;
    assert_eq!(summary.unwrap().state, CrawlState::Completed);
    let lost = unanswered(&done.path);
    assert!(
        lost.len() >= 11 && lost.values().all(|s| s == "Connection Refused"),
        "{lost:?}"
    );
    assert_eq!(codes(&done.path), ["host_paused"], "keine neue Pause");

    let old = CrawlConfig::default();
    let mut new = old.clone();
    let u = &mut new.speed.unresponsive;
    (u.after_s, u.min_failures, u.auto_resume) = (120, 9, false);
    (u.probe_interval_s, u.max_pause_min) = (90, 0);
    assert!(check_config_change(&old, &new).is_ok());
}

// spec: CRAWL-149
// acceptance: independent
// Zurückgestellte Abrufe verbrauchen das URL-Limit nicht; der Crawl endet genau am Limit, auch während einer Host-Pause.
#[tokio::test(start_paused = true)]
async fn postponed_requests_do_not_use_up_the_url_limit() {
    // Der Host kommt wieder: genau 20 beantwortete URLs.
    let site = Site::busy_for(Duration::ZERO);
    let net = Net::new(site.build());
    net.fail(DOWN, Fault::after(10, REFUSED).lasting(minutes(3)));
    let mut cfg = config();
    cfg.limits.max_urls = 20;
    let done = start(&net, cfg.clone(), "cli").await.finish().await;
    assert_eq!(done.summary.end_reason, Some(EndReason::LimitReached));
    assert_eq!(done.summary.crawled, 20);
    assert_eq!(facts(&done.path).len(), 20);
    assert!(unanswered(&done.path).is_empty());
    assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);

    // Der andere Host erreicht das Limit, während dieser pausiert: Seine URLs bleiben in der Warteschlange.
    let net = Net::new(Site::busy_for(minutes(5)).build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    cfg.limits.max_urls = 60;
    let done = start(&net, cfg, "cli").await.finish().await;
    assert_eq!(done.summary.end_reason, Some(EndReason::LimitReached));
    assert_eq!(facts(&done.path).len(), 60);
    assert!(unanswered(&done.path).is_empty());
    let failed = net.failures(DOWN).into_iter().map(|r| r.url).collect();
    assert!(queued(&done.path).is_superset(&failed));
    let remaining = queued(&done.path).len().to_string();
    assert_eq!(manifest(&done.path, "queue_remaining"), Some(remaining));
}

/// Inhalt der Crawl-Datei, soweit er das Ergebnis beschreibt.
fn contents(path: &std::path::Path) -> Vec<String> {
    let file = open(path);
    let mut out = Vec::new();
    for sql in [
        "SELECT id || ' ' || url || ' ' || state || ' ' || COALESCE(status_code, '') || ' ' || COALESCE(status, '') || ' ' \
         || COALESCE(crawl_depth, '') || ' ' || COALESCE(title_1, '') || ' ' || inlinks || ' ' || outlinks FROM urls ORDER BY id",
        "SELECT source_id || ' ' || COALESCE(target_id, '') || ' ' || target_raw || ' ' || position FROM links ORDER BY id",
        "SELECT code || ' ' || message FROM crawl_events ORDER BY id",
    ] {
        let mut stmt = file.conn().prepare(sql).unwrap();
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
        out.extend(rows.map(Result::unwrap));
    }
    out
}

// spec: CRAWL-149
// spec: CRAWL-124
// acceptance: independent
#[tokio::test(start_paused = true)]
async fn the_same_outage_gives_the_same_crawl_file() {
    let mut files = Vec::new();
    for _ in 0..2 {
        let net = Net::new(Site::busy_for(minutes(8)).build());
        net.fail(DOWN, Fault::after(10, REFUSED).lasting(minutes(3)));
        let mut cfg = config();
        cfg.speed.threads = 1;
        let done = start(&net, cfg, "cli").await.finish().await;
        assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
        files.push(contents(&done.path));
    }
    assert_eq!(files[0], files[1]);
}

// spec: CRAWL-149
// acceptance: independent
// Gibt der Nutzer alle Hosts auf, während der ganze Crawl wartet, endet er regulär.
#[tokio::test(start_paused = true)]
async fn giving_up_every_host_ends_the_waiting_crawl() {
    let net = Net::new(Site::wide().build());
    everything_fails(&net);
    let run = start(&net, config(), "app").await;
    run.until_waiting().await;
    let waiting = queued(&run.path);
    run.handle.host_action(UP, HostAction::GiveUp);
    run.handle.host_action(DOWN, HostAction::GiveUp);
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert_eq!(done.summary.end_reason, Some(EndReason::QueueEmpty));
    let lost: BTreeSet<_> = unanswered(&done.path).into_keys().collect();
    assert_eq!(lost, waiting);
    assert_eq!(manifest(&done.path, "hosts_given_up").as_deref(), Some("2"));
}

// spec: CRAWL-149
// acceptance: independent
#[test]
fn defaults_and_ranges_follow_the_spec() {
    let u = CrawlConfig::default().speed.unresponsive;
    assert!(u.enabled && u.auto_resume);
    assert_eq!((u.after_s, u.min_failures), (60, 5));
    assert_eq!((u.probe_interval_s, u.max_pause_min), (30, 30));

    let refused = |after_s: u32, min_failures: u32| {
        let mut cfg = CrawlConfig::default();
        cfg.speed.unresponsive.after_s = after_s;
        cfg.speed.unresponsive.min_failures = min_failures;
        let errors = cfg.validate().errors;
        errors.into_iter().map(|e| e.path).collect::<Vec<_>>()
    };
    for (after_s, min_failures) in [(10, 1), (3_600, 100), (60, 5)] {
        assert!(refused(after_s, min_failures).is_empty());
    }
    for after_s in [0, 9, 3_601] {
        assert_eq!(refused(after_s, 5), ["speed.unresponsive.after_s"]);
    }
    for min_failures in [0, 101] {
        assert_eq!(
            refused(60, min_failures),
            ["speed.unresponsive.min_failures"]
        );
    }
    for (probe_interval_s, ok) in [(0, false), (1, true), (600, true), (601, false)] {
        let mut cfg = CrawlConfig::default();
        cfg.speed.unresponsive.probe_interval_s = probe_interval_s;
        assert_eq!(cfg.validate().is_ok(), ok, "{probe_interval_s} s");
    }
    for max_pause_min in [0, 1, 1_000_000] {
        let mut cfg = CrawlConfig::default();
        cfg.speed.unresponsive.max_pause_min = max_pause_min;
        assert!(cfg.validate().is_ok(), "{max_pause_min} min");
    }
}

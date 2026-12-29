//! Unabhängige Abnahme CRAWL-149, Teil 1: wann ein Host pausiert (und wann nicht), Prüfabrufe, Wiederanlauf und Aufgeben. Erwartungen
//! nur aus `docs/spec/01-crawl.md` (CRAWL-149 mit den Klarstellungen vom 29.12.2026, CRAWL-097, CRAWL-154); simulierte Uhr.
// acceptance: independent

mod acceptance_hostpause_support;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use acceptance_hostpause_support::*;
use os_engine::host_pause::HostAction;
use os_engine::testing::{SimPage, SimSite};
use os_engine::CrawlSource;
use os_model::{CrawlConfig, CrawlState, EndReason, NoResponseReason, Progress, RobotsMode};

const FOREIGN: &str = "tot.fremd.test";

fn foreign(n: usize) -> Vec<String> {
    (1..=n)
        .map(|i| format!("https://{FOREIGN}/x{i}.html"))
        .collect()
}

fn silent(reason: NoResponseReason, takes: Duration) -> Mode {
    Mode::Silent(reason, takes)
}

/// Zwischen den Starts liegen diese Abstände (mit bis zu 3 s Spielraum nach oben).
fn assert_gaps(from: Duration, starts: &[Req], gaps: &[u64]) {
    let mut last = from;
    let times: Vec<_> = starts.iter().map(|r| r.start).collect();
    assert!(times.len() >= gaps.len(), "ab {from:?}: {times:?}");
    for (time, gap) in times.iter().zip(gaps) {
        let real = *time - last;
        assert!(
            real + Duration::from_millis(200) >= secs(*gap) && real <= secs(gap + 3),
            "Abstand {real:?} statt {gap} s; ab {from:?}: {times:?}"
        );
        last = *time;
    }
}

// spec: CRAWL-149
// acceptance: independent
// Kriterium 1: nach 10 Antworten lehnt der Host alles ab.
#[tokio::test(start_paused = true)]
async fn a_refusing_host_is_paused_after_the_window_and_leaves_no_error_rows() {
    let site = Site::busy_for(minutes(6));
    let net = Net::new(site.build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    let cfg = config();
    // Dazu die Nachfragen unter Verdacht (Einzelheit 10): in 60 s nach 1, 2, 4, 8, 16 und 32 s höchstens sechs.
    let most = (cfg.speed.unresponsive.min_failures + cfg.speed.threads) as usize + 6;
    let run = start(&net, cfg, "cli").await;
    let p = run.until_paused(DOWN).await;
    let paused_at = net.now();
    let failures = net.failures(DOWN);
    let silence = paused_at - failures[0].start;
    assert!(silence >= secs(59) && silence <= secs(65), "{silence:?}");
    assert!(
        (5..=most).contains(&failures.len()),
        "{} Fehlschläge im Fenster, höchstens min_failures + Threads + 6 = {most}",
        failures.len()
    );
    assert_eq!(p.paused_hosts.len(), 1);
    let host = &p.paused_hosts[0];
    assert!((59..=65).contains(&host.since_s), "{host:?}");
    assert!(host.next_check_s.is_some_and(|s| s <= 30), "{host:?}");
    // Einzelheit 6: die bis dahin zurückgestellten URLs, mindestens die Fehlschläge, höchstens alle wartenden.
    let failed: BTreeSet<_> = failures.iter().map(|r| &r.url).collect();
    let postponed = (failed.len() as u64, net.waiting_down().len() as u64);
    assert!(
        (postponed.0..=postponed.1).contains(&host.waiting),
        "{postponed:?}: {host:?}"
    );
    assert!(!p.waiting_for_hosts, "der andere Host läuft weiter");

    tokio::time::sleep(secs(100)).await;
    let later = net.since(DOWN, paused_at);
    assert_eq!(later.len(), 2, "nur Prüfabrufe nach 30 und 60 s: {later:?}");
    assert_gaps(paused_at, &later, &[30, 60]);
    let others = net.since(UP, paused_at);
    assert!(others.len() >= 45, "{} Abrufe in 100 s", others.len());
    wait_file(&run.path, "host_paused und der andere Host", |f| {
        number(
            f,
            "SELECT COUNT(*) FROM crawl_events WHERE code = 'host_paused'",
        ) == 1
            && number(f, "SELECT COUNT(*) FROM urls WHERE state = 'done'") >= 60
    });
    assert_eq!(unanswered(&run.path).len(), 0);
    let event = &events(&run.path)[0];
    assert_event(event, "host_paused", DOWN, (59, 65));
    assert_event(event, "host_paused", DOWN, postponed);
}

// spec: CRAWL-149
// acceptance: independent
// Kriterium 2: nach 3 min wieder da; Prüfabrufe nach 30, 60, 120 s; Ergebnis wie ohne Ausfall; langsamer Wiederanlauf.
#[tokio::test(start_paused = true)]
async fn the_host_is_probed_and_finishes_as_if_nothing_had_happened() {
    let site = Site::busy_for(minutes(8));
    let expected = undisturbed(&site, config()).await;
    let net = Net::new(site.build());
    net.fail(DOWN, Fault::after(10, REFUSED).lasting(minutes(3)));
    let run = start(&net, config(), "cli").await;
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    run.until("Ende der Pause", minutes(8), |p| p.paused_hosts.is_empty())
        .await;
    let resumed_at = net.now();
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert_eq!(done.summary.end_reason, Some(EndReason::QueueEmpty));

    let later = net.since(DOWN, paused_at);
    assert_gaps(paused_at, &later, &[30, 60, 120]);
    assert!(!later[0].ok && !later[1].ok && later[2].ok, "{later:?}");
    assert!(resumed_at >= later[2].end && resumed_at <= later[2].end + secs(1));
    assert_slow_start(&later[2..]);

    assert_eq!(facts(&done.path), expected);
    assert_eq!(net.answered_twice(), Vec::<String>::new());
    let seen = events(&done.path);
    assert_eq!(
        codes(&done.path),
        ["host_paused", "host_resumed"],
        "{seen:?}"
    );
    assert_event(&seen[1], "host_resumed", DOWN, (209, 220));
    assert_eq!(manifest(&done.path, "hosts_given_up").as_deref(), Some("0"));
    assert_eq!(manifest(&done.path, "restricted").as_deref(), Some("0"));
}

// spec: CRAWL-149
// spec: ONPAGE-065
// acceptance: independent
#[tokio::test(start_paused = true)]
async fn every_kind_of_missing_answer_pauses_the_host() {
    let quick = Duration::from_millis(1);
    for (reason, takes) in [
        (NoResponseReason::ConnectionTimeout, secs(10)),
        (NoResponseReason::ResponseTimeout, secs(10)),
        (NoResponseReason::ConnectionError, quick),
        (NoResponseReason::DnsLookupFailed, quick),
    ] {
        let net = Net::new(Site::busy_for(minutes(20)).build());
        net.fail(DOWN, Fault::after(10, silent(reason, takes)));
        let run = start(&net, config(), "cli").await;
        run.until_paused(DOWN).await;
        wait_file(&run.path, "host_paused", |f| {
            number(
                f,
                "SELECT COUNT(*) FROM crawl_events WHERE code = 'host_paused'",
            ) == 1
        });
        assert!(unanswered(&run.path).is_empty(), "{reason:?}");
    }
}

// spec: CRAWL-149
// spec: CRAWL-096
// spec: CRAWL-146
// acceptance: independent
// Kriterium 3 und Beschreibung: Wer antwortet, pausiert nicht; TLS-Fehler und „Malformed“ auch nicht.
#[tokio::test(start_paused = true)]
async fn answers_with_errors_tls_errors_and_malformed_never_pause_a_host() {
    let slow = secs(20);
    for mode in [
        Mode::Status(404),
        Mode::Status(500),
        Mode::Status(503),
        silent(NoResponseReason::TlsError, slow),
        silent(NoResponseReason::Malformed, slow),
    ] {
        let mut site = Site::busy_for(minutes(5));
        site.down_delay = slow;
        let net = Net::new(site.build());
        net.fail(DOWN, Fault::after(3, mode));
        let run = start(&net, config(), "cli").await;
        while !run.handle.is_finished() {
            let p = run.handle.progress();
            assert!(p.paused_hosts.is_empty(), "{mode:?}: {p:?}");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let done = run.finish().await;
        assert_eq!(done.summary.state, CrawlState::Completed, "{mode:?}");
        assert!(codes(&done.path).is_empty(), "{mode:?}");
        let failures = net.failures(DOWN);
        let span = failures.last().unwrap().end - failures[0].start;
        assert!(
            failures.len() >= 5 && span >= secs(60),
            "Testaufbau {span:?}"
        );
        let status = match mode {
            Mode::Status(s) => i64::from(s),
            Mode::Silent(..) => 0,
        };
        let stored = facts(&done.path)
            .into_iter()
            .filter(|f| f.0.contains(DOWN) && f.1 == status)
            .count();
        let urls: BTreeSet<_> = failures.iter().map(|r| &r.url).collect();
        assert_eq!(stored, urls.len(), "{mode:?}");
    }
}

// spec: CRAWL-149
// acceptance: independent
#[tokio::test(start_paused = true)]
async fn single_failures_between_answers_are_stored_and_pause_nothing() {
    let net = Net::new(Site::busy_for(minutes(4)).build());
    let dead = [down("/d3.html"), down("/d9.html"), down("/d15.html")];
    let mut fault = Fault::after(0, REFUSED);
    fault.only = dead.to_vec();
    net.fail(DOWN, fault);
    let run = start(&net, config(), "cli").await;
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert!(codes(&done.path).is_empty());
    let expected = dead.map(|u| (u, "Connection Refused".to_string()));
    assert_eq!(unanswered(&done.path), BTreeMap::from(expected));
}

// spec: CRAWL-149
// acceptance: independent
// Beide Bedingungen müssen erfüllt sein: genug Fehlschläge, aber der Host antwortet vor Ablauf von `after_s` wieder. Einzelheit 3: Die
// Fehlschläge werden dann gespeichert, nicht wiederholt.
#[tokio::test(start_paused = true)]
async fn many_failures_within_a_shorter_outage_do_not_pause_the_host() {
    let net = Net::new(Site::busy_for(minutes(4)).build());
    net.fail(DOWN, Fault::after(10, REFUSED).lasting(secs(20)));
    let mut cfg = config();
    cfg.http.retries_network = 0;
    let run = start(&net, cfg, "cli").await;
    let done = run.finish().await;
    assert!(net.failures(DOWN).len() >= 5, "Testaufbau");
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert!(codes(&done.path).is_empty(), "{:?}", events(&done.path));
    assert!(queued(&done.path).is_empty());
    let failed: BTreeMap<_, _> = net
        .failures(DOWN)
        .into_iter()
        .map(|r| (r.url, "Connection Refused".to_string()))
        .collect();
    assert_eq!(unanswered(&done.path), failed);
    let requests = net.requests(DOWN);
    let urls: BTreeSet<_> = requests.iter().map(|r| &r.url).collect();
    assert_eq!(urls.len(), requests.len(), "jede URL genau ein Abruf");
    assert!(requests.last().unwrap().ok, "Testaufbau: wieder da");
}

// spec: CRAWL-149
// spec: CRAWL-097
// acceptance: independent
#[tokio::test(start_paused = true)]
async fn a_failure_counts_only_after_its_retries() {
    let net = Net::new(Site::busy_for(minutes(10)).build());
    net.fail(
        DOWN,
        Fault::after(10, silent(NoResponseReason::ConnectionError, secs(1))),
    );
    let mut cfg = config();
    cfg.http.retries_network = 3;
    cfg.speed.unresponsive.after_s = 10;
    cfg.speed.unresponsive.min_failures = 5;
    let run = start(&net, cfg, "cli").await;
    run.until_paused(DOWN).await;
    let failures = net.failures(DOWN);
    let exhausted: BTreeSet<_> = failures
        .iter()
        .map(|r| &r.url)
        .filter(|u| failures.iter().filter(|r| r.url == **u).count() >= 4)
        .collect();
    assert!(
        exhausted.len() >= 5,
        "nur {} URLs mit ausgeschöpften Wiederholungen: {failures:?}",
        exhausted.len()
    );
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne Fehlschläge“: Fehlschläge mit 45 s Timeout liegen weiter auseinander als das Fenster.
#[tokio::test(start_paused = true)]
async fn slow_timeouts_add_up_beyond_the_window() {
    let net = Net::new(Site::busy_for(minutes(30)).build());
    let hang = silent(NoResponseReason::ConnectionTimeout, secs(45));
    net.fail(DOWN, Fault::after(3, hang));
    let mut cfg = config();
    cfg.speed.threads = 1;
    cfg.http.retries_network = 0;
    let run = start(&net, cfg, "cli").await;
    run.until_paused(DOWN).await;
    let failures = net.failures(DOWN).len();
    assert!((5..=6).contains(&failures), "{failures} Fehlschläge");
    assert!(
        unanswered(&run.path).len() < 5,
        "vor dem Fenster gespeicherte bleiben, die übrigen warten"
    );
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne Fehlschläge“: tote externe Links erscheinen nach `after_s`, während der Crawl läuft.
#[tokio::test(start_paused = true)]
async fn dead_links_are_stored_while_the_crawl_goes_on() {
    let mut site = Site::busy_for(minutes(5));
    let hosts = ["tot1.test", "tot2.test", "tot3.test"];
    site.links = hosts.map(|h| format!("https://{h}/")).to_vec();
    let net = Net::new(site.build());
    for host in hosts {
        net.fail(host, Fault::after(0, REFUSED));
    }
    let run = start(&net, config(), "cli").await;
    while net.failures(hosts[2]).is_empty() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(secs(65)).await;
    wait_file(&run.path, "drei tote Links", |f| {
        number(
            f,
            "SELECT COUNT(*) FROM urls WHERE state = 'done' AND status_code = 0",
        ) == 3
    });
    assert_eq!(run.handle.progress().state, CrawlState::Running);
    assert!(run.handle.progress().paused_hosts.is_empty());
    let done = run.finish().await;
    assert!(codes(&done.path).is_empty());
    for host in hosts {
        assert_eq!(net.requests(host).len(), 1, "{host}");
    }
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne Fehlschläge“: Während ein anderer Host pausiert, warten sie, höchstens 1.000; darüber gehen die ältesten.
#[tokio::test(start_paused = true)]
async fn at_most_a_thousand_single_failures_wait_for_a_paused_host() {
    let mut items: Vec<String> = (1..=20).map(|n| down(&format!("/d{n}.html"))).collect();
    let single: Vec<String> = (0..1_100)
        .map(|n| format!("https://tot{n}.test/"))
        .collect();
    items.extend(single.iter().cloned());
    let net = Net::new(Site::wide().build());
    net.fail(DOWN, Fault::after(0, REFUSED));
    for url in &single {
        let host = url.trim_start_matches("https://").trim_end_matches('/');
        net.fail(host, Fault::after(0, REFUSED));
    }
    let mut cfg = config();
    cfg.speed.threads = 20;
    cfg.speed.unresponsive.auto_resume = false;
    cfg.speed.unresponsive.max_pause_min = 0;
    let source = CrawlSource::List {
        items,
        label: "Liste".into(),
    };
    let run = start_from(&net, cfg, "app", source).await;
    run.until_paused(DOWN).await;
    tokio::time::sleep(secs(90)).await;
    let stored = || unanswered(&run.path);
    wait_file(&run.path, "Fehlschläge über 1.000", |_| {
        stored().len() >= 100
    });
    let stored = stored();
    assert_eq!(stored.len(), 100, "genau die über 1.000");
    let oldest: BTreeSet<&String> = single[..150].iter().collect();
    assert!(
        stored.keys().all(|u| oldest.contains(u)),
        "die ältesten zuerst: {:?}",
        stored.keys().collect::<Vec<_>>()
    );
    let given_up = net.now();
    run.handle.host_action(DOWN, HostAction::GiveUp);
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert_eq!(
        unanswered(&done.path).len(),
        1_120,
        "keine URL geht verloren"
    );
    for url in &single {
        let host = url.trim_start_matches("https://").trim_end_matches('/');
        assert!(net.requests(host).iter().all(|r| r.start < given_up));
    }
}

// spec: CRAWL-149
// acceptance: independent
#[tokio::test(start_paused = true)]
async fn the_probe_interval_doubles_up_to_ten_minutes() {
    let net = Net::new(Site::slowly_busy_for(minutes(50)).build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    let mut cfg = config();
    cfg.speed.unresponsive.max_pause_min = 0;
    let run = start(&net, cfg, "app").await;
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    tokio::time::sleep(minutes(37)).await;
    let probes = net.since(DOWN, paused_at);
    assert_gaps(paused_at, &probes, &[30, 60, 120, 240, 480, 600, 600]);
    assert_eq!(probes.len(), 7, "{probes:?}");
}

// spec: CRAWL-149
// acceptance: independent
// Kriterium 5: ohne automatische Wiederaufnahme kein Prüfabruf; „Fortsetzen“ hebt die Pause ohne Prüfabruf auf. Einzelheit 8: Auch
// danach läuft der Host langsam an.
#[tokio::test(start_paused = true)]
async fn without_auto_resume_only_the_user_ends_the_pause() {
    let site = Site::slowly_busy_for(minutes(40));
    let expected = undisturbed(&site, config()).await;
    let net = Net::new(site.build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    let mut cfg = config();
    cfg.speed.unresponsive.auto_resume = false;
    cfg.speed.unresponsive.max_pause_min = 0;
    let run = start(&net, cfg, "app").await;
    let p = run.until_paused(DOWN).await;
    assert_eq!(p.paused_hosts[0].next_check_s, None);
    let paused_at = net.now();
    net.heal(DOWN);
    tokio::time::sleep(minutes(25)).await;
    assert!(net.since(DOWN, paused_at).is_empty(), "kein Prüfabruf");
    assert!(paused(&run.handle.progress(), DOWN));
    run.handle.host_action(DOWN, HostAction::Resume);
    tokio::time::sleep(secs(1)).await;
    assert!(run.handle.progress().paused_hosts.is_empty());
    let done = run.finish().await;
    assert_slow_start(&net.since(DOWN, paused_at));
    assert_eq!(facts(&done.path), expected);
    assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
}

// spec: CRAWL-149
// acceptance: independent
// Einzelheit 1: `max_pause_min` gilt auch ohne automatische Wiederaufnahme.
#[tokio::test(start_paused = true)]
async fn the_longest_pause_also_ends_without_auto_resume() {
    let net = Net::new(Site::busy_for(minutes(10)).build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    let mut cfg = config();
    cfg.speed.unresponsive.auto_resume = false;
    cfg.speed.unresponsive.max_pause_min = 5;
    let run = start(&net, cfg, "app").await;
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    run.until("aufgegeben", minutes(8), |p| p.paused_hosts.is_empty())
        .await;
    let lasted = (net.now() - paused_at).as_secs();
    assert!((299..=310).contains(&lasted), "{lasted} s");
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert!(net.since(DOWN, paused_at).is_empty(), "keine Prüfabrufe");
    assert_eq!(codes(&done.path), ["host_paused", "host_abandoned"]);
    let stored: BTreeSet<_> = unanswered(&done.path).into_keys().collect();
    assert_eq!(stored, net.waiting_down());
}

/// Statuscode 0 mit diesem Text für diese URLs.
fn refused(urls: &BTreeSet<String>) -> BTreeMap<String, String> {
    urls.iter()
        .map(|u| (u.clone(), "Connection Refused".to_string()))
        .collect()
}

/// Nur diese Adressen von [`DOWN`] sind tot.
fn only_dead(urls: &BTreeSet<String>) -> Fault {
    let mut fault = Fault::after(0, REFUSED);
    fault.only = urls.iter().cloned().collect();
    fault
}

/// Die fünf letzten Seiten der Warteschlange von [`DOWN`].
fn tail() -> BTreeSet<String> {
    [31, 33, 35, 37, 39]
        .map(|n| down(&format!("/t{n}.html")))
        .into()
}

/// Ergebnis des ungestörten Crawls, in dem nur diese URLs nicht antworten.
async fn undisturbed_but(site: &Site, dead: &BTreeSet<String>) -> BTreeSet<Fact> {
    undisturbed(site, config())
        .await
        .into_iter()
        .map(|(url, code, depth, status)| {
            if dead.contains(&url) {
                (url, 0, depth, "Connection Refused".to_string())
            } else {
                (url, code, depth, status)
            }
        })
        .collect()
}

/// Jede abgerufene URL steht genau einmal in der Datei und genau einmal in den Zählern.
fn assert_counted_once(done: &Done, last: &Progress) {
    let urls = facts(&done.path)
        .into_iter()
        .map(|f| f.0)
        .collect::<BTreeSet<_>>();
    let rows = number(
        &open(&done.path),
        "SELECT COUNT(*) FROM urls WHERE state = 'done' AND discovered_via <> 'robots_txt'",
    );
    assert_eq!(rows, urls.len() as i64, "keine zweite Zeile");
    assert_eq!(done.summary.crawled, urls.len() as u64);
    assert_eq!(last.crawled, urls.len() as u64);
    assert_eq!(last.queued, 0);
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkte 1–3: Bleiben nur fünf tote URLs übrig, trifft der Prüfabruf nach 30 s die zuletzt beantwortete
// URL; danach je ein weiterer Versuch, dann endet der Crawl.
#[tokio::test(start_paused = true)]
async fn five_dead_urls_at_the_end_cost_one_probe_and_one_more_try_each() {
    let site = Site::busy_for(Duration::ZERO);
    let dead = tail();
    let expected = undisturbed_but(&site, &dead).await;
    for threads in [1, CrawlConfig::default().speed.threads] {
        let net = Net::new(site.build());
        net.fail(DOWN, only_dead(&dead));
        let mut cfg = config();
        cfg.speed.threads = threads;
        cfg.http.retries_network = 0;
        let run = start(&net, cfg, "cli").await;
        let progress = run.handle.watch();
        run.until_paused(DOWN).await;
        let paused_at = net.now();
        let latest = net.latest(DOWN, 1);
        let done = run.finish().await;
        let ended = net.now();

        assert_eq!(done.summary.state, CrawlState::Completed);
        assert_eq!(done.summary.end_reason, Some(EndReason::QueueEmpty));
        let later = net.since(DOWN, paused_at);
        assert_gaps(paused_at, &later, &[30]);
        assert!(
            latest.contains(&later[0].url),
            "die zuletzt beantwortete URL {latest:?}: {:?}",
            later[0]
        );
        let again: Vec<_> = later[1..].iter().map(|r| r.url.clone()).collect();
        assert_eq!(again.len(), 5, "je ein weiterer Versuch: {again:?}");
        assert_eq!(again.into_iter().collect::<BTreeSet<_>>(), dead);
        assert!(
            ended <= later[0].end + secs(15),
            "Ende {ended:?} nach dem Prüfabruf {:?}",
            later[0]
        );

        assert_eq!(facts(&done.path), expected);
        assert_counted_once(&done, &progress.borrow());
        assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
        assert_eq!(manifest(&done.path, "hosts_given_up").as_deref(), Some("0"));
        assert_eq!(manifest(&done.path, "restricted").as_deref(), Some("0"));
    }
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkte 1 und 2: Der Prüfabruf nimmt eine noch nicht versuchte URL, nicht die toten vor ihr. Die toten
// werden danach je einmal versucht und gespeichert, die lebenden gecrawlt.
#[tokio::test(start_paused = true)]
async fn dead_urls_do_not_hide_the_living_ones_behind_them() {
    let net = Net::new(Site::busy_for(minutes(6)).build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    let mut cfg = config();
    cfg.http.retries_network = 0;
    let run = start(&net, cfg, "cli").await;
    let progress = run.handle.watch();
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    let tried: BTreeSet<_> = net.failures(DOWN).into_iter().map(|r| r.url).collect();
    // Die ersten fünf Fehlschläge bleiben tot, alles andere antwortet wieder.
    let dead: BTreeSet<_> = net
        .failures(DOWN)
        .into_iter()
        .take(5)
        .map(|r| r.url)
        .collect();
    assert_eq!(dead.len(), 5, "Testaufbau");
    net.fail(DOWN, only_dead(&dead));
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);

    let later = net.since(DOWN, paused_at);
    assert_gaps(paused_at, &later, &[30]);
    assert!(
        later[0].ok && !tried.contains(&later[0].url),
        "noch nicht versucht: {:?}",
        later[0]
    );
    for url in &dead {
        let again = later.iter().filter(|r| r.url == *url).count();
        assert_eq!(again, 1, "ein weiterer Versuch: {url}");
    }
    assert_eq!(unanswered(&done.path), refused(&dead));
    assert_eq!(net.waiting_down(), dead, "alle anderen sind beantwortet");
    assert_eq!(net.answered_twice(), Vec::<String>::new());
    assert_counted_once(&done, &progress.borrow());
    assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Gegenprobe: Fällt der Host wirklich aus, als nur noch fünf URLs fehlen, bleibt er pausiert. Kommt er
// wieder, ist das Ergebnis wie ohne Ausfall; sonst wird er aufgegeben. Die bekannten URLs behalten in beiden Fällen ihre Antwort.
#[tokio::test(start_paused = true)]
async fn a_real_outage_at_the_end_still_pauses_the_host() {
    let site = Site::busy_for(Duration::ZERO);
    let expected = undisturbed(&site, config()).await;
    for comes_back in [true, false] {
        let net = Net::new(site.build());
        let mut fault = Fault::after(DOWN_PAGES - 5, REFUSED);
        if comes_back {
            fault = fault.lasting(minutes(3));
        }
        net.fail(DOWN, fault);
        let mut cfg = config();
        cfg.http.retries_network = 0;
        cfg.speed.unresponsive.max_pause_min = 5;
        let run = start(&net, cfg, "cli").await;
        let progress = run.handle.watch();
        run.until_paused(DOWN).await;
        let paused_at = net.now();
        let lost: BTreeSet<_> = net.failures(DOWN).into_iter().map(|r| r.url).collect();
        assert_eq!(lost.len(), 5, "Testaufbau");
        let (newest, latest) = (net.latest(DOWN, 1), net.latest(DOWN, 3));
        let done = run.finish().await;
        assert_eq!(done.summary.state, CrawlState::Completed);
        let probes = net.since(DOWN, paused_at);
        assert_gaps(paused_at, &probes, &[30, 60, 120]);
        // Punkt 5: Jeder Prüfabruf nimmt eine andere der drei zuletzt beantworteten URLs, zuerst die neueste.
        assert!(newest.contains(&probes[0].url), "{newest:?}: {probes:?}");
        let known: BTreeSet<_> = probes[..3].iter().map(|r| r.url.clone()).collect();
        assert_eq!(known.len(), 3, "reihum: {probes:?}");
        assert!(known.is_subset(&latest), "{latest:?}: {probes:?}");
        assert_eq!(net.robots_since(DOWN, paused_at), 0);
        assert_counted_once(&done, &progress.borrow());
        if comes_back {
            assert_eq!(facts(&done.path), expected);
            assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
        } else {
            assert_eq!(probes.len(), 3, "aufgeben ohne Abruf: {probes:?}");
            assert_eq!(unanswered(&done.path), refused(&lost));
            let answered = |all: &BTreeSet<Fact>| -> BTreeSet<Fact> {
                all.iter()
                    .filter(|f| !lost.contains(&f.0))
                    .cloned()
                    .collect()
            };
            assert_eq!(answered(&facts(&done.path)), answered(&expected));
            assert_eq!(codes(&done.path), ["host_paused", "host_abandoned"]);
        }
    }
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 1: Hat der Host nie geantwortet und ist jede URL versucht, gehen die Prüfabrufe reihum.
#[tokio::test(start_paused = true)]
async fn probes_of_a_host_that_never_answered_take_turns() {
    let mut site = Site::busy_for(minutes(12));
    site.links = (1..=5).map(|n| down(&format!("/d{n}.html"))).collect();
    let net = Net::new(site.build());
    net.fail(DOWN, Fault::after(0, REFUSED));
    let mut cfg = config();
    cfg.http.retries_network = 0;
    let run = start(&net, cfg, "cli").await;
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    let tried: BTreeSet<_> = net.failures(DOWN).into_iter().map(|r| r.url).collect();
    assert_eq!(tried.len(), 6, "Testaufbau: Startseite und fünf Links");
    tokio::time::sleep(secs(460)).await;
    let probes = net.since(DOWN, paused_at);
    assert_gaps(paused_at, &probes, &[30, 60, 120, 240]);
    let urls: BTreeSet<_> = probes.into_iter().map(|r| r.url).collect();
    assert_eq!(urls.len(), 4, "jedes Mal eine andere: {urls:?}");
    assert!(urls.is_subset(&tried));
}

/// Auf [`DOWN`] antworten nur die Startseite und d1 bis d4; die übrigen 38 bekannten Seiten sind tot.
fn mostly_dead() -> BTreeSet<String> {
    let mut dead: BTreeSet<_> = (5..=DOWN_CHILDREN)
        .map(|n| down(&format!("/d{n}.html")))
        .collect();
    dead.extend([down("/t1.html"), down("/t3.html")]);
    dead
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 4: 38 tote URLs, bis `max_pause_min` (30 min) wären nur sechs Prüfabrufe möglich. Der zweite
// erkennt den gesunden Host; er wird nie aufgegeben.
#[tokio::test(start_paused = true)]
async fn a_healthy_host_with_many_dead_urls_is_never_given_up() {
    let site = Site::busy_for(Duration::ZERO);
    let dead = mostly_dead();
    let net = Net::new(site.build());
    net.fail(DOWN, only_dead(&dead));
    let mut cfg = config();
    cfg.http.retries_network = 0;
    let run = start(&net, cfg, "cli").await;
    let progress = run.handle.watch();
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    let tried: BTreeSet<_> = net.failures(DOWN).into_iter().map(|r| r.url).collect();
    let newest = net.latest(DOWN, 1);
    let done = run.finish().await;

    let probes = net.since(DOWN, paused_at);
    assert_gaps(paused_at, &probes, &[30, 60]);
    assert!(
        !probes[0].ok && !tried.contains(&probes[0].url),
        "erst eine noch nicht versuchte: {:?}",
        probes[0]
    );
    assert!(
        probes[1].ok && newest.contains(&probes[1].url),
        "dann die zuletzt beantwortete {newest:?}: {:?}",
        probes[1]
    );
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert_eq!(done.summary.end_reason, Some(EndReason::QueueEmpty));
    // Punkt 7: Danach hält ihn keine weitere Pause auf.
    assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
    assert_eq!(unanswered(&done.path), refused(&dead));
    assert_eq!(net.waiting_down(), dead, "alle anderen sind beantwortet");
    assert_counted_once(&done, &progress.borrow());
    assert_eq!(manifest(&done.path, "hosts_given_up").as_deref(), Some("0"));
    assert_eq!(manifest(&done.path, "restricted").as_deref(), Some("0"));
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkte 4 und 5: Bei einem Ausfall wechseln noch nicht versuchte und zuletzt beantwortete URLs ab, die
// beantworteten reihum.
#[tokio::test(start_paused = true)]
async fn probes_alternate_between_untried_and_answered_urls() {
    let net = Net::new(Site::busy_for(Duration::ZERO).build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    let mut cfg = config();
    cfg.http.retries_network = 0;
    cfg.speed.unresponsive.max_pause_min = 0;
    let run = start(&net, cfg, "app").await;
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    let mut tried: BTreeSet<_> = net.failures(DOWN).into_iter().map(|r| r.url).collect();
    let latest = net.latest(DOWN, 3);
    tokio::time::sleep(secs(1_540)).await;
    let probes = net.since(DOWN, paused_at);
    assert_gaps(paused_at, &probes, &[30, 60, 120, 240, 480, 600]);
    let mut known = BTreeSet::new();
    for pair in probes[..6].chunks(2) {
        assert!(
            !latest.contains(&pair[0].url) && tried.insert(pair[0].url.clone()),
            "noch nicht versucht: {pair:?}"
        );
        assert!(
            latest.contains(&pair[1].url) && known.insert(pair[1].url.clone()),
            "eine andere der zuletzt beantworteten {latest:?}: {pair:?}"
        );
    }
    assert!(paused(&run.handle.progress(), DOWN));
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 5: Die zuletzt beantworteten URLs sind inzwischen selbst tot, eine ältere lebt noch.
#[tokio::test(start_paused = true)]
async fn a_known_url_that_died_meanwhile_is_followed_by_the_next_one() {
    let site = Site::busy_for(Duration::ZERO);
    let dead = tail();
    let expected = undisturbed_but(&site, &dead).await;
    for gone in [1, 2] {
        let net = Net::new(site.build());
        net.fail(DOWN, only_dead(&dead));
        let mut cfg = config();
        // Ein Thread: Die Reihenfolge der Antworten ist eindeutig.
        cfg.speed.threads = 1;
        cfg.http.retries_network = 0;
        let run = start(&net, cfg, "cli").await;
        let progress = run.handle.watch();
        run.until_paused(DOWN).await;
        let paused_at = net.now();
        let died = net.latest(DOWN, gone);
        let next = net.latest(DOWN, gone + 1);
        assert_eq!((died.len(), next.len()), (gone, gone + 1), "Testaufbau");
        net.fail(DOWN, only_dead(&dead.union(&died).cloned().collect()));
        let done = run.finish().await;
        assert_eq!(done.summary.state, CrawlState::Completed);

        let probes = net.since(DOWN, paused_at);
        assert_gaps(paused_at, &probes, &[30, 60, 120][..=gone]);
        let failed: BTreeSet<_> = probes[..gone].iter().map(|r| r.url.clone()).collect();
        assert_eq!(failed, died, "{probes:?}");
        assert!(
            probes[gone].ok && next.contains(&probes[gone].url),
            "die nächste {next:?}: {:?}",
            probes[gone]
        );
        assert_eq!(facts(&done.path), expected, "die Antworten bleiben");
        assert_counted_once(&done, &progress.borrow());
        assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
    }
}

// spec: CRAWL-149
// spec: CRAWL-126
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 5: Nach dem Fortsetzen in einem neuen Prozess sind nur noch tote URLs übrig. Der Prüfabruf nimmt
// eine Seite aus der Crawl-Datei.
#[tokio::test(start_paused = true)]
async fn a_new_process_probes_a_page_from_the_crawl_file() {
    let site = Site::busy_for(Duration::ZERO);
    let dead = tail();
    let expected = undisturbed_but(&site, &dead).await;
    let net = Net::new(site.build());
    net.fail(DOWN, only_dead(&dead));
    let mut cfg = config();
    cfg.http.retries_network = 0;
    let run = start(&net, cfg, "cli").await;
    run.until_paused(DOWN).await;
    run.handle.pause();
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Paused);
    assert_eq!(queued(&done.path), dead, "Testaufbau: nur noch tote URLs");
    let answered: BTreeSet<_> = facts(&done.path)
        .into_iter()
        .filter(|f| f.1 > 0 && f.0.contains(DOWN))
        .map(|f| f.0)
        .collect();
    let before = codes(&done.path).len();

    let handle = resume(&net, &done.path, None).await;
    let mut progress = handle.watch();
    progress
        .wait_for(|p| paused(p, DOWN))
        .await
        .expect("Host wird nach dem Fortsetzen wieder pausiert");
    let paused_at = net.now();
    let summary = handle.wait().await.unwrap();
    assert_eq!(summary.state, CrawlState::Completed);
    let later = net.since(DOWN, paused_at);
    assert_gaps(paused_at, &later, &[30]);
    assert!(
        later[0].ok && answered.contains(&later[0].url),
        "gespeicherte Seite: {:?}",
        later[0]
    );
    let again: Vec<_> = later[1..].iter().map(|r| r.url.clone()).collect();
    assert_eq!(again.len(), 5, "je ein weiterer Versuch: {again:?}");
    assert_eq!(again.into_iter().collect::<BTreeSet<_>>(), dead);
    assert_eq!(facts(&done.path), expected);
    let rows = number(
        &open(&done.path),
        "SELECT COUNT(*) FROM urls WHERE state = 'done' AND discovered_via <> 'robots_txt'",
    );
    assert_eq!(rows, expected.len() as i64, "keine zweite Zeile");
    assert_eq!(codes(&done.path)[before..], ["host_paused", "host_resumed"]);
}

// spec: CRAWL-149
// spec: CRAWL-100
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 5: Die robots.txt antwortet, die Seiten hängen. Das ist kein Lebenszeichen, auch nicht nach dem
// Fortsetzen in einem neuen Prozess: Geprüft werden nur Seiten, der Host wird aufgegeben.
#[tokio::test(start_paused = true)]
async fn an_answering_robots_txt_is_no_sign_of_life() {
    for new_process in [false, true] {
        let mut site = Site::busy_for(minutes(15));
        site.links = (1..=5).map(|n| down(&format!("/d{n}.html"))).collect();
        let net = Net::new(site.build());
        let hang = silent(NoResponseReason::ConnectionTimeout, secs(2));
        net.fail(DOWN, Fault::after(0, hang));
        let mut cfg = config();
        cfg.robots.mode = RobotsMode::Respect;
        cfg.http.retries_network = 0;
        cfg.speed.unresponsive.max_pause_min = 5;
        let run = start(&net, cfg, "cli").await;
        run.until_paused(DOWN).await;
        let mut paused_at = net.now();
        assert!(net.robots_since(DOWN, Duration::ZERO) > 0, "Testaufbau");
        let pages: BTreeSet<_> = net.failures(DOWN).into_iter().map(|r| r.url).collect();
        assert_eq!(pages.len(), 6, "Testaufbau: Startseite und fünf Links");
        let path = if new_process {
            run.handle.pause();
            let done = run.finish().await;
            assert_eq!(done.summary.state, CrawlState::Paused);
            let handle = resume(&net, &done.path, None).await;
            let mut progress = handle.watch();
            progress
                .wait_for(|p| paused(p, DOWN))
                .await
                .expect("Host wird nach dem Fortsetzen wieder pausiert");
            paused_at = net.now();
            let summary = handle.wait().await.unwrap();
            assert_eq!(summary.state, CrawlState::Completed);
            // Das Verzeichnis lebt bis zum Ende des Durchlaufs.
            (done.path, done.dir)
        } else {
            let done = run.finish().await;
            assert_eq!(done.summary.state, CrawlState::Completed);
            (done.path, done.dir)
        };
        let probes = net.since(DOWN, paused_at);
        assert_eq!(probes.len(), 3, "{new_process}: {probes:?}");
        assert!(probes.iter().all(|r| pages.contains(&r.url)), "{probes:?}");
        assert_eq!(net.robots_since(DOWN, paused_at), 0, "{new_process}");
        let seen = codes(&path.0);
        assert_eq!(seen.last().unwrap(), "host_abandoned", "{seen:?}");
        let lost: BTreeSet<_> = unanswered(&path.0).into_keys().collect();
        assert_eq!(lost, pages);
        assert_eq!(manifest(&path.0, "hosts_given_up").as_deref(), Some("1"));
    }
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 6: Ohne automatische Wiederaufnahme führt „Fortsetzen“ mit toten URLs zur nächsten Pause; „Jetzt
// prüfen“ trifft die zuletzt beantwortete URL und löst sie auf.
#[tokio::test(start_paused = true)]
async fn without_auto_resume_check_now_settles_the_dead_urls() {
    let site = Site::busy_for(Duration::ZERO);
    let dead = tail();
    let expected = undisturbed_but(&site, &dead).await;
    let net = Net::new(site.build());
    net.fail(DOWN, only_dead(&dead));
    let mut cfg = config();
    cfg.http.retries_network = 0;
    cfg.speed.unresponsive.auto_resume = false;
    cfg.speed.unresponsive.max_pause_min = 0;
    let run = start(&net, cfg, "app").await;
    let progress = run.handle.watch();
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    let newest = net.latest(DOWN, 1);
    tokio::time::sleep(minutes(25)).await;
    assert!(net.since(DOWN, paused_at).is_empty(), "kein Prüfabruf");
    assert!(paused(&run.handle.progress(), DOWN));

    run.handle.host_action(DOWN, HostAction::Resume);
    run.until("fortgesetzt", secs(5), |p| p.paused_hosts.is_empty())
        .await;
    run.until_paused(DOWN).await;
    // Punkt 7 gilt nicht, wenn der Nutzer die Pause beendet hat: keine Gegenprobe.
    let between = net.since(DOWN, paused_at);
    assert!(between.iter().all(|r| dead.contains(&r.url)), "{between:?}");
    let paused_at = net.now();
    tokio::time::sleep(minutes(25)).await;
    assert!(net.since(DOWN, paused_at).is_empty(), "kein Prüfabruf");
    assert!(unanswered(&run.path).is_empty());

    run.handle.host_action(DOWN, HostAction::Check);
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    let later = net.since(DOWN, paused_at);
    assert!(
        later[0].ok && newest.contains(&later[0].url),
        "die zuletzt beantwortete URL {newest:?}: {:?}",
        later[0]
    );
    let again: Vec<_> = later[1..].iter().map(|r| r.url.clone()).collect();
    assert_eq!(again.len(), 5, "je ein weiterer Versuch: {again:?}");
    assert_eq!(again.into_iter().collect::<BTreeSet<_>>(), dead);
    assert_eq!(facts(&done.path), expected);
    assert_counted_once(&done, &progress.borrow());
    let seen = codes(&done.path);
    assert_eq!(
        seen,
        ["host_paused", "host_resumed", "host_paused", "host_resumed"]
    );
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkte 4 und 6: Auch „Jetzt prüfen“ wechselt von der noch nicht versuchten zur zuletzt beantworteten.
#[tokio::test(start_paused = true)]
async fn the_second_check_now_recognises_a_host_with_many_dead_urls() {
    let net = Net::new(Site::busy_for(Duration::ZERO).build());
    net.fail(DOWN, only_dead(&mostly_dead()));
    let mut cfg = config();
    cfg.http.retries_network = 0;
    cfg.speed.unresponsive.auto_resume = false;
    cfg.speed.unresponsive.max_pause_min = 0;
    let run = start(&net, cfg, "app").await;
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    let tried: BTreeSet<_> = net.failures(DOWN).into_iter().map(|r| r.url).collect();
    let newest = net.latest(DOWN, 1);
    tokio::time::sleep(secs(5)).await;
    run.handle.host_action(DOWN, HostAction::Check);
    tokio::time::sleep(secs(5)).await;
    let first = net.since(DOWN, paused_at);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(!first[0].ok && !tried.contains(&first[0].url), "{first:?}");
    assert!(paused(&run.handle.progress(), DOWN));

    run.handle.host_action(DOWN, HostAction::Check);
    run.until("Ende der Pause", secs(5), |p| p.paused_hosts.is_empty())
        .await;
    let second = &net.since(DOWN, paused_at)[1];
    assert!(second.ok && newest.contains(&second.url), "{second:?}");
}

/// Der nächste Prüfabruf: von selbst oder mit „Jetzt prüfen“. Liefert alle Prüfabrufe seit `paused_at`.
async fn next_probe(run: &Run, paused_at: Duration, auto_resume: bool) -> Vec<Req> {
    // `Net::since` zählt nur Abrufe nach `paused_at`; ein Klick im selben Augenblick startet genau dann.
    tokio::time::sleep(Duration::from_millis(1)).await;
    let done = run.net.since(DOWN, paused_at).len();
    if !auto_resume {
        run.handle.host_action(DOWN, HostAction::Check);
    }
    run.until("Prüfabruf", minutes(11), |_| {
        run.net.since(DOWN, paused_at).len() > done
    })
    .await;
    // Der Abruf endet.
    tokio::time::sleep(Duration::from_millis(500)).await;
    run.net.since(DOWN, paused_at)
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 7: 1.000 tote URLs auf einem gesunden Host kosten eine Pause (rund 150 s), danach nur Gegenproben.
// Zeit danach: rund 20 Abrufe im langsamen Wiederanlauf bis zur ersten Gegenprobe, dann ungebremst (Punkt 9), zusammen unter einer Minute.
// Mit 1 s je Abruf wären es über 20 Minuten.
#[tokio::test(start_paused = true)]
async fn a_thousand_dead_urls_cost_a_single_pause() {
    for auto_resume in [true, false] {
        let mut site = Site::busy_for(Duration::ZERO);
        site.links = (1..=1_000).map(|n| down(&format!("/x{n}.html"))).collect();
        let dead: BTreeSet<_> = site.links.iter().cloned().collect();
        let net = Net::new(site.build());
        net.fail(DOWN, only_dead(&dead));
        let mut cfg = config();
        cfg.http.retries_network = 0;
        cfg.speed.unresponsive.auto_resume = auto_resume;
        let run = start(&net, cfg, "app").await;
        let progress = run.handle.watch();
        run.until_paused(DOWN).await;
        let paused_at = net.now();
        for _ in 0..2 {
            next_probe(&run, paused_at, auto_resume).await;
        }
        assert!(run.handle.progress().paused_hosts.is_empty());
        let resumed_at = net.now();
        while !run.handle.is_finished() {
            let p = run.handle.progress();
            assert!(p.paused_hosts.is_empty(), "keine zweite Pause: {p:?}");
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let ended = net.now();
        let done = run.finish().await;
        assert_eq!(done.summary.state, CrawlState::Completed);
        assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);

        let later = net.since(DOWN, resumed_at);
        let limit = resumed_at + secs(60);
        assert!(ended <= limit, "{ended:?} statt höchstens {limit:?}");
        // 1.000 URLs, 200 Gegenproben und einige Wiederholungen.
        assert!(later.len() <= 1_300, "{} Abrufe", later.len());
        assert_eq!(unanswered(&done.path), refused(&dead));
        assert!(net.waiting_down().is_empty(), "alle lebenden beantwortet");
        assert_counted_once(&done, &progress.borrow());
        assert_eq!(manifest(&done.path, "hosts_given_up").as_deref(), Some("0"));
        assert_eq!(manifest(&done.path, "restricted").as_deref(), Some("0"));
    }
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 7: nach je `min_failures` Fehlschlägen sofort eine Gegenprobe auf eine zuletzt beantwortete URL;
// die Fehlschläge werden gespeichert, nicht wiederholt.
#[tokio::test(start_paused = true)]
async fn each_group_of_failures_is_settled_by_one_counter_probe() {
    let dead = mostly_dead();
    let net = Net::new(Site::busy_for(Duration::ZERO).build());
    net.fail(DOWN, only_dead(&dead));
    let mut cfg = config();
    cfg.speed.threads = 1;
    cfg.http.retries_network = 0;
    let run = start(&net, cfg, "cli").await;
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    // Nach einer beantworteten Gegenprobe beginnt die Reihe vorn (Punkt 11): immer die jüngste.
    let latest = net.latest(DOWN, 1);
    run.until("Ende der Pause", minutes(3), |p| p.paused_hosts.is_empty())
        .await;
    let probe = net.since(DOWN, paused_at)[1].clone();
    let held: BTreeSet<_> = net
        .failures(DOWN)
        .into_iter()
        .filter(|r| r.start < probe.start)
        .map(|r| r.url)
        .collect();
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);

    // Die zurückgestellten URLs werden je einmal wiederholt und zählen nicht (Punkt 2).
    let later = net.since(DOWN, probe.start);
    let (again, fresh): (Vec<_>, Vec<_>) = later.into_iter().partition(|r| held.contains(&r.url));
    assert_eq!(again.len(), held.len(), "{again:?}");
    let groups: Vec<_> = fresh.split(|r| r.ok).collect();
    let counter: Vec<_> = fresh.iter().filter(|r| r.ok).collect();
    let untried = dead.len() - held.len();
    assert!(untried >= 10, "Testaufbau: {untried}");
    assert_eq!(counter.len(), untried / 5, "{fresh:?}");
    for (group, probe) in groups.iter().zip(&counter) {
        assert_eq!(group.len(), 5, "{group:?}");
        assert!(latest.contains(&probe.url), "{latest:?}: {probe:?}");
        let waited = probe.start - group[4].end;
        assert!(waited <= secs(2), "sofort: {waited:?} vor {probe:?}");
    }
    let tried = fresh.iter().filter(|r| !r.ok).count();
    assert_eq!(tried, untried, "jede genau einmal");
    assert_eq!(unanswered(&done.path), refused(&dead));
    assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkte 7 und 8: Nach einer solchen Pause fällt der Host wirklich aus. Die eine Gegenprobe scheitert, es
// gilt `after_s`, und der Ausfall hinterlässt keine Fehlerzeilen. Die neue Pause beginnt das Abwechseln von vorn.
#[tokio::test(start_paused = true)]
async fn a_real_outage_after_dead_urls_is_still_recognised() {
    for auto_resume in [true, false] {
        let mut site = Site::busy_for(Duration::ZERO);
        // Weitere lebende Seiten (404 ist eine Antwort), damit bis zum Schluss unversuchte URLs warten.
        site.links = (1..=40).map(|n| down(&format!("/x{n}.html"))).collect();
        let net = Net::new(site.build());
        net.fail(DOWN, Fault::after(10, REFUSED));
        let mut cfg = config();
        cfg.http.retries_network = 0;
        cfg.speed.unresponsive.auto_resume = auto_resume;
        cfg.speed.unresponsive.max_pause_min = 0;
        let run = start(&net, cfg, "app").await;
        let progress = run.handle.watch();
        run.until_paused(DOWN).await;
        let first_pause = net.now();
        next_probe(&run, first_pause, auto_resume).await;
        // Die ersten fünf Fehlschläge sind wirklich tot, alles andere antwortet; der zweite Prüfabruf trifft eine bekannte URL.
        let failures = net.failures(DOWN);
        let held: BTreeSet<_> = failures.iter().map(|r| r.url.clone()).collect();
        let dead: BTreeSet<_> = failures[..5].iter().map(|r| r.url.clone()).collect();
        assert_eq!(dead.len(), 5, "Testaufbau");
        net.fail(DOWN, only_dead(&dead));
        let probes = next_probe(&run, first_pause, auto_resume).await;
        assert!(probes[1].ok && !held.contains(&probes[1].url), "{probes:?}");
        run.until("Zurückgestellte wiederholt", minutes(3), |_| {
            let again: BTreeSet<_> = net
                .since(DOWN, probes[1].start)
                .into_iter()
                .map(|r| r.url)
                .collect();
            again.is_superset(&held) && again.len() >= held.len() + 3
        })
        .await;
        assert!(run.handle.progress().paused_hosts.is_empty());

        // Ausfall des ganzen Hosts.
        let outage = net.now();
        let before = net.requests(DOWN);
        let answered: BTreeSet<_> = before
            .iter()
            .filter(|r| r.ok)
            .map(|r| r.url.clone())
            .collect();
        let mut tried: BTreeSet<_> = before.into_iter().map(|r| r.url).collect();
        let latest = net.latest(DOWN, 1);
        net.fail(DOWN, Fault::after(0, REFUSED));
        run.until_paused(DOWN).await;
        let paused_at = net.now();
        let during = net.since(DOWN, outage);
        let silence = paused_at - during[0].start;
        assert!(silence >= secs(59) && silence <= secs(65), "{silence:?}");
        let counter: Vec<_> = during
            .iter()
            .filter(|r| answered.contains(&r.url))
            .collect();
        assert_eq!(counter.len(), 1, "genau eine Gegenprobe: {during:?}");
        assert!(latest.contains(&counter[0].url), "{latest:?}: {counter:?}");
        let waited = counter[0].start - during[4].end;
        assert!(waited <= secs(2), "sofort: {waited:?}, {during:?}");
        tried.extend(during.into_iter().map(|r| r.url));
        let newest = net.latest(DOWN, 1);

        next_probe(&run, paused_at, auto_resume).await;
        let probes = next_probe(&run, paused_at, auto_resume).await;
        assert!(!tried.contains(&probes[0].url), "unversucht: {probes:?}");
        assert!(newest.contains(&probes[1].url), "{newest:?}: {probes:?}");
        if auto_resume {
            assert_gaps(paused_at, &probes, &[30, 60]);
        }
        assert!(paused(&run.handle.progress(), DOWN));
        let lost: BTreeSet<_> = unanswered(&run.path).into_keys().collect();
        assert!(lost.is_subset(&dead), "keine Fehlerzeilen: {lost:?}");

        net.fail(DOWN, only_dead(&dead));
        next_probe(&run, paused_at, auto_resume).await;
        let done = run.finish().await;
        assert_eq!(done.summary.state, CrawlState::Completed);
        assert_eq!(unanswered(&done.path), refused(&dead));
        assert_counted_once(&done, &progress.borrow());
        assert_eq!(
            codes(&done.path),
            ["host_paused", "host_resumed", "host_paused", "host_resumed"]
        );
    }
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 11: Die toten URLs laufen je 20 s in den Timeout, fünf dauern länger als `after_s`. Trotzdem kommt
// zuerst die Gegenprobe; es bleibt bei einer Pause.
#[tokio::test(start_paused = true)]
async fn slow_dead_urls_are_counter_probed_before_another_pause() {
    let dead = mostly_dead();
    let net = Net::new(Site::busy_for(Duration::ZERO).build());
    let mut fault = only_dead(&dead);
    fault.mode = silent(NoResponseReason::ConnectionTimeout, secs(20));
    net.fail(DOWN, fault);
    let mut cfg = config();
    cfg.speed.threads = 1;
    cfg.http.retries_network = 0;
    let run = start(&net, cfg, "cli").await;
    let progress = run.handle.watch();
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    let untried = dead.len() - net.failures(DOWN).len();
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
    let stored = unanswered(&done.path);
    assert_eq!(stored.keys().cloned().collect::<BTreeSet<_>>(), dead);
    assert!(stored.values().all(|s| s == "Connection Timeout"));
    assert_counted_once(&done, &progress.borrow());
    // Ein Prüfabruf nahm eine unversuchte URL, einer die bekannte; danach je fünf Fehlschläge eine Gegenprobe.
    let answered = net.since(DOWN, paused_at);
    let answered = answered.iter().filter(|r| r.ok).count();
    assert_eq!(answered, 1 + (untried - 1) / 5);
}

/// Größte Zahl gleichzeitiger Abrufe.
fn parallel(requests: &[Req]) -> usize {
    let at = |t: Duration| requests.iter().filter(move |r| r.start <= t && t < r.end);
    let most = requests.iter().map(|r| at(r.start).count()).max();
    most.unwrap_or(0)
}

/// 60 tote URLs vor den lebenden Seiten von [`DOWN`]; nach der ersten Pause des Hosts. Liefert die Abrufe von [`DOWN`] nach dem Prüfabruf,
/// der sie beendet hat, und den Index der ersten beantworteten Gegenprobe darin.
async fn after_the_pause(site: SimSite, cfg: CrawlConfig) -> (Vec<Req>, usize) {
    let dead: BTreeSet<_> = sixty_dead().into_iter().collect();
    let net = Net::new(site);
    net.fail(DOWN, only_dead(&dead));
    let run = start(&net, cfg, "cli").await;
    run.until_paused(DOWN).await;
    let paused_at = net.now();
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
    assert_eq!(unanswered(&done.path), refused(&dead));
    let probe = net.since(DOWN, paused_at)[1].clone();
    assert!(probe.ok, "{probe:?}");
    let later = net.since(DOWN, probe.start);
    let counter = later.iter().position(|r| r.ok).expect("Gegenprobe");
    // Die lebenden Seiten sind noch nicht an der Reihe.
    assert_eq!(later[counter].url, down("/"), "{:?}", later[counter]);
    assert!(later.len() > counter + 30, "Testaufbau: {later:?}");
    (later, counter)
}

fn sixty_dead() -> Vec<String> {
    (1..=60).map(|n| down(&format!("/x{n}.html"))).collect()
}

// spec: CRAWL-149
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkt 9: bis zur ersten beantworteten Gegenprobe langsam, danach mit der eingestellten Parallelität.
#[tokio::test(start_paused = true)]
async fn an_answered_counter_probe_ends_the_slow_start() {
    let mut site = Site::busy_for(Duration::ZERO);
    let healthy = Net::new(site.build());
    let done = start(&healthy, config(), "cli").await.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    let usual = parallel(&healthy.requests(DOWN));
    assert!(usual > 1, "Testaufbau");

    site.links = sixty_dead();
    let mut cfg = config();
    cfg.http.retries_network = 0;
    let (later, counter) = after_the_pause(site.build(), cfg).await;
    assert_slow_start(&later[..counter]);
    let answered = later[counter].end;
    let next = &later[counter + 1..];
    let soon = next.iter().filter(|r| r.start <= answered + secs(1));
    let soon = soon.count();
    assert!(soon >= 10, "nur {soon} Abrufe in der Sekunde danach");
    assert_eq!(parallel(next), usual, "Parallelität wie ohne Pause");
}

// spec: CRAWL-149
// spec: CRAWL-145
// acceptance: independent
// Klarstellung „einzelne tote URLs“, Punkte 7 und 9: Der größere Abstand aus `Crawl-delay` bleibt, auch für die Gegenproben selbst.
#[tokio::test(start_paused = true)]
async fn a_crawl_delay_outlasts_the_counter_probe() {
    let mut site = Site::busy_for(Duration::ZERO);
    site.links = sixty_dead();
    let robots = SimPage {
        status: 200,
        headers: vec![("content-type".into(), "text/plain".into())],
        body: "User-agent: *\nCrawl-delay: 3\n".into(),
        ..SimPage::default()
    };
    let site = site.build().with(&down("/robots.txt"), robots);
    let mut cfg = config();
    cfg.http.retries_network = 0;
    cfg.robots.respect_crawl_delay = true;
    let (later, counter) = after_the_pause(site, cfg).await;
    for pair in later.windows(2) {
        let gap = pair[1].start - pair[0].start;
        assert!(
            gap + Duration::from_millis(5) >= secs(3),
            "{gap:?}: {pair:?}"
        );
    }
    // Nur der Crawl-delay bremst, nichts darüber hinaus.
    let next = &later[counter..counter + 20];
    let took = next[19].start - next[0].start;
    assert!(took <= secs(19 * 3 + 5), "{took:?}");
}

/// Wie die Pause des anderen Hosts endet.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Outcome {
    Answer,
    Resume,
    GiveUp,
}

// spec: CRAWL-149
// acceptance: independent
// Einzelheit 2: Der zurückgehaltene Fehlschlag eines dritten Hosts wird nach einer Antwort oder „Fortsetzen“ erneut abgerufen, nach dem
// Aufgeben gespeichert.
#[tokio::test(start_paused = true)]
async fn a_held_failure_follows_the_outcome_of_the_paused_host() {
    const LONE: &str = "https://tot.test/";
    for outcome in [Outcome::Answer, Outcome::Resume, Outcome::GiveUp] {
        let mut site = Site::busy_for(minutes(5));
        site.links = vec![LONE.into()];
        let net = Net::new(site.build());
        net.fail(DOWN, Fault::after(10, REFUSED));
        net.fail("tot.test", Fault::after(0, REFUSED));
        let mut cfg = config();
        cfg.http.retries_network = 0;
        cfg.speed.unresponsive.auto_resume = false;
        let run = start(&net, cfg, "app").await;
        run.until_paused(DOWN).await;
        tokio::time::sleep(secs(70)).await;
        assert_eq!(net.requests("tot.test").len(), 1, "{outcome:?}: wartet");
        assert!(unanswered(&run.path).is_empty(), "{outcome:?}: wartet");

        net.heal(DOWN);
        net.heal("tot.test");
        let action = match outcome {
            Outcome::Answer => HostAction::Check,
            Outcome::Resume => HostAction::Resume,
            Outcome::GiveUp => HostAction::GiveUp,
        };
        run.handle.host_action(DOWN, action);
        let done = run.finish().await;
        assert_eq!(done.summary.state, CrawlState::Completed);
        let lost = unanswered(&done.path);
        if outcome == Outcome::GiveUp {
            assert_eq!(net.requests("tot.test").len(), 1, "kein neuer Abruf");
            let status = lost.get(LONE).map(String::as_str);
            assert_eq!(status, Some("Connection Refused"));
        } else {
            assert_eq!(net.requests("tot.test").len(), 2, "{outcome:?}");
            assert!(lost.is_empty(), "{outcome:?}: {lost:?}");
        }
    }
}

// spec: CRAWL-149
// acceptance: independent
// Einzelheit 2: Gespeichert wird erst, wenn sonst kein Host mehr pausiert.
#[tokio::test(start_paused = true)]
async fn a_held_failure_waits_for_the_last_paused_host() {
    const SECOND: &str = "zwei.site.test";
    const LONE: &str = "https://tot.test/";
    for last in [HostAction::GiveUp, HostAction::Resume] {
        let resumed = matches!(last, HostAction::Resume);
        let mut site = Site::busy_for(minutes(5));
        site.links = (1..=8)
            .map(|n| format!("https://{SECOND}/z{n}.html"))
            .collect();
        site.links.push(LONE.into());
        let net = Net::new(site.build());
        net.fail(DOWN, Fault::after(10, REFUSED));
        net.fail(SECOND, Fault::after(1, REFUSED));
        net.fail("tot.test", Fault::after(0, REFUSED));
        let mut cfg = config();
        cfg.http.retries_network = 0;
        cfg.speed.unresponsive.auto_resume = false;
        let run = start(&net, cfg, "app").await;
        run.until("zwei Hosts pausiert", minutes(5), |p| {
            p.paused_hosts.len() == 2
        })
        .await;
        run.handle.host_action(DOWN, HostAction::GiveUp);
        tokio::time::sleep(secs(10)).await;
        let given_up = net.waiting_down().len();
        wait_file(&run.path, "der erste Host ist gespeichert", |_| {
            unanswered(&run.path).len() >= given_up
        });
        assert!(!unanswered(&run.path).contains_key(LONE), "wartet weiter");
        assert_eq!(net.requests("tot.test").len(), 1);

        net.heal(SECOND);
        net.heal("tot.test");
        run.handle.host_action(SECOND, last);
        let done = run.finish().await;
        assert_eq!(unanswered(&done.path).contains_key(LONE), !resumed);
        let requests = net.requests("tot.test").len();
        assert_eq!(requests, if resumed { 2 } else { 1 });
    }
}

// spec: CRAWL-149
// acceptance: independent
// Einzelheit 7: Beim Aufgeben gespeicherte URLs zählen zum URL-Limit wie abgerufene.
#[tokio::test(start_paused = true)]
async fn given_up_urls_count_towards_the_url_limit() {
    let net = Net::new(Site::busy_for(minutes(10)).build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    let mut cfg = config();
    cfg.limits.max_urls = 100;
    cfg.speed.unresponsive.auto_resume = false;
    let run = start(&net, cfg, "app").await;
    run.until_paused(DOWN).await;
    run.handle.host_action(DOWN, HostAction::GiveUp);
    let done = run.finish().await;
    assert_eq!(done.summary.end_reason, Some(EndReason::LimitReached));
    assert_eq!(done.summary.crawled, 100);
    assert_eq!(facts(&done.path).len(), 100);
    let stored: BTreeSet<_> = unanswered(&done.path).into_keys().collect();
    assert_eq!(stored, net.waiting_down());
}

// spec: CRAWL-149
// acceptance: independent
// „Jetzt prüfen“: sofort genau ein Abruf; ohne Antwort bleibt die Pause, mit Antwort endet sie. Auch ohne automatische Wiederaufnahme.
#[tokio::test(start_paused = true)]
async fn check_now_sends_one_request_at_once() {
    for auto_resume in [true, false] {
        let net = Net::new(Site::busy_for(minutes(6)).build());
        net.fail(DOWN, Fault::after(10, REFUSED));
        let mut cfg = config();
        cfg.speed.unresponsive.auto_resume = auto_resume;
        cfg.speed.unresponsive.probe_interval_s = 300;
        let run = start(&net, cfg, "app").await;
        run.until_paused(DOWN).await;
        tokio::time::sleep(secs(5)).await;

        let asked = net.now();
        run.handle.host_action("anderer.test", HostAction::Check);
        run.handle.host_action(DOWN, HostAction::Check);
        tokio::time::sleep(secs(2)).await;
        let sent = net.since(DOWN, asked - Duration::from_millis(1));
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert!(sent[0].start <= asked + secs(1), "sofort: {sent:?}");
        assert!(paused(&run.handle.progress(), DOWN));

        net.heal(DOWN);
        run.handle.host_action(DOWN, HostAction::Check);
        tokio::time::sleep(secs(2)).await;
        assert!(run.handle.progress().paused_hosts.is_empty());
        let done = run.finish().await;
        assert!(unanswered(&done.path).is_empty());
        assert_eq!(codes(&done.path), ["host_paused", "host_resumed"]);
    }
}

// spec: CRAWL-149
// spec: CRAWL-154
// acceptance: independent
// Kriterium 6: nach `max_pause_min` bzw. „Host aufgeben“ sind alle wartenden URLs ohne Abruf gespeichert, der Crawl endet regulär.
#[tokio::test(start_paused = true)]
async fn a_given_up_host_is_stored_without_another_request() {
    for by_user in [false, true] {
        let net = Net::new(Site::busy_for(minutes(10)).build());
        let timeout = silent(NoResponseReason::ConnectionTimeout, secs(2));
        net.fail(DOWN, Fault::after(10, timeout));
        let mut cfg = config();
        cfg.speed.unresponsive.max_pause_min = if by_user { 0 } else { 5 };
        let run = start(&net, cfg, "app").await;
        run.until_paused(DOWN).await;
        let paused_at = net.now();
        if by_user {
            tokio::time::sleep(secs(10)).await;
            run.handle.host_action(DOWN, HostAction::GiveUp);
        }
        run.until("aufgegeben", minutes(8), |p| p.paused_hosts.is_empty())
            .await;
        let given_up = net.now();
        let lasted = (given_up - paused_at).as_secs();
        if by_user {
            assert!(lasted <= 12, "{lasted} s");
        } else {
            assert!((299..=310).contains(&lasted), "{lasted} s");
        }
        assert_eq!(run.handle.progress().state, CrawlState::Running);
        let done = run.finish().await;
        assert_eq!(done.summary.state, CrawlState::Completed);
        assert_eq!(done.summary.end_reason, Some(EndReason::QueueEmpty));
        assert!(net.since(DOWN, given_up).is_empty(), "kein weiterer Abruf");
        assert!(net.since(UP, given_up).len() > 30, "der andere Host läuft");

        // Einzelheit 5: der letzte Fehlerstatus der URL selbst, ohne eigenen Versuch `Connection Error`.
        let tried: BTreeSet<_> = net.failures(DOWN).into_iter().map(|r| r.url).collect();
        let expected: BTreeMap<_, _> = net
            .waiting_down()
            .into_iter()
            .map(|url| {
                let status = if tried.contains(&url) {
                    "Connection Timeout"
                } else {
                    "Connection Error"
                };
                (url, status.to_string())
            })
            .collect();
        assert!(tried.len() < expected.len(), "Testaufbau: nie versuchte");
        assert_eq!(unanswered(&done.path), expected);
        let seen = events(&done.path);
        assert_eq!(codes(&done.path), ["host_paused", "host_abandoned"]);
        assert_event(
            &seen[1],
            "host_abandoned",
            DOWN,
            (lasted.saturating_sub(2), lasted + 2),
        );
        assert_eq!(manifest(&done.path, "hosts_given_up").as_deref(), Some("1"));
        assert_eq!(manifest(&done.path, "restricted").as_deref(), Some("1"));
        assert_eq!(
            manifest(&done.path, "queue_remaining").as_deref(),
            Some("0")
        );
    }
}

// spec: CRAWL-149
// acceptance: independent
// `max_pause_min = 0`: im CLI-Betrieb trotzdem 60 min, sonst unbegrenzt.
#[tokio::test(start_paused = true)]
async fn an_unlimited_pause_still_ends_after_an_hour_on_the_command_line() {
    for owner in ["cli", "app"] {
        let net = Net::new(Site::slowly_busy_for(minutes(80)).build());
        net.fail(DOWN, Fault::after(10, REFUSED));
        let mut cfg = config();
        cfg.speed.unresponsive.max_pause_min = 0;
        let run = start(&net, cfg, owner).await;
        run.until_paused(DOWN).await;
        tokio::time::sleep(minutes(59)).await;
        assert!(paused(&run.handle.progress(), DOWN), "{owner}: 59 min");
        tokio::time::sleep(minutes(2)).await;
        let still = paused(&run.handle.progress(), DOWN);
        assert_eq!(still, owner == "app", "{owner}: 61 min");
    }
}

// spec: CRAWL-149
// acceptance: independent
// Kriterium 7: ausgeschaltet enden alle Abrufe sofort als `No Response`.
#[tokio::test(start_paused = true)]
async fn switched_off_every_request_ends_as_no_response() {
    let net = Net::new(Site::busy_for(minutes(3)).build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    let mut cfg = config();
    cfg.speed.unresponsive.enabled = false;
    let run = start(&net, cfg, "cli").await;
    let begin = net.now();
    while net.failures(DOWN).len() < 11 {
        assert!(
            net.now() < begin + secs(30),
            "die Warteschlange läuft durch"
        );
        assert!(run.handle.progress().paused_hosts.is_empty());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let done = run.finish().await;
    assert_eq!(done.summary.state, CrawlState::Completed);
    assert!(codes(&done.path).is_empty());
    let failures = net.failures(DOWN);
    let stored = unanswered(&done.path);
    assert_eq!(stored.len(), failures.len(), "jede URL genau einmal");
    assert!(stored.values().all(|s| s == "Connection Refused"));
}

// spec: CRAWL-149
// acceptance: independent
// Zwei pausierte Hosts werden einzeln geführt und einzeln bedient.
#[tokio::test(start_paused = true)]
async fn two_paused_hosts_are_handled_one_by_one() {
    const SECOND: &str = "zwei.site.test";
    let mut site = Site::busy_for(minutes(8));
    site.links = (1..=8)
        .map(|n| format!("https://{SECOND}/z{n}.html"))
        .collect();
    let net = Net::new(site.build());
    net.fail(DOWN, Fault::after(10, REFUSED));
    net.fail(SECOND, Fault::after(1, REFUSED));
    let run = start(&net, config(), "app").await;
    run.until("zwei Hosts pausiert", minutes(5), |p| {
        p.paused_hosts.len() == 2
    })
    .await;
    net.heal(SECOND);
    run.handle.host_action(DOWN, HostAction::GiveUp);
    run.handle.host_action(SECOND, HostAction::Resume);
    run.until("beide erledigt", secs(5), |p| p.paused_hosts.is_empty())
        .await;
    let done = run.finish().await;
    let lost = unanswered(&done.path);
    assert!(
        !lost.is_empty() && lost.keys().all(|u| u.contains(DOWN)),
        "{lost:?}"
    );
    let ends: BTreeSet<_> = events(&done.path)
        .into_iter()
        .filter(|e| e.0 != "host_paused")
        .map(|(code, message)| (code, message.contains(SECOND)))
        .collect();
    let expected = [("host_abandoned", false), ("host_resumed", true)];
    assert_eq!(
        ends,
        BTreeSet::from(expected.map(|(c, z)| (c.to_string(), z)))
    );
}

// spec: CRAWL-149
// spec: CRAWL-154
// acceptance: independent
// Klarstellung „tote externe Hosts“: nie geantwortet, ein anderer Host antwortet → sofort aufgegeben statt pausiert.
#[tokio::test(start_paused = true)]
async fn a_foreign_host_that_never_answered_is_given_up_at_once() {
    // Einzelheit 4: Eine beantwortete robots.txt zählt nicht als Antwort des Hosts.
    for robots in [RobotsMode::Ignore, RobotsMode::Respect] {
        let mut site = Site::busy_for(minutes(3));
        site.links = foreign(8);
        let net = Net::new(site.build());
        net.fail(FOREIGN, Fault::after(0, REFUSED));
        let mut cfg = config();
        cfg.robots.mode = robots;
        let run = start(&net, cfg, "cli").await;
        while !run.handle.is_finished() {
            let p = run.handle.progress();
            assert!(p.paused_hosts.is_empty(), "wird nicht pausiert: {p:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let ended = net.now();
        let done = run.finish().await;
        assert_eq!(done.summary.state, CrawlState::Completed);
        assert!(ended < minutes(5), "der Crawl wartet nicht: {ended:?}");
        assert_eq!(codes(&done.path), ["host_abandoned"]);
        assert!(events(&done.path)[0].1.contains(FOREIGN));
        let tried: BTreeSet<_> = net.failures(FOREIGN).into_iter().map(|r| r.url).collect();
        let expected: BTreeMap<_, _> = foreign(8)
            .into_iter()
            .map(|url| {
                let status = if tried.contains(&url) {
                    "Connection Refused"
                } else {
                    "Connection Error"
                };
                (url, status.to_string())
            })
            .collect();
        assert_eq!(unanswered(&done.path), expected);
        assert_eq!(manifest(&done.path, "hosts_given_up").as_deref(), Some("0"));
        assert_eq!(manifest(&done.path, "restricted").as_deref(), Some("0"));
    }
}

// spec: CRAWL-149
// acceptance: independent
// Gegenprobe: Ein externer Host mit früherer Antwort und ein interner ohne jede Antwort werden pausiert.
#[tokio::test(start_paused = true)]
async fn a_foreign_host_with_an_answer_and_a_silent_own_host_are_paused() {
    let own = (1..=8).map(|n| down(&format!("/d{n}.html"))).collect();
    for (host, answers, links) in [(FOREIGN, 2, foreign(10)), (DOWN, 0, own)] {
        let mut site = Site::busy_for(minutes(5));
        site.links = links;
        let net = Net::new(site.build());
        net.fail(host, Fault::after(answers, REFUSED));
        let mut cfg = config();
        cfg.robots.mode = RobotsMode::Ignore;
        let run = start(&net, cfg, "cli").await;
        run.until_paused(host).await;
        net.heal(host);
        let done = run.finish().await;
        assert!(unanswered(&done.path).is_empty(), "{host}");
        assert_eq!(codes(&done.path), ["host_paused", "host_resumed"], "{host}");
    }
}

// spec: CRAWL-149
// acceptance: independent
// Gegenprobe: Fällt alles aus, ist es wohl die eigene Verbindung; auch der nie erreichte externe Host wird nur pausiert.
#[tokio::test(start_paused = true)]
async fn when_everything_is_silent_the_unknown_foreign_host_waits_too() {
    let mut site = Site::wide();
    site.links = foreign(8);
    let mut cfg = config();
    cfg.robots.mode = RobotsMode::Ignore;
    let expected = undisturbed(&site, cfg.clone()).await;
    let net = Net::new(site.build());
    // Nur die Startseite kommt noch an.
    net.fail(UP, Fault::after(1, REFUSED));
    net.fail(DOWN, Fault::after(0, REFUSED));
    net.fail(FOREIGN, Fault::after(0, REFUSED));
    let run = start(&net, cfg, "cli").await;
    run.until("beide Hosts pausiert", minutes(5), |p| {
        paused(p, UP) && paused(p, FOREIGN)
    })
    .await;
    for host in [UP, DOWN, FOREIGN] {
        net.heal(host);
    }
    let done = run.finish().await;
    assert!(!codes(&done.path).contains(&"host_abandoned".to_string()));
    // Einzelheit 2: Auch der einzelne Fehlschlag von down.site.test wird erneut abgerufen.
    assert_eq!(facts(&done.path), expected);
}

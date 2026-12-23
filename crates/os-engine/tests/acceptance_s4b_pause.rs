// acceptance: independent
//! Unabhängige Abnahmetests zum Fallenwächter (01 CRAWL-153, CRAWL-126, CRAWL-131), Teil 3: Pausieren und Fortsetzen,
//! geänderte Schwellen in der Pause, viele Threads, „Neu crawlen“ und Hinzufügen von Hand.

mod acceptance_s45b_support;

use acceptance_s45b_support::*;
use os_model::{CrawlConfig, TrapGuardSignal};
use os_store::{CrawlFile, OpenMode};

fn same() -> Reply {
    page::<&str>("Immer dieselbe Seite", &[])
}

/// Alle vier bremsenden Signale, über den ganzen Crawl verteilt: Seite `/s/<x>` (eine Kette aus 20 Seiten) verlinkt je drei
/// Adressen jedes Signals und die nächste Seite der Kette.
fn stream(a: &Ask) -> Option<Reply> {
    let mut l: Vec<String> = Vec::new();
    match a.segments().as_slice() {
        [] => l.push("/s/a".into()),
        ["s", c] => {
            let i = u32::from(c.as_bytes()[0] - b'a');
            for n in i * 3 + 1..=i * 3 + 3 {
                l.push(format!("/r/r/r/n{n}"));
                l.push(format!("/1/2a/3a/4a/5a/6a/7a/8a/9a/10a/t{n}"));
                l.push(format!("/q?a{}=1&b=1&v={n}", n % 11));
                l.push(format!("/gleich/{n}"));
            }
            if i < 19 {
                l.push(format!("/s/{}", char::from(b'b' + i as u8)));
            }
        }
        ["gleich", _] => return Some(same()),
        _ => {}
    }
    Some(page(&a.target, &l))
}

fn config() -> CrawlConfig {
    with(guard(), |c| {
        c.trap_guard.evidence_pages = 20;
        c.trap_guard.param_sets = 9;
        c.trap_guard.param_extra_urls = 12;
        c.trap_guard.content_min_pages = 25;
        c.trap_guard.level_factor = 1.2;
        c.trap_guard.level_min_urls = 5;
        c.trap_guard.level_share = 10;
    })
}

/// Belege ohne `level`.
fn check_reference(c: &Crawl) {
    let e = brakes(&c.path);
    let short: Vec<_> = e.iter().map(Evidence::short).collect();
    // params: Jede Adresse trägt drei Namen, die Menge wechselt mit n mod 11. Mit n = 9 ist die neunte Menge erreicht:
    // 8 + 12 = 20 aufgenommen. content: gesperrt nach 25 gleichen Seiten. Seite i verlinkt 3 Adressen; 25 sind erst
    // abgerufen, wenn alle 27 der ersten neun Seiten gefunden und eingereiht sind.
    assert_eq!(
        short,
        [
            ("depth", e[0].pattern.as_str(), 20, 40),
            ("content", "site.test/gleich/{n}", 27, 33),
            ("params", "site.test/q", 20, 40),
            ("repeat", "site.test/r/", 20, 40),
        ]
    );
    assert_eq!(e[2].detail["param_sets"], 9);
    assert_eq!(e[1].detail["pages"], 25);
}

// spec: CRAWL-153
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pausing_anywhere_in_a_trap_changes_nothing() {
    let reference = crawl(&site(stream), config()).await;
    check_reference(&reference);
    assert_consistent(&reference);
    let want = reference.fetcher.log();
    let slow = site(stream).delay(8);
    for at in [3usize, 20, 60, 90, 100] {
        assert!(at < want.len(), "{}", want.len());
        let c = paused(&slow, config(), |f| f.log().len() >= at).await;
        assert!(
            evidence(&c.path).iter().all(|e| e.signal != "level"),
            "Klärung 10: kein Beleg `level` bei einer Pause"
        );
        assert_consistent(&c);
        let mut all = c.fetcher.log();
        assert!(
            all.len() < want.len(),
            "Voraussetzung: vor dem Ende pausiert"
        );
        let c = c.resume(&site(stream), |_| {}).await;
        all.extend(c.fetcher.log());
        assert_no_duplicates(&all);
        assert_eq!(set(&all), set(&want), "Pause nach {at} Abrufen");
        assert_eq!(
            evidence(&c.path),
            evidence(&reference.path),
            "Pause nach {at} Abrufen"
        );
        assert_consistent(&c);
    }
}

// spec: CRAWL-153
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn many_pauses_in_a_row_admit_no_more_than_none() {
    let reference = crawl(&site(stream), config()).await;
    let slow = site(stream).delay(8);
    let mut c = paused(&slow, config(), |f| f.log().len() >= 5).await;
    let mut all = c.fetcher.log();
    for _ in 0..6 {
        c = c
            .resume_live(&slow, |_| {})
            .await
            .pause_when(|f| f.log().len() >= 10)
            .await;
        all.extend(c.fetcher.log());
    }
    let c = c.resume(&site(stream), |_| {}).await;
    all.extend(c.fetcher.log());
    assert_no_duplicates(&all);
    assert_eq!(set(&all), set(&reference.fetcher.log()));
    assert_eq!(evidence(&c.path), evidence(&reference.path));
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_threads_keep_the_limits_with_and_without_a_pause() {
    let cfg = || with(config(), |c| c.speed.threads = 10);
    let check = |c: &Crawl, all: &[String]| {
        assert_no_duplicates(all);
        let n = |p: &str| all.iter().filter(|x| x.starts_with(&u(p))).count();
        assert_eq!((n("/s/"), n("/r/"), n("/1/"), n("/q?")), (20, 20, 20, 20));
        // Gesperrt wird frühestens nach 25 gleichen Seiten; bis dahin eingereihte werden noch abgerufen.
        assert!((25..=60).contains(&n("/gleich/")), "{}", n("/gleich/"));
        for e in brakes(&c.path) {
            assert_eq!(e.admitted + e.rejected, 60, "{e:?}");
        }
        assert_consistent(c);
    };
    let c = crawl(&site(stream).delay(2), cfg()).await;
    check(&c, &c.fetcher.log());

    let c = paused(&site(stream).delay(8), cfg(), |f| f.log().len() >= 50).await;
    let mut all = c.fetcher.log();
    let c = c.resume(&site(stream).delay(1), |_| {}).await;
    all.extend(c.fetcher.log());
    check(&c, &all);
}

// ---------------------------------------------------------------------------------------------------------
// Änderungen in der Pause
// ---------------------------------------------------------------------------------------------------------

/// Phase 1: `/` → `/r/r/r/n1` … `/n6`, `/gleich/1` … `/6`, `/warte` (langsam). Phase 2: `/warte` → `/h` → `n1` … `n12`
/// und `/gleich/1` … `/12`.
fn phases() -> Site {
    let both = |k: u32| {
        let mut l = range("/r/r/r/n", 1..=k);
        l.extend(range("/gleich/", 1..=k));
        l
    };
    let mut first = both(6);
    first.push("/warte".into());
    let (first, late) = (page("Start", &first), page("H", &both(12)));
    site(move |a| {
        Some(match a.target.as_str() {
            "/" => first.clone(),
            "/warte" => page("Warte", &["/h"]).slow(1_500),
            "/h" => late.clone(),
            t if t.starts_with("/gleich/") => same(),
            t => page::<&str>(t, &[]),
        })
    })
}

async fn after_phase_one(cfg: CrawlConfig) -> Crawl {
    let c = paused(&phases(), cfg, |f| f.count("/warte") == 1).await;
    assert_eq!(c.fetcher.count("/h"), 0, "Voraussetzung");
    c
}

// spec: CRAWL-153
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn thresholds_changed_in_the_pause_apply_to_new_finds_only() {
    // Phase 1 mit drei Plätzen: 1 bis 3 aufgenommen, 4 bis 6 abgewiesen.
    let start = || async {
        let c = after_phase_one(guard()).await;
        assert_eq!(c.fetched("/r/"), full(&range("/r/r/r/n", 1..=3)));
        assert_eq!(trapped(&c.path), full(&range("/r/r/r/n", 4..=6)));
        c
    };
    // Auf fünf erhöht: 7 und 8 passen noch, 4 bis 6 bleiben abgewiesen.
    let c = start()
        .await
        .resume(&phases(), |c| c.trap_guard.evidence_pages = 5)
        .await;
    assert_eq!(c.fetched("/r/"), full(&range("/r/r/r/n", 7..=8)));
    let e = only(&c.path);
    assert_eq!((e.admitted, e.rejected), (5, 7));
    assert_consistent(&c);

    // Wächter ausgeschaltet: Neues wird aufgenommen, bereits Abgewiesenes nicht nachgeholt, der Beleg bleibt.
    let c = start()
        .await
        .resume(&phases(), |c| c.trap_guard.enabled = false)
        .await;
    assert_eq!(c.fetched("/r/"), full(&range("/r/r/r/n", 7..=12)));
    assert_eq!(trapped(&c.path), full(&range("/r/r/r/n", 4..=6)));
    assert_eq!(evidence(&c.path).len(), 1);
    assert_eq!(number(&c.path, "discarded_trap_guard"), 3);

    // Erst in der Pause eingeschaltet: Was schon aufgenommen ist, zählt mit; sechs von acht Plätzen sind belegt. Ob auch die
    // Inhalte früherer Seiten zählen, sagt die Spezifikation nicht (Lücke im Bericht).
    let c = after_phase_one(plain()).await;
    assert_eq!(c.fetched("/r/").len(), 6);
    let c = c
        .resume(&phases(), |c| {
            c.trap_guard.enabled = true;
            c.trap_guard.evidence_pages = 8;
        })
        .await;
    assert_eq!(c.fetched("/r/"), full(&range("/r/r/r/n", 7..=8)));
    assert_consistent(&c);
}

// spec: CRAWL-153
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lower_content_minimum_applies_from_the_resume_on() {
    // „Geänderte … Schwellen gelten ab dem Fortsetzen für neu gefundene URLs.“ Vor der Pause sind sechs gleiche Seiten
    // abgerufen; mit einer Mindestzahl von sechs ist die Bedingung von `content` beim Fortsetzen erfüllt, die danach
    // gefundenen Adressen 7 bis 12 werden also abgewiesen.
    let c = after_phase_one(guard()).await;
    assert_eq!(c.fetched("/gleich/").len(), 6, "Voraussetzung");
    let c = c
        .resume(&phases(), |c| c.trap_guard.content_min_pages = 6)
        .await;
    assert_eq!(
        c.fetched("/gleich/"),
        Vec::<String>::new(),
        "Belege: {:#?}",
        evidence(&c.path)
    );
    assert_consistent(&c);
}

// spec: CRAWL-153
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_locked_pattern_stays_locked_after_the_pause() {
    let cfg = with(guard(), |c| {
        c.trap_guard.signals = vec![TrapGuardSignal::Content];
        c.trap_guard.content_min_pages = 6;
    });
    let c = after_phase_one(cfg).await;
    assert_eq!(
        only(&c.path).short(),
        ("content", "site.test/gleich/{n}", 6, 0)
    );
    let c = c.resume(&phases(), |_| {}).await;
    assert_eq!(c.fetched("/gleich/"), Vec::<String>::new());
    assert_eq!(
        only(&c.path).short(),
        ("content", "site.test/gleich/{n}", 6, 6)
    );
    assert_eq!(only(&c.path).detail["pages"], 6);
    assert_consistent(&c);
}

// spec: CRAWL-153
// spec: CRAWL-066
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn level_is_renewed_at_every_end_and_never_doubled() {
    // Klärung 10: Der erste Lauf endet an der URL-Grenze (Start und die ersten 12 Seiten), der zweite an der leeren
    // Warteschlange. Tiefe 1: zuerst 12, am Ende 15 Seiten nach einer; Tiefe 2: 40 nach 15.
    let cfg = with(guard(), |c| {
        c.limits.max_urls = 13;
        c.trap_guard.signals = vec![TrapGuardSignal::Level];
        c.trap_guard.level_factor = 2.0;
        c.trap_guard.level_min_urls = 10;
        c.trap_guard.level_share = 50;
    });
    let start = page("Start", &range("/p/", 1..=15));
    let web = site(move |a| {
        Some(match a.target.as_str() {
            "/" => start.clone(),
            "/p/1" => page("Eins", &range("/k/", 1..=40)),
            t => page::<&str>(t, &[]),
        })
    });
    let c = crawl(&web, cfg).await;
    assert_eq!(
        text_key(&c.path, "end_reason").as_deref(),
        Some("limit_reached")
    );
    // Aufgenommen sind alle 15, abgerufen 12.
    let e = only(&c.path);
    assert_eq!(e.short(), ("level", "site.test/p/{n}", 15, 0));
    assert_eq!(e.detail["pattern_pages"], 12);
    let c = c.resume(&web, |c| c.limits.max_urls = 1_000).await;
    let e = evidence(&c.path);
    let short: Vec<_> = e
        .iter()
        .map(|e| {
            (
                e.pattern.as_str(),
                e.detail["pattern_pages"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(short, [("site.test/k/{n}", 40), ("site.test/p/{n}", 15)]);
}

// ---------------------------------------------------------------------------------------------------------
// „Neu crawlen“, Hinzufügen von Hand
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-153
// spec: CRAWL-131
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recrawling_and_adding_by_hand_are_exempt() {
    let c = after_phase_one(guard()).await;
    // Neu crawlen einer abgewiesenen Adresse.
    assert_eq!(
        c.recrawl(&phases(), &["/r/r/r/n5"]).await,
        full(&["/r/r/r/n5"])
    );
    assert_eq!(trapped(&c.path), full(&["/r/r/r/n4", "/r/r/r/n6"]));
    assert_eq!(only(&c.path).rejected, 2);
    // Von Hand: eine abgewiesene und eine neue Adresse.
    {
        let mut file = CrawlFile::open(&c.path, OpenMode::ReadWrite).unwrap();
        let cfg = file.config().unwrap();
        let s = os_engine::lifecycle::add_urls_to_file(
            &mut file,
            &full(&["/r/r/r/n4", "/r/r/r/hand"]),
            &cfg,
        )
        .unwrap();
        assert_eq!((s.added, s.duplicates, s.excluded), (2, 0, 0));
    }
    let c = c.resume(&phases(), |_| {}).await;
    assert_eq!(
        sorted(c.fetched("/r/")),
        sorted(full(&["/r/r/r/n4", "/r/r/r/hand"]))
    );
    // n6 und n7 bis n12
    assert_eq!(trapped(&c.path).len(), 7);
    assert_consistent(&c);
}

// spec: CRAWL-153
// spec: CRAWL-131
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recrawled_pages_do_not_count_twice_for_content() {
    // Nachtrag 3: Sechs gleiche Seiten, alle neu gecrawlt; bei einer Mindestzahl von neun fehlen danach noch drei. `/h`
    // verlinkt 7 bis 12 auf einmal, sie werden also alle eingereiht; der Beleg nennt neun gemessene Seiten.
    let cfg = with(guard(), |c| {
        c.trap_guard.signals = vec![TrapGuardSignal::Content];
        c.trap_guard.content_min_pages = 9;
    });
    let c = after_phase_one(cfg).await;
    let l = range("/gleich/", 1..=6);
    assert_eq!(c.recrawl(&phases(), &l).await.len(), 6);
    assert!(evidence(&c.path).is_empty());
    let c = c.resume(&phases(), |_| {}).await;
    assert_eq!(c.fetched("/gleich/"), full(&range("/gleich/", 7..=12)));
    let e = only(&c.path);
    assert_eq!((e.detail["pages"].as_i64(), e.rejected), (Some(9), 0));
}

// acceptance: independent
//! Unabhängige Abnahmetests: Budget für externe Prüfungen (01 CRAWL-156, `limits.max_external_urls` und
//! `limits.max_external_urls_per_host`).
//!
//! Erwartungswerte stammen nur aus der Spezifikation (CRAWL-156 samt Nachtrag vom 22.12.2026, „Klärungen vor dem Bau
//! von S4 und S5“, CRAWL-017, CRAWL-030, CRAWL-045, CRAWL-101, CRAWL-154). Geprüft wird von außen: Binary, Request-Log
//! der Fixture-Hosts, `q_manifest`, `q_urls` und CSV-Export.

#[path = "acceptance_s5a_support/mod.rs"]
mod support;

use std::collections::BTreeSet;

use support::*;

fn ext(host: &str, n: usize) -> String {
    format!("http://{host}/{n}")
}

/// Startseite mit diesen Links; fremde Ziele brauchen keine Route (404 ist ein Status wie jeder andere).
async fn site_with(links: &[String]) -> Fixture {
    serve(&[page(S, "/", links)]).await
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_total_budget_of_100_checks_exactly_100_of_300_urls_on_three_hosts() {
    let links: Vec<String> = (0..300)
        .map(|n| ext(["f1.test", "f2.test", "f3.test"][n % 3], n))
        .collect();
    let fx = site_with(&links).await;
    let d = crawl(&fx, &["limits.max_external_urls=100"]).await;

    let asked = foreign_requests(&fx.site);
    assert_eq!(asked.len(), 100);
    assert_eq!(asked.iter().collect::<BTreeSet<_>>().len(), 100);
    assert!(fx.site.requests().iter().all(|r| r.method == "GET"));
    assert_external(&d.file, 100, 200);
    assert_unrestricted(&d.file);

    let all = rows(&d.file);
    let external: Vec<_> = all.iter().filter(|(_, r)| !r.internal).collect();
    assert_eq!(external.len(), 300);
    let skipped: Vec<_> = external.iter().filter(|(_, r)| !r.crawled).collect();
    assert_eq!(skipped.len(), 200);
    assert!(skipped.iter().all(|(_, r)| r.code.is_none()));
    // Die Links bleiben gespeichert.
    assert_eq!(link_targets(&d.file, "http://site.test/").len(), 300);

    // Eigener Grund und eigener Statustext, unterscheidbar von „Crawlen: aus“ (Klärung 13).
    let fx_off = site_with(&links).await;
    let off = crawl(&fx_off, &["spider.external.crawl=false"]).await;
    assert!(foreign_requests(&fx_off.site).is_empty());
    assert_external(&off.file, 0, 0);
    let budget_reasons: BTreeSet<_> = skipped.iter().map(|(a, _)| reason(&d.file, a)).collect();
    assert_eq!(budget_reasons.len(), 1, "{budget_reasons:?}");
    let budget_reason = budget_reasons.into_iter().next().unwrap();
    assert!(budget_reason.is_some());
    assert_ne!(budget_reason, reason(&off.file, &links[0]));

    let (shown, shown_off) = (
        exported(&d, "External").await,
        exported(&off, "External").await,
    );
    let texts: BTreeSet<_> = skipped.iter().map(|(a, _)| shown[*a].clone()).collect();
    assert_eq!(texts.len(), 1, "{texts:?}");
    let (code, status) = texts.into_iter().next().unwrap();
    assert_eq!(code, "");
    assert!(!status.is_empty(), "kein Statustext");
    assert_ne!(status, shown_off[&links[0]].1);
    assert_eq!(
        shown.values().filter(|(_, s)| *s == status).count(),
        200,
        "Statustext und Zähler"
    );
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_ten_threads_the_budget_stays_an_upper_bound() {
    let mut routes = Vec::new();
    let inner: Vec<String> = (0..10).map(|n| format!("/p{n}")).collect();
    routes.push(page(S, "/", &inner));
    for n in 0..10 {
        let links: Vec<String> = (0..12).map(|k| ext(E, n * 12 + k)).collect();
        routes.push(page(S, &format!("/p{n}"), &links));
    }
    let fx = serve(&routes).await;
    let d = crawl(&fx, &["speed.threads=10", "limits.max_external_urls=30"]).await;
    let asked = foreign_requests(&fx.site).len() as u64;
    assert!(asked <= 30, "{asked}");
    assert_external(&d.file, asked, 120 - asked);
    assert_eq!(requests(&fx.site, S).len(), 11);
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_total_budget_is_exact_below_at_and_above_the_number_of_urls() {
    let links: Vec<String> = (1..=3).map(|n| ext(E, n)).collect();
    for (budget, checked, skipped) in [(1, 1, 2), (2, 2, 1), (3, 3, 0), (4, 3, 0), (0, 3, 0)] {
        let fx = site_with(&links).await;
        let set = format!("limits.max_external_urls={budget}");
        let d = crawl(&fx, &[&set]).await;
        assert_eq!(
            foreign_requests(&fx.site).len() as u64,
            checked,
            "Budget {budget}"
        );
        assert_external(&d.file, checked, skipped);
        assert_unrestricted(&d.file);
    }
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_budget_per_host_is_exact_and_counts_each_host_on_its_own() {
    // Je Host 1, 2 und 3 URLs bei einer Grenze von 2: nur die dritte des dritten Hosts entfällt.
    let links = vec![
        ext("f1.test", 1),
        ext("f2.test", 1),
        ext("f2.test", 2),
        ext("f3.test", 1),
        ext("f3.test", 2),
        ext("f3.test", 3),
    ];
    let fx = site_with(&links).await;
    let d = crawl(&fx, &["limits.max_external_urls_per_host=2"]).await;
    assert_eq!(requests(&fx.site, "f1.test"), ["/1"]);
    assert_eq!(requests(&fx.site, "f2.test"), ["/1", "/2"]);
    assert_eq!(requests(&fx.site, "f3.test"), ["/1", "/2"]);
    assert_external(&d.file, 5, 1);
    assert!(!row(&d.file, &ext("f3.test", 3)).crawled);
    assert_unrestricted(&d.file);
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_url_refused_by_its_host_budget_takes_no_place_in_the_total_budget() {
    let links = vec![
        ext("f1.test", 1),
        ext("f1.test", 2),
        ext("f1.test", 3),
        ext("f2.test", 1),
        ext("f2.test", 2),
    ];
    let fx = site_with(&links).await;
    let d = crawl(
        &fx,
        &[
            "limits.max_external_urls=3",
            "limits.max_external_urls_per_host=2",
        ],
    )
    .await;
    assert_eq!(
        foreign_requests(&fx.site),
        ["f1.test/1", "f1.test/2", "f2.test/1"]
    );
    assert_external(&d.file, 3, 2);
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_host_budget_ignores_scheme_port_and_letter_case_but_not_the_subdomain() {
    // Klärung 5: Hostname ohne Schema und Port. Jede weitere Schreibweise von ext.test ist über dem Budget 1.
    let same = [
        "http://ext.test:8081/2",
        "https://ext.test/3",
        "https://ext.test:8443/4",
        "http://EXT.test/5",
    ];
    let mut links = vec!["http://ext.test/1".to_owned()];
    links.extend(same.iter().map(|s| (*s).to_owned()));
    links.push("http://sub.ext.test/6".to_owned());
    let fx = site_with(&links).await;
    let d = crawl(&fx, &["limits.max_external_urls_per_host=1"]).await;
    assert_eq!(foreign_requests(&fx.site), ["ext.test/1", "sub.ext.test/6"]);
    assert_external(&d.file, 2, 4);

    // Auch wenn die abweichende Schreibweise zuerst kommt: beide Ports gehören zum Fixture-Server, die Zuordnung ohne
    // Port lässt den Port der URL stehen.
    let links = strings(&["http://ext.test:{{PORT2}}/2", "http://ext.test:{{PORT}}/1"]);
    let fx = site_with(&links).await;
    let env = Env::new();
    let args = crawl_args(
        &format!("http://site.test:{}/", fx.site.port()),
        "*.test=127.0.0.1",
        &["limits.max_external_urls_per_host=1"],
        &[],
    );
    let r = run(&env, args).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(foreign_requests(&fx.site), ["ext.test/2"]);
    assert_external(&only_file(&env), 1, 1);
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_url_linked_from_many_pages_counts_once_whether_checked_or_skipped() {
    let both = [ext(E, 1), ext(E, 2)];
    let with_both = |p: &str| page(S, p, &both);
    let fx = serve(&[
        page(
            S,
            "/",
            &["http://ext.test/1", "http://ext.test/2", "/a", "/b", "/c"],
        ),
        with_both("/a"),
        with_both("/b"),
        with_both("/c"),
    ])
    .await;
    let d = crawl(&fx, &["limits.max_external_urls=1"]).await;
    assert_eq!(foreign_requests(&fx.site), ["ext.test/1"]);
    assert_external(&d.file, 1, 1);
}

// spec: CRAWL-156
// spec: CRAWL-045
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_resources_share_the_budget_and_internal_urls_never_use_it() {
    let inner = [
        img("http://ext.test/1.png"),
        img("http://ext.test/2.png"),
        img("http://ext.test/3.png"),
        img("/innen.png"),
        a("/a"),
        a("/b"),
    ]
    .concat();
    let mut innen = text(S, "/innen.png", 200, "x");
    innen.content_type = Some("image/png".into());
    let fx = serve(&[html(S, "/", &inner), leaf(S, "/a"), leaf(S, "/b"), innen]).await;
    let d = crawl(&fx, &["limits.max_external_urls=2"]).await;
    assert_eq!(foreign_requests(&fx.site).len(), 2);
    assert_external(&d.file, 2, 1);
    let own: BTreeSet<String> = requests(&fx.site, S).into_iter().collect();
    assert_eq!(
        own,
        strings(&["/", "/a", "/b", "/innen.png"])
            .into_iter()
            .collect()
    );
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nofollow_links_are_neither_checked_nor_counted_as_skipped() {
    // „Externe nofollow-Links folgen“ ist aus: Der Grund ist nicht das Budget, und es wird kein Platz verbraucht.
    let inner = format!(
        "<a rel=\"nofollow\" href=\"{}\">n</a>{}{}",
        ext(E, 1),
        a(&ext(E, 2)),
        a(&ext(E, 3))
    );
    let fx = serve(&[html(S, "/", &inner)]).await;
    let d = crawl(&fx, &["limits.max_external_urls=1"]).await;
    assert_eq!(foreign_requests(&fx.site), ["ext.test/2"]);
    assert_external(&d.file, 1, 1);
}

// ---------------------------------------------------------------------------------------------------------
// Weiterleitungen (Klärung 4)
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_targets_of_internal_redirects_use_the_budget() {
    let fx = serve(&[
        page(S, "/", &["/r1", "/r2"]),
        redirect(S, "/r1", "http://ext.test/1"),
        redirect(S, "/r2", "http://ext.test/2"),
    ])
    .await;
    let d = crawl(&fx, &["limits.max_external_urls=1"]).await;
    assert_eq!(foreign_requests(&fx.site), ["ext.test/1"]);
    assert_eq!(requests(&fx.site, S), ["/", "/r1", "/r2"]);
    assert_external(&d.file, 1, 1);
    let skipped = row(&d.file, "http://ext.test/2");
    assert!(!skipped.crawled && skipped.code.is_none(), "{skipped:?}");
    assert_unrestricted(&d.file);
}

fn chain() -> Vec<Route> {
    vec![
        page(S, "/", &["http://k1.test/a"]),
        redirect("k1.test", "/a", "http://k2.test/b"),
        redirect("k2.test", "/b", "http://k3.test/c"),
        leaf("k3.test", "/c"),
    ]
}

// spec: CRAWL-156
// spec: CRAWL-030
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_exhausted_budget_ends_an_always_followed_external_chain() {
    let all = ["k1.test/a", "k2.test/b", "k3.test/c"];
    for (budget, checked, skipped) in [(0, 3, 0), (3, 3, 0), (2, 2, 1), (1, 1, 1)] {
        let fx = serve(&chain()).await;
        let set = format!("limits.max_external_urls={budget}");
        let d = crawl(&fx, &["advanced.always_follow_redirects=true", &set]).await;
        assert_eq!(
            foreign_requests(&fx.site),
            all[..checked as usize],
            "Budget {budget}"
        );
        assert_external(&d.file, checked, skipped);
        assert_unrestricted(&d.file);
    }
}

// spec: CRAWL-156
// spec: CRAWL-017
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_external_redirect_back_to_the_site_leads_to_a_normal_page_outside_the_budget() {
    let fx = serve(&[
        page(S, "/", &["http://ext.test/zurueck", "http://ext.test/2"]),
        redirect(E, "/zurueck", "http://site.test/neu"),
        page(S, "/neu", &["/neu2"]),
        leaf(S, "/neu2"),
    ])
    .await;
    let d = crawl(&fx, &["limits.max_external_urls=1"]).await;
    assert_eq!(foreign_requests(&fx.site), ["ext.test/zurueck"]);
    assert_eq!(requests(&fx.site, S), ["/", "/neu", "/neu2"]);
    assert_eq!(
        row(&d.file, "http://site.test/neu").title.as_deref(),
        Some("Titel /neu")
    );
    assert_external(&d.file, 1, 1);
}

// ---------------------------------------------------------------------------------------------------------
// robots.txt, Zielschutz, fehlgeschlagene Abrufe (Klärung 3)
// ---------------------------------------------------------------------------------------------------------

fn robots_routes() -> Vec<Route> {
    vec![
        page(
            S,
            "/",
            &[
                "http://zu.test/1",
                "http://weg.test/1",
                "http://ext.test/1",
                "http://ext.test/2",
            ],
        ),
        text(
            "zu.test",
            "/robots.txt",
            200,
            "User-agent: *\nDisallow: /\n",
        ),
        text("weg.test", "/robots.txt", 503, ""),
    ]
}

// spec: CRAWL-156
// spec: CRAWL-101
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn urls_blocked_by_robots_take_a_place_but_do_not_count_as_checked() {
    // Vier URLs, Budget 3: zwei Plätze an gesperrte, einer an ext.test/1; ext.test/2 ist über dem Budget.
    for show in [true, false] {
        let fx = serve(&robots_routes()).await;
        let set = format!("robots.show_blocked_external={show}");
        let d = crawl(&fx, &["limits.max_external_urls=3", &set]).await;
        assert_eq!(foreign_requests(&fx.site), ["ext.test/1"]);
        assert_external(&d.file, 1, 1);
        assert_unrestricted(&d.file);
        let all = rows(&d.file);
        assert_eq!(all.contains_key("http://zu.test/1"), show);
        if show {
            let r = &all["http://zu.test/1"];
            assert_eq!(
                (r.code, r.status.as_deref()),
                (Some(0), Some("Blocked by Robots.txt"))
            );
            let r = &all["http://weg.test/1"];
            assert_eq!(r.code, Some(0));
            assert!(
                r.status
                    .as_deref()
                    .unwrap()
                    .contains("robots.txt unreachable"),
                "{r:?}"
            );
        }
        assert!(all.contains_key("http://ext.test/2"), "Budget-Zeile bleibt");
    }
}

// spec: CRAWL-156
// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn urls_refused_by_the_target_guard_take_a_place_but_do_not_count_as_checked() {
    // Zielschutz an, nur `site.test:<P>` und `frei.test:<P>` erlaubt; alle Hosts lösen auf Loopback auf.
    let links = [
        "http://privat.test:{{PORT}}/1",
        "http://frei.test:{{PORT}}/2",
        "http://frei.test:{{PORT}}/3",
    ];
    let fx = serve(&[page(S, "/", &links), leaf("frei.test", "/2")]).await;
    let p = fx.site.port();
    let env = Env::new();
    let args = crawl_args(
        &format!("http://site.test:{p}/"),
        "*.test=127.0.0.1",
        &["limits.max_external_urls=2"],
        &[
            "--private-targets",
            "block",
            "--allow-private-host",
            &format!("site.test:{p}"),
            "--allow-private-host",
            &format!("frei.test:{p}"),
        ],
    );
    let r = run(&env, args).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let file = only_file(&env);
    assert_eq!(foreign_requests(&fx.site), ["frei.test/2"]);
    assert_external(&file, 1, 1);
    assert_eq!(
        row(&file, &format!("http://privat.test:{p}/1"))
            .status
            .as_deref(),
        Some("Blocked (private target)")
    );
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_attempt_without_an_answer_counts_as_checked() {
    // „versuchter Abruf“: Port 1 auf Loopback nimmt keine Verbindung an. robots.txt wird ignoriert, sonst sperrte ihre
    // Unerreichbarkeit den Host.
    let fx = serve(&[page(
        S,
        "/",
        &["http://tot.example/1", "http://tot.example/2"],
    )])
    .await;
    let env = Env::new();
    let args = crawl_args(
        "http://site.test/",
        &resolve(&fx.site),
        &["robots.mode=ignore", "limits.max_external_urls=1"],
        &["--resolve", "tot.example=127.0.0.1:1"],
    );
    let r = run(&env, args).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let file = only_file(&env);
    assert_eq!(row(&file, "http://tot.example/1").code, Some(0));
    assert_external(&file, 1, 1);
}

// spec: CRAWL-156
// spec: OUT-276
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_throttled_answer_keeps_its_status_and_the_retry_after_header() {
    let dir = tempfile::tempdir().unwrap();
    let toml = format!(
        "{}\n[[route]]\nhost = \"ext.test\"\npath = \"/1\"\nstatus = 429\nbody = \"\"\n\
         [route.headers]\nRetry-After = \"120\"\n",
        scenario_toml(&[page(S, "/", &[ext(E, 1)])])
    );
    std::fs::write(dir.path().join("scenario.toml"), toml).unwrap();
    let fx = serve_dir(dir.path()).await;
    let d = crawl(
        &fx,
        &[
            "limits.max_external_urls=5",
            "extraction.http_headers=true",
            // Hier geht es nur um die Zeile: ohne Wiederholung (CRAWL-097) und Drosselung (CRAWL-146) wartet der Crawl
            // die verlangten 120 s nicht ab.
            "http.retries_network=0",
            "speed.adaptive_throttle=false",
        ],
    )
    .await;
    assert_eq!(row(&d.file, "http://ext.test/1").code, Some(429));
    let value: String = open(&d.file)
        .conn()
        .query_row(
            "SELECT h.value FROM q_response_headers h JOIN q_urls u ON u.url_id = h.url_id \
             WHERE u.address = 'http://ext.test/1' AND lower(h.name) = 'retry-after'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(value, "120");
    assert_external(&d.file, 1, 0);
}

// ---------------------------------------------------------------------------------------------------------
// Pause, Fortsetzen, Absturz
// ---------------------------------------------------------------------------------------------------------

fn pause_routes(slow_ms: u64) -> Vec<Route> {
    vec![
        page(
            S,
            "/",
            &[
                "http://ext.test/langsam",
                "http://ext.test/1",
                "http://ext.test/2",
                "/spaeter",
            ],
        ),
        leaf(E, "/langsam").delayed(slow_ms),
        page(S, "/spaeter", &["http://ext.test/3", "http://ext.test/4"]),
    ]
}

// spec: CRAWL-156
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pausing_during_a_check_keeps_the_counters_and_resuming_keeps_the_budget() {
    // Budget 2: `/langsam` und `/1` haben die Plätze, `/2`, `/3` und `/4` sind darüber.
    // Wird das Budget in der Pause auf 3 erhöht, bekommt `/3` den neuen Platz; `/2` bleibt übersprungen (Nachtrag 1).
    for (raised, want, checked, skipped) in [
        (None, vec!["ext.test/langsam", "ext.test/1"], 2, 3),
        (
            Some("limits.max_external_urls=3"),
            vec!["ext.test/langsam", "ext.test/1", "ext.test/3"],
            3,
            2,
        ),
    ] {
        let fx = serve(&pause_routes(4000)).await;
        let env = Env::new();
        let r = resolve(&fx.site);
        let args = crawl_args(
            "http://site.test/",
            &r,
            &["limits.max_external_urls=2"],
            &[],
        );
        pause_at(&env, &fx, args, E, "/langsam").await;
        assert_eq!(fx.site.count(S, "/spaeter"), 0, "Voraussetzung");
        let file = only_file(&env);
        assert_eq!(manifest(&file)["state"].as_deref(), Some("Paused"));
        // Die laufende Prüfung wurde zu Ende geführt, `/2` ist übersprungen, `/1` und `/spaeter` warten.
        assert_external(&file, 1, 1);
        assert_eq!(key(&file, "queue_remaining"), 1, "nur /spaeter ist intern");

        let resumed = run(&env, resume_args(&file, &r, raised.as_slice())).await;
        assert_eq!(resumed.code, 0, "{}", resumed.dump());
        let mut asked = foreign_requests(&fx.site);
        asked.sort();
        let mut want: Vec<String> = want.iter().map(|s| (*s).to_owned()).collect();
        want.sort();
        assert_eq!(asked, want, "Budget in der Pause: {raised:?}");
        assert_external(&file, checked, skipped);
        assert_unrestricted(&file);
        assert!(!row(&file, "http://ext.test/2").crawled);
    }
}

// spec: CRAWL-156
// spec: CRAWL-125
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_does_not_renew_the_budget() {
    let fx = serve(&pause_routes(12_000)).await;
    let env = Env::new();
    let r = resolve(&fx.site);
    let args = crawl_args(
        "http://site.test/",
        &r,
        &["limits.max_external_urls=2"],
        &[],
    );
    kill_at(&env, &fx, args, E, "/langsam", |p| {
        stored(p, "http://ext.test/2") && stored(p, "http://site.test/spaeter")
    })
    .await;
    let file = only_file(&env);
    let resumed = run(&env, resume_args(&file, &r, &[])).await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    let asked: BTreeSet<String> = foreign_requests(&fx.site).into_iter().collect();
    assert_eq!(
        asked,
        strings(&["ext.test/langsam", "ext.test/1"])
            .into_iter()
            .collect()
    );
    assert_external(&file, 2, 3);
    assert_unrestricted(&file);
}

// ---------------------------------------------------------------------------------------------------------
// Standardwerte
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn with_default_values_requests_and_rows_equal_those_of_version_1_1_1() {
    // Der Vergleichsstand ist mit dem Quellstand v1.1.1 entstanden (siehe `standard_routes`).
    let golden = std::fs::read_to_string(crawl_files_dir().join("s5a-standard-v1.1.1.txt"))
        .unwrap()
        .replace("\r\n", "\n");
    let zero = [
        "limits.max_external_urls=0",
        "limits.max_external_urls_per_host=0",
        "limits.external_body_kb=0",
    ];
    for sets in [&[][..], &zero[..]] {
        let fx = serve(&standard_routes()).await;
        let d = crawl(&fx, sets).await;
        assert_eq!(standard_golden(&fx.site, &d.file), golden, "{sets:?}");
        assert_eq!(key(&d.file, "external_urls_skipped"), 0);
        assert_eq!(
            key(&d.file, "external_urls_checked"),
            foreign_requests(&fx.site).len() as u64
        );
    }
}

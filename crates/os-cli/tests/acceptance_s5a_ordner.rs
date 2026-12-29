// acceptance: independent
//! Unabhängige Abnahmetests: URLs des eigenen Hosts außerhalb des Startordners sind externe Prüfungen, und zwar vom
//! Fund bis zum Ende des Crawls (01 CRAWL-010, CRAWL-156 Nachtrag 3, Klärungen 1 und 2 vor dem Bau von S4 und S5).
//!
//! Geprüft wird von außen: Binary, Request-Log, `q_manifest`, `q_urls`, CSV-Export. Auslagern der Warteschlange und
//! „Neu crawlen“ prüfen `os-engine/tests/acceptance_s5a_*.rs`.

#[path = "acceptance_s5a_support/mod.rs"]
mod support;

use support::*;

fn folder_args(resolve: &str, sets: &[&str]) -> Vec<String> {
    let sets: Vec<&str> = [FOLDER_SET].iter().chain(sets).copied().collect();
    crawl_args(FOLDER_START, resolve, &sets, &[])
}

/// Eigene Umgebung mit der von v1.1.1 pausierten Datei: (Umgebung, unveränderte Datei im Crawl-Ordner, migrierte Kopie
/// zum Nachsehen).
fn old_file() -> (Env, std::path::PathBuf, std::path::PathBuf) {
    let env = Env::new();
    let source = crawl_files_dir().join("s5a-ordner-v1.1.1.ospider");
    let copy = env.work.path().join("kopie.ospider");
    std::fs::copy(&source, &copy).unwrap();
    // Nur Schreibzugriff migriert; die Datei im Crawl-Ordner bleibt im alten Schema, bis `--resume` sie öffnet.
    drop(os_store::CrawlFile::open(&copy, os_store::OpenMode::ReadWrite).unwrap());
    let id = manifest(&copy)["crawl_id"].clone().unwrap();
    std::fs::create_dir_all(env.crawls_dir()).unwrap();
    let file = env.crawls_dir().join(format!("{id}.ospider"));
    std::fs::copy(&source, &file).unwrap();
    (env, file, copy)
}

// spec: CRAWL-010
// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn urls_outside_the_folder_are_checked_once_and_never_evaluated() {
    let fx = serve(&folder_routes(0)).await;
    let d = crawl_from(&fx, FOLDER_START, &[FOLDER_SET]).await;
    assert_folder_requests(&fx.site);
    assert_folder_evaluation(&d.file);
    assert_external(&d.file, FOLDER_CHECKED, 0);
    assert_unrestricted(&d.file);
}

// spec: CRAWL-010
// spec: CRAWL-156
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pausing_and_resuming_gives_the_same_file_as_an_uninterrupted_crawl() {
    let whole = serve(&folder_routes(0)).await;
    let reference = crawl_from(&whole, FOLDER_START, &[FOLDER_SET]).await;

    let fx = serve(&folder_routes(4000)).await;
    let env = Env::new();
    let r = resolve(&fx.site);
    pause_at(&env, &fx, folder_args(&r, &[]), S, "/blog/langsam").await;
    let file = only_file(&env);
    let before = requests(&fx.site, S);
    for waiting in ["/blog/a", "/shop/", "/shop/back"] {
        assert_eq!(fx.site.count(S, waiting), 0, "Voraussetzung: {waiting}");
    }
    // `queue_remaining` zählt wie bisher auch die wartenden Prüfungen des eigenen Hosts (Klärung 1). Unbekannt sind
    // zu diesem Zeitpunkt nur `/blog/b`, `/hilfe/spaet` (über `/blog/a`), `/blog/neu` und `/blog/neu2`.
    assert_eq!(
        key(&file, "queue_remaining"),
        (FOLDER_REQUESTS - 4 - before.len()) as u64,
        "angefragt: {before:?}"
    );

    let resumed = run(&env, resume_args(&file, &r, &[])).await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert_folder_requests(&fx.site);
    assert_folder_evaluation(&file);
    assert_external(&file, FOLDER_CHECKED, 0);
    assert_unrestricted(&file);
    assert_eq!(rows(&file), rows(&reference.file));
}

// spec: CRAWL-156
// spec: CRAWL-125
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_does_not_turn_checks_into_pages() {
    let fx = serve(&folder_routes(12_000)).await;
    let env = Env::new();
    let r = resolve(&fx.site);
    kill_at(&env, &fx, folder_args(&r, &[]), S, "/blog/langsam", |p| {
        stored(p, "http://site.test/hilfe") && stored(p, "http://site.test/shop/kanon")
    })
    .await;
    assert_eq!(fx.site.count(S, "/shop/"), 0, "Voraussetzung");
    let file = only_file(&env);
    let resumed = run(&env, resume_args(&file, &r, &[])).await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert_folder_evaluation(&file);
    assert_external(&file, FOLDER_CHECKED, 0);
    assert_unrestricted(&file);
    let never: Vec<_> = requests(&fx.site, S)
        .into_iter()
        .filter(|p| p.contains("/nie-"))
        .collect();
    assert!(never.is_empty(), "{never:?}");
}

/// Setzt die alte Datei fort: (Umgebung, Datei, Anfragen an den eigenen Host).
async fn resume_old_file(sets: &[&str]) -> (Env, std::path::PathBuf, Vec<String>) {
    let (env, file, migrated) = old_file();
    let before = rows(&migrated);
    assert!(
        before[&site_url("/blog/langsam")].crawled && !before[&site_url("/shop/")].crawled,
        "Voraussetzung: {before:?}"
    );
    let mut routes = folder_routes(0);
    routes.push(frame_route());
    let fx = serve(&routes).await;
    let resumed = run(&env, resume_args(&file, &resolve(&fx.site), sets)).await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    (env, file, requests(&fx.site, S))
}

// spec: CRAWL-156
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_paused_by_version_1_1_1_keeps_its_checks_external() {
    // In der Datei steht nichts, was die wartenden Prüfungen des eigenen Hosts kennzeichnet (Nachtrag 3). Der Rahmen
    // hat einen eigenen Test.
    let (_env, file, asked) = resume_old_file(&[]).await;
    let mut asked: Vec<&str> = asked
        .iter()
        .map(String::as_str)
        .filter(|p| !["/shop/rahmen", "/shop/nie-5"].contains(p))
        .collect();
    asked.sort_unstable();
    let mut want = vec!["/shop/back", "/assets/logo.png"];
    want.extend(OUTSIDE);
    want.extend(["/blog/a", "/blog/b", "/blog/neu", "/blog/neu2"]);
    want.sort_unstable();
    assert_eq!(asked, want);
    let all = rows(&file);
    for p in OUTSIDE {
        let r = &all[&site_url(p)];
        assert_eq!(
            (r.code, &r.title, r.outlinks),
            (Some(200), &None, 0),
            "{p} wurde ausgewertet"
        );
    }
    for p in INSIDE {
        assert!(all[&site_url(p)].title.is_some(), "{p}");
    }
    assert_unrestricted(&file);
}

// spec: CRAWL-156
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_frame_waiting_in_a_file_of_version_1_1_1_becomes_a_check() {
    // Nachtrag 3 und 4 zusammen: Der erste Fundweg der wartenden URL ist ein Rahmen.
    let (_env, file, asked) = resume_old_file(&[]).await;
    assert!(asked.contains(&"/shop/rahmen".to_owned()), "{asked:?}");
    assert!(!asked.contains(&"/shop/nie-5".to_owned()), "{asked:?}");
    let r = row(&file, &site_url("/shop/rahmen"));
    assert_eq!((r.title, r.outlinks), (None, 0));
    assert_external(&file, FOLDER_CHECKED + 1, 0);
}

// spec: CRAWL-156
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_budget_set_while_an_old_file_is_paused_counts_its_waiting_checks() {
    // `/hilfe/spaet` wird erst nach dem Fortsetzen gefunden; alle anderen Prüfungen kennt die alte Datei schon. Mit
    // einem Budget von 1 kommt sie nicht mehr dazu; was schon wartet, bleibt aufgenommen (Grundsatz „Änderungen in der
    // Pause“: geänderte Grenzen gelten für neu gefundene URLs).
    let (_env, file, asked) = resume_old_file(&["limits.max_external_urls=1"]).await;
    assert!(!asked.contains(&"/hilfe/spaet".to_owned()), "{asked:?}");
    assert!(asked.contains(&"/shop/".to_owned()), "{asked:?}");
    assert_eq!(key(&file, "external_urls_skipped"), 1);
    assert_unrestricted(&file);
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn checks_on_the_own_host_use_the_total_and_the_host_budget() {
    let routes = [
        page(
            S,
            "/blog/",
            &[
                "/shop/1",
                "/shop/2",
                "http://ext.test/1",
                "/blog/a",
                "http://ext.test/2",
            ],
        ),
        page(S, "/shop/1", &["/shop/nie"]),
        leaf(S, "/shop/2"),
        page(S, "/blog/a", &["/blog/b", "/shop/2"]),
        leaf(S, "/blog/b"),
    ];
    for (set, own, foreign, counts) in [
        // Je Host 1: `/shop/1` und `ext.test/1`.
        (
            "limits.max_external_urls_per_host=1",
            vec!["/blog/", "/shop/1", "/blog/a", "/blog/b"],
            vec!["ext.test/1"],
            (2, 2),
        ),
        // Insgesamt 2: `/shop/1` und `/shop/2`.
        (
            "limits.max_external_urls=2",
            vec!["/blog/", "/shop/1", "/shop/2", "/blog/a", "/blog/b"],
            vec![],
            (2, 2),
        ),
    ] {
        let fx = serve(&routes).await;
        let d = crawl_from(&fx, FOLDER_START, &[FOLDER_SET, set]).await;
        assert_eq!(requests(&fx.site, S), own, "{set}");
        assert_eq!(foreign_requests(&fx.site), foreign, "{set}");
        assert_external(&d.file, counts.0, counts.1);
        // Ein erschöpftes Budget ist keine Lücke der eigenen Website, auch wenn die URL intern angezeigt wird.
        assert_unrestricted(&d.file);
    }

    // Die übersprungene Prüfung steht im Tab „Intern“, ohne Statuscode und mit demselben Statustext wie eine
    // übersprungene URL eines fremden Hosts (Klärungen 1 und 13).
    let fx = serve(&routes).await;
    let d = crawl_from(
        &fx,
        FOLDER_START,
        &[FOLDER_SET, "limits.max_external_urls_per_host=1"],
    )
    .await;
    let own = row(&d.file, "http://site.test/shop/2");
    assert!(
        own.internal && !own.crawled && own.code.is_none(),
        "{own:?}"
    );
    let internal = exported(&d, "Internal").await["http://site.test/shop/2"].clone();
    let external = exported(&d, "External").await["http://ext.test/2"].clone();
    assert_eq!(internal, external);
    assert!(
        internal.0.is_empty() && !internal.1.is_empty(),
        "{internal:?}"
    );
}

// spec: CRAWL-010
// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resources_outside_the_folder_are_internal_and_ignore_the_budget() {
    // Klärung 2: gewöhnliche interne Ressourcen, kein Platz im Budget.
    let mut routes = Vec::new();
    let mut inner = String::new();
    for n in 1..=3 {
        inner.push_str(&img(&format!("/assets/{n}.png")));
        let mut r = text(S, &format!("/assets/{n}.png"), 200, "x");
        r.content_type = Some("image/png".into());
        routes.push(r);
    }
    inner.push_str(&a("/shop/"));
    routes.push(html(S, "/blog/", &inner));
    routes.push(leaf(S, "/shop/"));
    let fx = serve(&routes).await;
    let d = crawl_from(
        &fx,
        FOLDER_START,
        &[
            FOLDER_SET,
            "limits.max_external_urls=1",
            "limits.max_external_urls_per_host=1",
        ],
    )
    .await;
    assert_eq!(requests(&fx.site, S).len(), 5);
    assert_external(&d.file, 1, 0);
}

fn frame_routes(slow_ms: u64) -> Vec<Route> {
    let mut set = leaf(S, "/blog/set");
    set.body = Some(
        "<!doctype html><html><head><title>Titel /blog/set</title></head><frameset cols=\"*,*\">\
         <frame src=\"/shop/frame\"><frame src=\"/blog/frame\"></frameset></html>"
            .into(),
    );
    let start = [
        a("/blog/langsam"),
        a("/blog/set"),
        "<iframe src=\"/shop/rahmen\"></iframe><iframe src=\"/blog/rahmen\"></iframe>".into(),
    ]
    .concat();
    vec![
        html(S, "/blog/", &start),
        leaf(S, "/blog/langsam").delayed(slow_ms),
        set,
        frame_route(),
        page(S, "/shop/frame", &["/shop/nie-6"]),
        page(S, "/blog/rahmen", &["/blog/aus-rahmen"]),
        page(S, "/blog/frame", &["/blog/aus-frame"]),
        leaf(S, "/blog/aus-rahmen"),
        leaf(S, "/blog/aus-frame"),
    ]
}

/// Nachtrag 4: Rahmen außerhalb des Ordners sind Prüfungen, Rahmen innerhalb ausgewertete Seiten.
#[track_caller]
fn assert_frames(fx: &Fixture, file: &std::path::Path) {
    let mut asked = requests(&fx.site, S);
    asked.sort();
    assert_eq!(
        asked,
        [
            "/blog/",
            "/blog/aus-frame",
            "/blog/aus-rahmen",
            "/blog/frame",
            "/blog/langsam",
            "/blog/rahmen",
            "/blog/set",
            "/shop/frame",
            "/shop/rahmen"
        ]
    );
    for p in ["/shop/rahmen", "/shop/frame"] {
        let r = row(file, &site_url(p));
        assert_eq!(
            (r.code, r.title, r.outlinks),
            (Some(200), None, 0),
            "{p} wurde ausgewertet"
        );
    }
    for p in ["/blog/rahmen", "/blog/frame"] {
        assert_eq!(
            row(file, &site_url(p)).title,
            Some(format!("Titel {p}")),
            "{p}"
        );
    }
    assert_external(file, 2, 0);
    assert_unrestricted(file);
}

// spec: CRAWL-010
// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn frames_outside_the_folder_are_checks_and_frames_inside_are_pages() {
    let fx = serve(&frame_routes(0)).await;
    let d = crawl_from(&fx, FOLDER_START, &[FOLDER_SET]).await;
    assert_frames(&fx, &d.file);
}

// spec: CRAWL-156
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn frames_keep_their_role_after_a_pause() {
    let fx = serve(&frame_routes(4000)).await;
    let env = Env::new();
    let r = resolve(&fx.site);
    pause_at(&env, &fx, folder_args(&r, &[]), S, "/blog/langsam").await;
    let file = only_file(&env);
    let resumed = run(&env, resume_args(&file, &r, &[])).await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert_frames(&fx, &file);
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn frames_outside_the_folder_use_the_budget() {
    let fx = serve(&frame_routes(0)).await;
    let set = "limits.max_external_urls=1";
    let d = crawl_from(&fx, FOLDER_START, &[FOLDER_SET, set]).await;
    let outside: Vec<String> = requests(&fx.site, S)
        .into_iter()
        .filter(|p| p.starts_with("/shop/"))
        .collect();
    assert_eq!(outside, ["/shop/rahmen"]);
    assert_eq!(fx.site.count(S, "/blog/frame"), 1);
    assert_external(&d.file, 1, 1);
}

// spec: CRAWL-010
// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unchecked_links_out_of_the_folder_are_not_skipped_by_the_budget() {
    // CRAWL-010, Option aus: nicht angefragt, nicht in den Tabellen, der Link bleibt. Kein Platz, kein Zähler.
    let fx = serve(&[
        page(S, "/blog/", &["/shop/", "/hilfe", "http://ext.test/1"]),
        leaf(S, "/shop/"),
    ])
    .await;
    let d = crawl_from(
        &fx,
        FOLDER_START,
        &[
            FOLDER_SET,
            "scope.crawl_outside_start_folder=false",
            "limits.max_external_urls=1",
        ],
    )
    .await;
    assert_eq!(requests(&fx.site, S), ["/blog/"]);
    assert_eq!(foreign_requests(&fx.site), ["ext.test/1"]);
    assert!(!rows(&d.file).contains_key(&site_url("/shop/")));
    assert!(link_targets(&d.file, FOLDER_START).contains(&site_url("/shop/")));
    assert_external(&d.file, 1, 0);
}

// spec: CRAWL-156
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_the_folder_mode_resumed_pages_stay_pages() {
    // Start im Ordner, aber Crawl der ganzen Subdomain: Nichts auf dem eigenen Host ist eine externe Prüfung.
    let fx = serve(&[
        page(S, "/blog/", &["/blog/langsam", "/shop/", "/hilfe"]),
        leaf(S, "/blog/langsam").delayed(4000),
        page(S, "/shop/", &["/shop/produkt"]),
        leaf(S, "/shop/produkt"),
        leaf(S, "/hilfe"),
    ])
    .await;
    let env = Env::new();
    let r = resolve(&fx.site);
    let args = crawl_args(FOLDER_START, &r, &["limits.max_external_urls=1"], &[]);
    pause_at(&env, &fx, args, S, "/blog/langsam").await;
    assert_eq!(fx.site.count(S, "/shop/"), 0, "Voraussetzung");
    let file = only_file(&env);
    let resumed = run(&env, resume_args(&file, &r, &[])).await;
    assert_eq!(resumed.code, 0, "{}", resumed.dump());
    assert_eq!(requests(&fx.site, S).len(), 5);
    for p in ["/shop/", "/shop/produkt", "/hilfe"] {
        assert_eq!(
            row(&file, &site_url(p)).title.as_deref(),
            Some(format!("Titel {p}").as_str())
        );
    }
    assert_external(&file, 0, 0);
}

// spec: CRAWL-156
// spec: CRAWL-030
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_always_followed_chain_outside_the_folder_ends_at_the_budget() {
    let routes = [
        page(S, "/blog/", &["/shop/r1"]),
        redirect(S, "/shop/r1", "/shop/r2"),
        redirect(S, "/shop/r2", "/shop/r3"),
        page(S, "/shop/r3", &["/shop/nie"]),
    ];
    for (budget, asked, counts) in [
        (
            0,
            &["/blog/", "/shop/r1", "/shop/r2", "/shop/r3"][..],
            (3, 0),
        ),
        (2, &["/blog/", "/shop/r1", "/shop/r2"][..], (2, 1)),
    ] {
        let fx = serve(&routes).await;
        let set = format!("limits.max_external_urls={budget}");
        let d = crawl_from(
            &fx,
            FOLDER_START,
            &[FOLDER_SET, "advanced.always_follow_redirects=true", &set],
        )
        .await;
        assert_eq!(requests(&fx.site, S), asked, "Budget {budget}");
        assert_external(&d.file, counts.0, counts.1);
    }
}

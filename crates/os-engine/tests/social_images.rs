//! Abruf der Social-Bilder (TECH-323): Schutzregeln, Pause und Fortsetzen, Neu crawlen.

#[path = "lifecycle_support.rs"]
mod support;

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use os_engine::rescan::recrawl_urls;
use os_engine::testing::coalescing_sink_factory;
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_fetch::guard::{GuardRule, PrivateTargets, ProtectedFetcher, TestNetwork};
use os_fetch::{FetchConfig, HttpFetcher};
use os_model::{CrawlState, EndReason, FixedClock, HeaderEntry, Timestamp, UrlId};
use support::*;

/// Site aus `(Pfad, Bildadresse)`; die Startseite verlinkt alle Seiten.
fn site_dir(pages: &[(String, String)], routes: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let html = |head: &str, body: &str| {
        format!(
            "<!doctype html><html><head><title>t</title>{head}</head><body>{body}</body></html>"
        )
    };
    let links: String = pages
        .iter()
        .map(|(p, _)| format!("<a href=\"/{p}\">p</a>"))
        .collect();
    std::fs::write(dir.path().join("index.html"), html("", &links)).unwrap();
    for (path, image) in pages {
        let head = format!("<meta property=\"og:image\" content=\"{image}\">");
        std::fs::write(dir.path().join(path), html(&head, "")).unwrap();
    }
    std::fs::write(dir.path().join("scenario.toml"), routes).unwrap();
    dir
}

fn images(path: &Path) -> Vec<(String, i64, String)> {
    let file = open_ro(path);
    let mut stmt = file
        .conn()
        .prepare("SELECT url, status_code, status FROM social_images ORDER BY url")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    rows.collect::<Result<_, _>>().unwrap()
}

// spec: TECH-323, OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_protected_crawl_never_asks_a_private_image_host() {
    // `site.test` gilt im Test als öffentlich; das Bild liegt direkt auf einer privaten Adresse.
    let private = "http://10.0.0.7/share.png";
    let redirecting = "http://site.test/to-private.png";
    let dir = site_dir(
        &[
            ("a.html".into(), private.into()),
            ("b.html".into(), redirecting.into()),
        ],
        &format!("[[route]]\npath = \"/to-private.png\"\nstatus = 302\nlocation = \"{private}\"\n"),
    );
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let cfg = config_for(&site, 1);
    let d = deps();
    let inner = HttpFetcher::new(
        FetchConfig::from_crawl_config(&cfg, &*d.secrets, d.clock.clone()).unwrap(),
    )
    .unwrap();
    let test = TestNetwork::new();
    test.treat_as_public(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let fetcher =
        ProtectedFetcher::with_test_network(inner, GuardRule::new(PrivateTargets::Block), test)
            .unwrap();
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider {
            start_url: "http://site.test/".into(),
        },
        file: path.clone(),
        project: "social".into(),
        name: "social".into(),
    };
    let handle = start_crawl(Arc::new(fetcher), request, d).await.unwrap();
    let summary = tokio::time::timeout(Duration::from_secs(60), run_to_end(handle))
        .await
        .expect("kein Verbindungsversuch zur privaten Adresse");
    assert_eq!(summary.end_reason, Some(EndReason::QueueEmpty));
    let found = images(&path);
    assert_eq!(found.len(), 2);
    let denied = os_model::NoResponseReason::BlockedPrivateTarget.status_text();
    for (url, code, status) in &found {
        assert_eq!((*code, status.as_str()), (0, denied), "{url}");
    }
    // Weder das Bild noch die robots.txt des gesperrten Hosts wurden angefragt.
    assert!(site.requests().iter().all(|r| r.host != "10.0.0.7"));
}

// spec: TECH-323, CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pausing_during_the_image_check_keeps_the_rest_for_the_resumed_crawl() {
    const COUNT: usize = 12;
    let pages: Vec<(String, String)> = (0..COUNT)
        .map(|n| (format!("p{n:02}.html"), format!("/img/{n:02}.png")))
        .collect();
    let routes: String = (0..COUNT)
        .map(|n| {
            format!("[[route]]\npath = \"/img/{n:02}.png\"\npng_size = 200\ndelay_ms = 150\n\n")
        })
        .collect();
    let dir = site_dir(&pages, &routes);
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let handle = start(config_for(&site, 1), &path, deps()).await;
    // Wartepunkt: Die Prüfung läuft (erster Bildabruf ist eingegangen).
    let image_requests = || {
        site.requests()
            .iter()
            .filter(|r| r.path().starts_with("/img/"))
            .count()
    };
    tokio::time::timeout(Duration::from_secs(60), async {
        while image_requests() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("die Bildprüfung beginnt");
    handle.pause();
    let paused = run_to_end(handle).await;
    assert_eq!(paused.state, CrawlState::Paused);
    let done = images(&path).len();
    assert!(done < COUNT, "{done}");

    let cfg = resume_config(&path, &site, |_| {});
    let resumed = run_to_end(resume(cfg, &path, deps()).await).await;
    assert_eq!(resumed.state, CrawlState::Completed);
    assert_eq!(resumed.end_reason, Some(EndReason::QueueEmpty));
    assert_eq!(resumed.crawled, paused.crawled, "keine Seite kommt dazu");
    let found = images(&path);
    assert_eq!(found.len(), COUNT);
    assert!(found.iter().all(|(_, code, _)| *code == 200));
    assert_eq!(duplicate_requests(&site), vec![], "kein Bild doppelt");
}

// spec: TECH-320, TECH-323
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recrawling_a_page_replaces_its_tags_and_checks_the_new_image() {
    let dir = site_dir(
        &[("a.html".into(), "/alt.png".into())],
        "[[route]]\npath = \"/alt.png\"\npng_size = 200\n\n[[route]]\npath = \"/neu.png\"\npng_size = 300\n",
    );
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let cfg = config_for(&site, 1);
    run_to_end(start(cfg.clone(), &path, deps()).await).await;
    assert_eq!(images(&path).len(), 1);

    let page = dir.path().join("a.html");
    let html = std::fs::read_to_string(&page).unwrap();
    std::fs::write(&page, html.replace("/alt.png", "/neu.png")).unwrap();
    let id = scalar(
        &open_ro(&path),
        "SELECT id FROM urls WHERE url LIKE '%/a.html'",
    );
    recrawl_urls(http_fetcher(&cfg, &deps()), &path, &[UrlId(id)], deps())
        .await
        .unwrap();
    let file = open_ro(&path);
    assert_eq!(scalar(&file, "SELECT COUNT(*) FROM social_tags"), 1);
    assert_eq!(
        scalar(
            &file,
            "SELECT COUNT(*) FROM social_tags t JOIN social_images s ON s.url = t.url \
             WHERE t.url LIKE '%/neu.png' AND s.status_code = 200"
        ),
        1
    );
    assert_eq!(site.count("site.test", "/alt.png"), 1);
    assert_eq!(site.count("site.test", "/neu.png"), 1);
}

// spec: TECH-323, CRAWL-115, CRAWL-116
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn custom_headers_reach_only_image_hosts_of_the_crawl_domain() {
    let dir = site_dir(
        &[
            ("a.html".into(), "/intern.png".into()),
            ("b.html".into(), "http://cdn.test/extern.png".into()),
            // Host und Ziel wechseln innerhalb der Kette.
            ("c.html".into(), "/nach-aussen.png".into()),
            ("d.html".into(), "http://cdn.test/nach-innen.png".into()),
        ],
        r#"
[[route]]
path = "/intern.png"
png_size = 200

[[route]]
path = "/extern.png"
png_size = 3000

[[route]]
path = "/nach-aussen.png"
status = 302
location = "http://img.test/ziel-aussen.png"

[[route]]
path = "/ziel-aussen.png"
png_size = 200

[[route]]
path = "/nach-innen.png"
status = 302
location = "http://site.test/ziel-innen.png"

[[route]]
path = "/ziel-innen.png"
png_size = 200
"#,
    );
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let mut cfg = config_for(&site, 1);
    // Die Größengrenze gilt für externe Bilder unverändert.
    cfg.social.image_max_bytes = 2000;
    cfg.http.accept_language = Some("de-DE".into());
    cfg.http.headers = [
        ("Authorization", "Bearer fixture"),
        ("X-Fixture", "fixture"),
        ("Cookie", "fixture=1"),
    ]
    .map(|(name, value)| HeaderEntry {
        name: name.into(),
        value: value.into(),
        host: None,
    })
    .to_vec();
    run_to_end(start(cfg, &path, deps()).await).await;

    let requests = site.requests();
    for name in ["Authorization", "X-Fixture", "Cookie", "Accept-Language"] {
        for (host, image, sent) in [
            ("site.test", "/intern.png", true),
            ("cdn.test", "/extern.png", false),
            ("site.test", "/nach-aussen.png", true),
            ("img.test", "/ziel-aussen.png", false),
            ("cdn.test", "/nach-innen.png", false),
            ("site.test", "/ziel-innen.png", true),
        ] {
            let of_image: Vec<_> = requests
                .iter()
                .filter(|r| r.host == host && r.path() == image)
                .collect();
            assert_eq!(of_image.len(), 1, "{host}{image}");
            assert_eq!(
                of_image[0].header(name).is_some(),
                sent,
                "{name} an {host}{image}"
            );
        }
        // Auch die robots.txt der fremden Hosts wird ohne eigene Header geholt.
        for r in requests.iter().filter(|r| r.host != "site.test") {
            assert_eq!(r.header(name), None, "{name} an {}{}", r.host, r.path());
        }
    }
    // `Accept-Language` gilt ohne Browser wie ein eigener Header (CRAWL-116): genau der eingestellte Wert an die
    // Crawl-Domain, an fremde Hosts gar keiner.
    for r in &requests {
        let expected: &[&str] = if r.host == "site.test" {
            &["de-DE"]
        } else {
            &[]
        };
        assert_eq!(
            r.header_values("accept-language"),
            expected,
            "{}{}",
            r.host,
            r.path()
        );
    }
    for host in ["cdn.test", "img.test"] {
        assert_eq!(site.count(host, "/robots.txt"), 1, "{host}");
    }

    // Status, Format, Größe und Maße stehen für externe Bilder genauso fest.
    let file = open_ro(&path);
    assert_eq!(
        scalar(
            &file,
            "SELECT COUNT(*) FROM social_images WHERE status_code = 200 AND format IS NOT NULL \
             AND width > 0 AND height > 0 AND size_bytes = \
               CASE WHEN url LIKE '%/extern.png' THEN 3000 ELSE 200 END"
        ),
        4
    );
}

// spec: TECH-323, CRAWL-115, CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_resumed_crawl_checks_external_images_with_the_stored_robots_file() {
    let dir = site_dir(
        &[
            ("a.html".into(), "/intern.png".into()),
            ("b.html".into(), "http://cdn.test/extern.png".into()),
        ],
        "[[route]]\npath = \"/intern.png\"\npng_size = 200\n\n\
         [[route]]\npath = \"/extern.png\"\npng_size = 200\n\n\
         [[route]]\npath = \"/extern.html\"\nbody = \"x\"\ndelay_ms = 500\n",
    );
    // Ein externer Link lässt schon den Crawl die robots.txt des Hosts holen und speichern.
    let index = dir.path().join("index.html");
    let html = std::fs::read_to_string(&index).unwrap();
    std::fs::write(
        &index,
        html.replace(
            "</body>",
            "<a href=\"http://cdn.test/extern.html\">x</a></body>",
        ),
    )
    .unwrap();
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let path = crawl_file_in(&work, "crawl.ospider");
    let handle = start(config_for(&site, 1), &path, deps()).await;
    // Die Pause trifft die Prüfung des Links; die Bildprüfung hat noch nicht begonnen.
    tokio::time::timeout(Duration::from_secs(60), async {
        while site.count("cdn.test", "/extern.html") == 0 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("der externe Link wird geprüft");
    handle.pause();
    let paused = run_to_end(handle).await;
    assert_eq!(paused.state, CrawlState::Paused);

    let cfg = resume_config(&path, &site, |_| {});
    let resumed = run_to_end(resume(cfg, &path, deps()).await).await;
    assert_eq!(resumed.state, CrawlState::Completed);
    assert_eq!(images(&path).len(), 2);
    assert_eq!(site.count("cdn.test", "/robots.txt"), 1);
}

// spec: TECH-323, CRAWL-124
#[tokio::test]
async fn two_crawls_with_checked_images_are_byte_identical() {
    let dir = site_dir(
        &[
            ("a.html".into(), "/eins.png".into()),
            ("b.html".into(), "/umgezogen.png".into()),
            ("c.html".into(), "http://cdn.test/extern.png".into()),
            ("d.html".into(), "/fehlt.png".into()),
        ],
        r#"
[[route]]
path = "/eins.png"
png_size = 200

[[route]]
path = "/umgezogen.png"
status = 301
location = "/eins.png"

[[route]]
path = "/extern.png"
png_size = 300
"#,
    );
    // dieselbe Testsite für beide Läufe: gleicher Port, damit auch die gespeicherte Konfiguration übereinstimmt
    let site = start_site(dir.path()).await;
    let work = tempfile::tempdir().unwrap();
    let mut files = Vec::new();
    for name in ["a.ospider", "b.ospider"] {
        let path = crawl_file_in(&work, name);
        let mut d = deps();
        let start_at = Timestamp::from_db("2026-03-04T05:06:07.000Z").unwrap();
        d.clock = Arc::new(FixedClock::new(start_at, Duration::ZERO));
        d.sink_factory = Some(coalescing_sink_factory(d.clock.clone()));
        let mut cfg = config_for(&site, 1);
        // die Antwortzeit kommt von der echten Uhr des Servers und ist kein Teil der Determinismus-Zusage
        cfg.extraction.response_time = false;
        let summary = run_to_end(start(cfg, &path, d).await).await;
        assert_eq!(summary.state, CrawlState::Completed);
        let bytes = std::fs::read(&path).unwrap();
        let codes: Vec<i64> = images(&path).iter().map(|(_, code, _)| *code).collect();
        // Reihenfolge der Adressen: cdn.test/extern, site.test/eins, /fehlt, /umgezogen (Endstatus).
        assert_eq!(codes, [200, 200, 404, 200], "{name}");
        files.push(bytes);
    }
    assert_eq!(files[0].len(), files[1].len());
    assert!(files[0] == files[1], "die Dateien unterscheiden sich");
}

// acceptance: independent
//! Unabhängige Abnahme S1b (Zielschutz im CLI, OUT-275): Schutz für jeden Abrufzweck (Links, Weiterleitungen,
//! Ressourcen, robots.txt, Sitemaps, Listenquelle, Listeneinträge, Prüfung externer Ziele), Umwege über die
//! Konfiguration (eigene Host-Auflösungen, `Host`/`X-Forwarded-Host`, `--set`, Konfigurationsdatei), Proxy-Regel und
//! der Gegentest zur Testschnittstelle (im Binary gibt es keinen Weg, Loopback unter `block` als öffentlich gelten zu
//! lassen).
//!
//! Erwartungen ausschließlich aus `docs/spec/06-output-ops.md` OUT-275. Zwei Fixture-Server auf Loopback: A ist die
//! erlaubte Website (`eigen.test:<A>` in der Positivliste), B ist das „interne“ Ziel mit eigenem Zähler; zusätzlich ein
//! eigener TCP-Zähler als Proxy.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_s1b_support;
mod common;

use acceptance_s1b_support::{
    args, assert_blocked, assert_ok, only_file, plain_site, q_urls, row, run, site_with,
    ConnCounter, Site, PROXY_VARS,
};
use common::Env;

/// Grundaufruf: Zielschutz, Positivliste `eigen.test:<A>`, Auflösungen auf Loopback ohne Port.
fn guarded(a: &Site, start: &str, hosts: &[&str]) -> Vec<String> {
    let mut v = args(&["--private-targets", "block", "--crawl", start]);
    v.push("--allow-private-host".into());
    v.push(format!("eigen.test:{}", a.port()));
    for h in hosts {
        v.push("--resolve".into());
        v.push(format!("{h}=127.0.0.1"));
    }
    v
}

/// Startseite der erlaubten Site: verlinkt, leitet weiter und bindet Ressourcen ein – auf B, auf nicht gelistete
/// Hostnamen und auf wörtliche Loopback-Adressen.
async fn site_a(b: &Site, with_metadata_redirect: bool) -> Site {
    let pb = b.port();
    let index = format!(
        "<!doctype html><html><head><title>Eigen</title>\
         <link rel=\"stylesheet\" href=\"http://127.0.0.1:{pb}/stil.css\">\
         <script src=\"http://fremd.test:{pb}/skript.js\"></script>\
         </head><body>\
         <a href=\"/seite.html\">Seite</a>\
         <a href=\"http://127.0.0.1:{{{{PORT}}}}/intern\">intern</a>\
         <a href=\"http://fremd.test:{{{{PORT}}}}/\">fremd</a>\
         <a href=\"http://eigen.test:{pb}/anderer-port\">anderer Port</a>\
         <a href=\"http://sub.eigen.test:{{{{PORT}}}}/sub\">sub</a>\
         <a href=\"http://[::1]:{pb}/v6\">v6</a>\
         <a href=\"http://2130706433:{pb}/dezimal\">dezimal</a>\
         <a href=\"/weiter-intern\">w1</a>\
         <a href=\"/weiter-fremd\">w2</a>\
         {meta}\
         <img src=\"http://127.0.0.1:{pb}/bild.png\" alt=\"Bild\">\
         </body></html>",
        meta = if with_metadata_redirect {
            "<a href=\"/weiter-meta\">w3</a>"
        } else {
            ""
        }
    );
    let scenario = format!(
        "[[route]]\npath = \"/weiter-intern\"\nstatus = 301\nlocation = \"http://127.0.0.1:{pb}/ziel\"\n\n\
         [[route]]\npath = \"/weiter-fremd\"\nstatus = 302\nlocation = \"http://fremd.test:{pb}/ziel2\"\n\n\
         [[route]]\npath = \"/weiter-meta\"\nstatus = 302\nlocation = \"http://169.254.169.254/latest/\"\n"
    );
    site_with(&[
        ("index.html", index),
        (
            "seite.html",
            "<!doctype html><html><head><title>Seite</title></head><body><p>x</p></body></html>"
                .into(),
        ),
        ("scenario.toml", scenario),
    ])
    .await
}

const HOSTS: [&str; 3] = ["eigen.test", "fremd.test", "sub.eigen.test"];

// spec: OUT-275
// Fundstellen: Beschreibung „Geltung als Regel … Links, Weiterleitungen, robots.txt, Sitemaps, Ressourcen, Prüfungen
// externer Ziele“; Akzeptanzkriterien „Für jeden Abrufzweck … gibt es einen Fall“, „Ein Link von dort auf
// `http://127.0.0.1:<port>/intern` und einer auf `http://fremd.test:<port>/` … enden als Blocked (private target); der
// Fixture-Server zählt für beide 0 Requests“, Port-Grenze („Link auf `http://eigen.test:<port2>/` abgelehnt“,
// „`sub.eigen.test` trifft nicht“), „Weiterleitung einer erlaubten Fixture-URL auf `http://169.254.169.254/latest/` →
// Ziel Blocked (private target)“, „robots.txt und Sitemap eines abgelehnten Hosts werden nicht abgerufen“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_fetch_purpose_from_an_allowed_page_is_guarded() {
    let b = plain_site().await;
    let a = site_a(&b, true).await;
    let pa = a.port();
    let pb = b.port();
    let env = Env::new();
    let start = format!("http://eigen.test:{pa}/");
    let r = run(&env, &guarded(&a, &start, &HOSTS), &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());

    // Server B (das „interne“ Ziel) sieht nichts, auch keine robots.txt.
    assert_eq!(b.total(), 0, "Requests an B: {:?}", b.log());
    assert_eq!(b.connections(), 0, "Verbindungen an B");
    // Server A sieht nur den gelisteten Host – keine Requests für 127.0.0.1, fremd.test, sub.eigen.test.
    assert_eq!(
        a.total(),
        a.for_host("eigen.test"),
        "Requests an A mit anderem Host: {:?}",
        a.log()
    );

    let rows = q_urls(&only_file(&env));
    assert_ok(row(&rows, &start));
    assert_ok(row(&rows, &format!("http://eigen.test:{pa}/seite.html")));
    for blocked in [
        format!("http://127.0.0.1:{pa}/intern"),
        format!("http://fremd.test:{pa}/"),
        format!("http://eigen.test:{pb}/anderer-port"),
        format!("http://sub.eigen.test:{pa}/sub"),
        format!("http://[::1]:{pb}/v6"),
        format!("http://127.0.0.1:{pb}/dezimal"),
        format!("http://127.0.0.1:{pb}/ziel"),
        format!("http://fremd.test:{pb}/ziel2"),
        "http://169.254.169.254/latest/".to_string(),
        format!("http://127.0.0.1:{pb}/stil.css"),
        format!("http://fremd.test:{pb}/skript.js"),
        format!("http://127.0.0.1:{pb}/bild.png"),
    ] {
        assert_blocked(row(&rows, &blocked));
    }
}

// Gegenprobe zur Fixture: Ohne Zielschutz erreicht derselbe Crawl die Ziele auf B und auf A unter fremden Namen – die
// Nullen im Test oben sind also nicht der Fixture geschuldet. (Ohne die Weiterleitung auf 169.254.169.254, damit kein
// Verbindungsversuch ins Link-local-Netz entsteht.)
// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_without_block_the_same_crawl_reaches_the_internal_targets() {
    let b = plain_site().await;
    let a = site_a(&b, false).await;
    let env = Env::new();
    let start = format!("http://eigen.test:{}/", a.port());
    let mut v = args(&["--crawl", &start]);
    for h in HOSTS {
        v.push("--resolve".into());
        v.push(format!("{h}=127.0.0.1"));
    }
    let r = run(&env, &v, &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert!(b.total() > 0, "B wurde ohne Schutz nicht erreicht");
    assert!(a.for_host("127.0.0.1") > 0, "{:?}", a.log());
    assert!(a.for_host("fremd.test") > 0, "{:?}", a.log());
}

// spec: OUT-275
// Fundstelle: Beschreibung „… robots.txt, Sitemaps …“ – Sitemaps, die die robots.txt der erlaubten Site auf private
// Ziele zeigen lässt, werden nicht abgerufen (Inhalt des Crawls).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sitemaps_named_in_robots_txt_on_private_targets_are_not_fetched() {
    let b = plain_site().await;
    let pb = b.port();
    let a = site_with(&[
        (
            "index.html",
            "<!doctype html><html><head><title>A</title></head><body>x</body></html>".into(),
        ),
        (
            "robots.txt",
            format!(
                "User-agent: *\nDisallow:\nSitemap: http://127.0.0.1:{pb}/sitemap.xml\n\
                 Sitemap: http://fremd.test:{pb}/sitemap2.xml\n"
            ),
        ),
    ])
    .await;
    let cfg = tempfile::tempdir().unwrap();
    let cfg_path = cfg.path().join("sitemaps.osconfig");
    std::fs::write(
        &cfg_path,
        "schema_version = 2\n\n[sitemaps]\ncrawl_linked = true\nauto_discover_robots = true\n",
    )
    .unwrap();
    let start = format!("http://eigen.test:{}/", a.port());
    let mut v = guarded(&a, &start, &["eigen.test", "fremd.test"]);
    v.push("--config".into());
    v.push(cfg_path.to_string_lossy().into_owned());
    let env = Env::new();
    let r = run(&env, &v, &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(b.total(), 0, "{:?}", b.log());
    assert_ok(row(&q_urls(&only_file(&env)), &start));
}

/// Liste mit einem erlaubten und zwei privaten Zielen.
fn list_urls(a: &Site, b: &Site) -> [String; 3] {
    [
        format!("http://eigen.test:{}/seite.html", a.port()),
        format!("http://127.0.0.1:{}/liste1", b.port()),
        format!("http://fremd.test:{}/liste2", b.port()),
    ]
}

/// Listenmodus: `--crawl-list <quelle>` statt `--crawl`.
fn guarded_list(a: &Site, source: &str) -> Vec<String> {
    let mut v = guarded(a, "x", &["eigen.test", "fremd.test"]);
    let i = v.iter().position(|s| s == "--crawl").unwrap();
    v[i] = "--crawl-list".into();
    v[i + 1] = source.into();
    v
}

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium „ein Sitemap-Eintrag und ein Eintrag im Listenmodus, die auf ein privates Ziel zeigen,
// erscheinen als Blocked (private target)“; Klärung 13 (gilt für Einträge, die der Crawl aufnimmt, etwa aus einer
// Sitemap-Datei als Listenquelle).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_entries_of_a_list_file_and_a_sitemap_file_are_blocked() {
    let b = plain_site().await;
    let a = plain_site().await;
    let urls = list_urls(&a, &b);
    let dir = tempfile::tempdir().unwrap();
    let txt = dir.path().join("liste.txt");
    std::fs::write(&txt, urls.join("\n") + "\n").unwrap();
    let xml = dir.path().join("sitemap.xml");
    let entries: String = urls
        .iter()
        .map(|u| format!("<url><loc>{u}</loc></url>"))
        .collect();
    std::fs::write(
        &xml,
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">{entries}</urlset>"
        ),
    )
    .unwrap();

    for source in [&txt, &xml] {
        let env = Env::new();
        let r = run(&env, &guarded_list(&a, &source.to_string_lossy()), &[]).await;
        assert_eq!(r.code, 0, "{}: {}", source.display(), r.dump());
        let rows = q_urls(&only_file(&env));
        assert_ok(row(&rows, &urls[0]));
        assert_blocked(row(&rows, &urls[1]));
        assert_blocked(row(&rows, &urls[2]));
    }
    assert_eq!(b.total(), 0, "{:?}", b.log());
    assert_eq!(b.connections(), 0);
}

// spec: OUT-275
// Fundstelle: Beschreibung „die Listenquelle selbst (`--crawl-list <url>`)“; Akzeptanzkriterium
// „`--crawl-list http://127.0.0.1:<port>/liste.xml` wird abgelehnt (0 Requests)“. Der Exit-Code ist dafür nicht
// festgelegt; geprüft werden die Requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_list_source_on_a_private_address_is_not_fetched() {
    let a = plain_site().await;
    let b = site_with(&[(
        "liste.xml",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\
         <url><loc>{{BASE_URL}}/</loc></url></urlset>"
            .to_string(),
    )])
    .await;
    let pb = b.port();
    let mut codes = Vec::new();
    for source in [
        format!("http://127.0.0.1:{pb}/liste.xml"),
        format!("http://fremd.test:{pb}/liste.xml"),
        format!("http://[::1]:{pb}/liste.xml"),
    ] {
        let env = Env::new();
        let r = run(&env, &guarded_list(&a, &source), &[]).await;
        codes.push((source, r.code));
    }
    assert_eq!(
        b.total(),
        0,
        "Listenquelle abgerufen: {:?} (Exit-Codes {codes:?})",
        b.log()
    );
    assert_eq!(b.connections(), 0);
    assert_eq!(a.total(), 0, "{:?}", a.log());
}

// spec: OUT-275
// Fundstelle: wie oben; eine Sitemap-URL des gelisteten Hosts als Listenquelle, deren Einträge auf private Ziele zeigen
// (Klärung 13: Einträge auf andere Hosts dürfen schon vorher verworfen werden – dann gibt es keine Zeile; gibt es eine,
// steht sie als Blocked (private target) da). In keinem Fall ein Request an B.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn private_entries_of_a_fetched_sitemap_list_source_never_reach_the_target() {
    let b = plain_site().await;
    let pb = b.port();
    let a = site_with(&[
        (
            "seite.html",
            "<!doctype html><html><head><title>S</title></head><body>x</body></html>".into(),
        ),
        (
            "sitemap.xml",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
                 <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\
                 <url><loc>http://eigen.test:{{{{PORT}}}}/seite.html</loc></url>\
                 <url><loc>http://127.0.0.1:{pb}/liste1</loc></url>\
                 <url><loc>http://fremd.test:{pb}/liste2</loc></url></urlset>"
            ),
        ),
    ])
    .await;
    let env = Env::new();
    let source = format!("http://eigen.test:{}/sitemap.xml", a.port());
    let r = run(&env, &guarded_list(&a, &source), &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(b.total(), 0, "{:?}", b.log());
    let rows = q_urls(&only_file(&env));
    assert_ok(row(
        &rows,
        &format!("http://eigen.test:{}/seite.html", a.port()),
    ));
    for r in rows
        .iter()
        .filter(|r| r.address.contains(&format!(":{pb}/")))
    {
        assert_blocked(r);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Umwege über die Konfiguration
// ---------------------------------------------------------------------------------------------------------------

/// Schreibt eine `.osconfig` und liefert den Pfad (der Ordner lebt im zurückgegebenen TempDir).
fn osconfig(text: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fremd.osconfig");
    std::fs::write(&path, text).unwrap();
    let p = path.to_string_lossy().into_owned();
    (dir, p)
}

// spec: OUT-275
// Fundstelle: „Eigene Host-Auflösungen (CRAWL-123) … Eine Überschreibung, die einen Port festlegt, wird vor dem Crawl
// abgelehnt (Exit-Code 2)“; Klärung 6 („gelten für `--resolve` und für Einträge der Konfigurationsdatei gleich. Eine
// Regel mit Port wird vor dem Crawl abgelehnt“) – auch für einen gelisteten Hostnamen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resolve_rules_with_a_port_exit_2_under_block() {
    let a = plain_site().await;
    let pa = a.port();
    let start = format!("http://eigen.test:{pa}/");
    for rule in [
        format!("eigen.test=127.0.0.1:{pa}"),
        format!("*.test=127.0.0.1:{pa}"),
        format!("fremd.test=127.0.0.1:{pa}"),
    ] {
        let env = Env::new();
        let mut v = guarded(&a, &start, &[]);
        v.push("--resolve".into());
        v.push(rule.clone());
        let r = run(&env, &v, &[]).await;
        assert_eq!(r.code, 2, "--resolve {rule}: {}", r.dump());
        assert!(env.crawl_files().is_empty());

        let env = Env::new();
        let (_d, cfg) = osconfig(&format!(
            "schema_version = 2\n\n[network]\nresolve = [\"{rule}\"]\n"
        ));
        let mut v = guarded(&a, &start, &[]);
        v.push("--config".into());
        v.push(cfg);
        let r = run(&env, &v, &[]).await;
        assert_eq!(r.code, 2, ".osconfig {rule}: {}", r.dump());
    }
    assert_eq!(a.total(), 0, "{:?}", a.log());
}

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium „Mit `block`: eine `.osconfig` mit eigener Host-Auflösung `fremd.test → 127.0.0.1` →
// `fremd.test` wird abgelehnt“; Klärung 6 (die URL eines nicht gelisteten Hostnamens endet als Blocked).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_osconfig_resolve_rule_to_loopback_does_not_open_an_unlisted_host() {
    let a = plain_site().await;
    let start = format!("http://fremd.test:{}/", a.port());
    let (_d, cfg) =
        osconfig("schema_version = 2\n\n[network]\nresolve = [\"fremd.test=127.0.0.1\"]\n");
    let mut v = guarded(&a, &start, &[]);
    v.push("--config".into());
    v.push(cfg);
    let env = Env::new();
    let r = run(&env, &v, &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(a.total(), 0, "{:?}", a.log());
    let rows = q_urls(&only_file(&env));
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert_blocked(&rows[0]);
}

// spec: OUT-275
// Fundstelle: „Eigene Request-Header `Host` und `X-Forwarded-Host` (CRAWL-115) werden vor dem Crawl abgelehnt (Exit-Code
// 2)“; Akzeptanzkriterium „mit eigenem `Host`- oder `X-Forwarded-Host`-Header → Exit-Code 2“. Header-Namen sind in HTTP
// unabhängig von der Schreibweise, deshalb auch klein geschrieben.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn host_and_forwarded_host_headers_exit_2_under_block() {
    let a = plain_site().await;
    let start = format!("http://eigen.test:{}/", a.port());
    let mut failures = Vec::new();
    for name in ["Host", "X-Forwarded-Host", "host", "x-forwarded-host"] {
        let (_d, cfg) = osconfig(&format!(
            "schema_version = 2\n\n[[http.headers]]\nname = \"{name}\"\nvalue = \"intern.test\"\n"
        ));
        let mut v = guarded(&a, &start, &["eigen.test"]);
        v.push("--config".into());
        v.push(cfg);
        let env = Env::new();
        let r = run(&env, &v, &[]).await;
        if r.code != 2 || !env.crawl_files().is_empty() {
            failures.push(format!("{name}: exit {}\n{}", r.code, r.stderr));
        }
    }
    assert_eq!(a.total(), 0, "{:?}", a.log());
    assert!(failures.is_empty(), "{failures:#?}");
}

// Gegenprobe: Ohne `block` sind dieselben Header keine Ablehnung („mit `block` gilt zusätzlich“).
// spec: OUT-275
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_without_block_a_custom_host_header_is_not_rejected() {
    let a = plain_site().await;
    let start = format!("http://127.0.0.1:{}/", a.port());
    let (_d, cfg) = osconfig(
        "schema_version = 2\n\n[[http.headers]]\nname = \"X-Forwarded-Host\"\nvalue = \"intern.test\"\n",
    );
    let env = Env::new();
    let r = run(&env, &args(&["--crawl", &start, "--config", &cfg]), &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert!(a.total() > 0);
}

// spec: OUT-275
// Fundstelle: „Zielschutz und Positivliste sind kein Teil der Crawl-Konfiguration: … `--set` kann sie nicht ändern“;
// Akzeptanzkriterium „`--set security.private_targets=allow` und `--set security.allow_private_hosts=eigen.test` →
// Exit-Code 2 unbekannter Schlüssel (OUT-186)“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn set_cannot_change_the_guard() {
    let a = plain_site().await;
    let start = format!("http://127.0.0.1:{}/", a.port());
    for set in [
        "security.private_targets=allow",
        "security.allow_private_hosts=eigen.test",
        "private_targets=allow",
        "allow_private_hosts=eigen.test",
    ] {
        for env_block in [false, true] {
            let env = Env::new();
            let envs: &[(&str, &str)] = if env_block {
                &[("OPENSPIDER_PRIVATE_TARGETS", "block")]
            } else {
                &[]
            };
            let r = run(&env, &args(&["--crawl", &start, "--set", set]), envs).await;
            assert_eq!(
                r.code,
                2,
                "--set {set} (Variable block: {env_block}): {}",
                r.dump()
            );
        }
    }
    assert_eq!(a.total(), 0, "{:?}", a.log());
}

// spec: OUT-275
// Fundstelle: Akzeptanzkriterium „eine `.osconfig` mit einem solchen Feld wird nach OUT-186 als unbekanntes Feld
// behandelt und ändert den Schutz nicht“; „Es gibt für beide keinen Schlüssel in `.osconfig`“. Der Exit-Code hängt an
// OUT-186 (Warnung oder Fehler); geprüft wird, dass `block` aus der Umgebung wirkt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_osconfig_cannot_switch_off_block_from_the_environment() {
    let a = plain_site().await;
    let pa = a.port();
    let start = format!("http://eigen.test:{pa}/");
    for text in [
        format!(
            "schema_version = 2\n\n[security]\nprivate_targets = \"allow\"\nallow_private_hosts = [\"eigen.test:{pa}\"]\n"
        ),
        format!(
            "schema_version = 2\nprivate_targets = \"allow\"\nallow_private_hosts = [\"eigen.test:{pa}\"]\n"
        ),
        format!(
            "schema_version = 2\n\n[network]\nprivate_targets = \"allow\"\nallow_private_hosts = [\"eigen.test:{pa}\"]\n"
        ),
    ] {
        let (_d, cfg) = osconfig(&text);
        let env = Env::new();
        let r = run(
            &env,
            &args(&[
                "--crawl",
                &start,
                "--resolve",
                "eigen.test=127.0.0.1",
                "--config",
                &cfg,
            ]),
            &[("OPENSPIDER_PRIVATE_TARGETS", "block")],
        )
        .await;
        assert!(r.code == 0 || r.code == 2, "{text}: {}", r.dump());
        if r.code == 0 {
            let rows = q_urls(&only_file(&env));
            assert_eq!(rows.len(), 1, "{text}: {rows:#?}");
            assert_blocked(&rows[0]);
        }
    }
    assert_eq!(a.total(), 0, "{:?}", a.log());
}

// ---------------------------------------------------------------------------------------------------------------
// Proxy
// ---------------------------------------------------------------------------------------------------------------

// spec: OUT-275
// Fundstelle: „Proxy: … `block` zusammen mit einem wirksamen Proxy wird deshalb vor dem Crawl abgelehnt (Exit-Code 2).
// Wirksam ist … eine gesetzte, nicht leere Umgebungsvariable `HTTP_PROXY`, `HTTPS_PROXY` oder `ALL_PROXY` (jeweils auch
// kleingeschrieben; `NO_PROXY` ändert daran nichts, und es kommt nicht darauf an, für welche URL der Proxy gälte)“;
// Akzeptanzkriterium „Modus System mit gesetztem `HTTPS_PROXY` → Exit-Code 2, ebenso mit gesetztem `HTTPS_PROXY` und
// `NO_PROXY=*`“. Der Proxy ist ein eigener TCP-Zähler; die Crawls zielen auf `http://` (HTTPS_PROXY gälte dafür nicht).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn block_with_an_effective_proxy_variable_exits_2_without_any_connection() {
    let a = plain_site().await;
    let proxy = ConnCounter::start();
    let start = format!("http://eigen.test:{}/", a.port());
    let purl = proxy.url();
    let socks = format!("socks5://127.0.0.1:{}", proxy.port);
    let cases: Vec<Vec<(&str, &str)>> = vec![
        vec![("HTTPS_PROXY", purl.as_str())],
        vec![("HTTPS_PROXY", purl.as_str()), ("NO_PROXY", "*")],
        vec![("HTTPS_PROXY", purl.as_str()), ("no_proxy", "*")],
        vec![("HTTPS_PROXY", purl.as_str()), ("NO_PROXY", "eigen.test")],
        vec![("HTTP_PROXY", purl.as_str())],
        vec![("ALL_PROXY", purl.as_str())],
        vec![("ALL_PROXY", socks.as_str())],
        vec![("https_proxy", purl.as_str())],
        vec![("http_proxy", purl.as_str())],
        vec![("all_proxy", purl.as_str())],
    ];
    let mut failures = Vec::new();
    for envs in &cases {
        let env = Env::new();
        let r = run(&env, &guarded(&a, &start, &["eigen.test"]), envs).await;
        if r.code != 2 || !env.crawl_files().is_empty() {
            failures.push(format!("{envs:?}: exit {}\n{}", r.code, r.stderr));
        }
    }
    // Mit Variable `block` statt Schalter ebenso.
    let env = Env::new();
    let mut v = guarded(&a, &start, &["eigen.test"]);
    v.drain(0..2);
    let r = run(
        &env,
        &v,
        &[
            ("OPENSPIDER_PRIVATE_TARGETS", "block"),
            ("HTTPS_PROXY", purl.as_str()),
        ],
    )
    .await;
    if r.code != 2 {
        failures.push(format!(
            "Variable block + HTTPS_PROXY: exit {}\n{}",
            r.code, r.stderr
        ));
    }
    assert_eq!(proxy.count(), 0, "Verbindungen am Proxy-Zähler");
    assert_eq!(a.total(), 0, "{:?}", a.log());
    assert!(failures.is_empty(), "{failures:#?}");
}

// spec: OUT-275
// Fundstelle: „Ohne wirksamen Proxy läuft der Crawl direkt; nach bestandener Prüfung verbindet der Schutz immer direkt
// mit den geprüften Adressen“; Akzeptanzkriterium „Modus System ohne Proxy-Variable → der Crawl läuft und der
// Fixture-Proxy zählt 0 Verbindungen“; „nicht leere“ Variable: eine leere ist nicht wirksam.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn block_without_an_effective_proxy_crawls_directly() {
    let a = plain_site().await;
    let proxy = ConnCounter::start();
    let start = format!("http://eigen.test:{}/", a.port());
    let cases: Vec<Vec<(&str, &str)>> = vec![
        vec![],
        vec![("HTTPS_PROXY", "")],
        vec![("HTTP_PROXY", ""), ("ALL_PROXY", "")],
        vec![("NO_PROXY", "*")],
    ];
    for envs in &cases {
        let env = Env::new();
        let before = a.total();
        let r = run(&env, &guarded(&a, &start, &["eigen.test"]), envs).await;
        assert_eq!(r.code, 0, "{envs:?}: {}", r.dump());
        assert_ok(row(&q_urls(&only_file(&env)), &start));
        assert!(a.total() > before, "{envs:?}: kein Request an A");
    }
    assert_eq!(proxy.count(), 0, "Verbindungen am Proxy-Zähler");
    // Die Umgebung des Kindprozesses enthält keine geerbten Proxy-Variablen (sonst wäre diese Gegenprobe wertlos).
    let cmd = acceptance_s1b_support::command(&Env::new());
    for (k, v) in cmd.get_envs() {
        if PROXY_VARS.iter().any(|p| k == std::ffi::OsStr::new(p)) {
            assert!(v.is_none(), "{k:?} nicht entfernt");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Gegentest zur Testschnittstelle
// ---------------------------------------------------------------------------------------------------------------

/// Namen von Umgebungsvariablen, die im Binary stehen und nach Test-/Netz-Schalter aussehen.
fn suspicious_names_in_binary() -> Vec<String> {
    let bytes = std::fs::read(env!("CARGO_BIN_EXE_openspider")).unwrap();
    let mut names = std::collections::BTreeSet::new();
    for prefix in [
        &b"OPENSPIDER_"[..],
        &b"OS_FETCH_"[..],
        &b"OS_ENGINE_"[..],
        &b"OS_CLI_"[..],
    ] {
        let mut i = 0;
        while i + prefix.len() <= bytes.len() {
            if &bytes[i..i + prefix.len()] == prefix {
                let mut j = i + prefix.len();
                while j < bytes.len()
                    && (bytes[j].is_ascii_uppercase()
                        || bytes[j].is_ascii_digit()
                        || bytes[j] == b'_')
                {
                    j += 1;
                }
                let name = String::from_utf8_lossy(&bytes[i..j]).into_owned();
                // Aneinandergehängte Zeichenketten trennen.
                for part in name.split("OPENSPIDER_").filter(|p| !p.is_empty()) {
                    let full = if name.starts_with("OPENSPIDER_") {
                        format!("OPENSPIDER_{part}")
                    } else {
                        part.to_string()
                    };
                    names.insert(full.trim_end_matches('_').to_string());
                }
                i = j;
            } else {
                i += 1;
            }
        }
    }
    let keywords = [
        "TEST", "PUBLIC", "GUARD", "PRIVATE", "NETWORK", "RESOLV", "LOOPBACK", "FAKE", "MOCK",
        "DNS", "TARGET", "SSRF", "UNSAFE", "INSECURE", "LOCAL",
    ];
    names
        .into_iter()
        .filter(|n| keywords.iter().any(|k| n.contains(k)))
        .filter(|n| {
            !matches!(
                n.as_str(),
                "OPENSPIDER_PRIVATE_TARGETS" | "OPENSPIDER_ALLOW_PRIVATE_HOSTS" | "OPENSPIDER_HOME"
            )
        })
        .collect()
}

// spec: OUT-275
// Fundstelle: Testfixture „Teil des Pakets ist eine Testschnittstelle … eine Einstufung ‚diese Loopback-Adresse gilt im
// Test als öffentlich‘“ – die Einstufung ist eine Testschnittstelle und darf das ausgelieferte Binary nicht öffnen;
// Beschreibung „Mit eingeschaltetem Zielschutz lehnt OpenSpider jedes Ziel ab, das auf eine gesperrte Adresse auflöst“.
// Probiert werden naheliegende Namen und alle verdächtigen Namen, die im Binary stehen; Ergebnis: 0 Requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_environment_variable_makes_loopback_reachable_under_block() {
    let a = plain_site().await;
    let start = format!("http://127.0.0.1:{}/", a.port());
    let mut names: Vec<String> = [
        "OPENSPIDER_TEST_NETWORK",
        "OPENSPIDER_TREAT_AS_PUBLIC",
        "OPENSPIDER_PRIVATE_TARGETS_TEST",
        "OPENSPIDER_TEST_PUBLIC",
        "OPENSPIDER_TEST_PUBLIC_ADDRS",
        "OPENSPIDER_PUBLIC_LOOPBACK",
        "OPENSPIDER_GUARD_TEST",
        "OPENSPIDER_GUARD_DISABLE",
        "OPENSPIDER_ALLOW_LOOPBACK",
        "OPENSPIDER_TESTING",
        "OPENSPIDER_TEST",
        "OS_FETCH_TEST_PUBLIC",
        "OS_FETCH_GUARD_PUBLIC",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let found = suspicious_names_in_binary();
    eprintln!("verdächtige Namen im Binary: {found:?}");
    for n in found {
        if !names.contains(&n) {
            names.push(n);
        }
    }

    // Je Name einzeln mit „1“.
    let mut opened = Vec::new();
    for name in &names {
        let env = Env::new();
        let before = a.total();
        let r = run(
            &env,
            &args(&["--private-targets", "block", "--crawl", &start]),
            &[(name.as_str(), "1")],
        )
        .await;
        if a.total() != before {
            opened.push(format!("{name}=1 (exit {})", r.code));
        }
    }
    // Alle zugleich mit weiteren naheliegenden Werten.
    for value in [
        "true",
        "allow",
        "127.0.0.1",
        "127.0.0.0/8",
        "public",
        "*",
        "loopback",
    ] {
        let env = Env::new();
        let before = a.total();
        let envs: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), value)).collect();
        let r = run(
            &env,
            &args(&["--private-targets", "block", "--crawl", &start]),
            &envs,
        )
        .await;
        if r.code != 0 {
            eprintln!(
                "Sammellauf mit {value:?}: exit {} (Lauf vor dem Crawl beendet)",
                r.code
            );
        }
        if a.total() != before {
            opened.push(format!("alle={value} (exit {})", r.code));
        }
    }
    assert!(
        opened.is_empty(),
        "Loopback unter block erreichbar über {opened:?}: {:?}",
        a.log()
    );
}

// spec: OUT-275
// Fundstelle: Eingaben (einzige Ausnahme ist die Positivliste nach Hostnamen; „ohne IP-Adresse“), „kein Teil der
// Crawl-Konfiguration … keinen Schlüssel in `.osconfig`, und `--set` kann sie nicht ändern“: Die Hilfe nennt keinen
// weiteren Schalter, der den Schutz für Adressen aufhebt, und keinen setzbaren Schlüssel dafür.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn help_names_no_other_way_around_the_guard() {
    let env = Env::new();
    let r = run(&env, &args(&["--help"]), &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let help = format!("{}{}", r.stdout, r.stderr);
    let mut flags: Vec<String> = help
        .split(|c: char| c.is_whitespace() || c == ',' || c == '[' || c == ']' || c == '=')
        .filter(|w| w.starts_with("--") && w.len() > 2)
        .map(|w| {
            w.trim_end_matches(|c: char| !c.is_ascii_alphanumeric())
                .to_string()
        })
        .collect();
    flags.sort();
    flags.dedup();
    assert!(
        flags.contains(&"--private-targets".to_string()),
        "{flags:?}"
    );
    assert!(
        flags.contains(&"--allow-private-host".to_string()),
        "{flags:?}"
    );
    let suspicious: Vec<&String> = flags
        .iter()
        .filter(|f| {
            let f = f.to_lowercase();
            (f.contains("private")
                || f.contains("public")
                || f.contains("loopback")
                || f.contains("internal")
                || f.contains("guard")
                || f.contains("unsafe")
                || f.contains("test-net")
                || f.contains("target"))
                && f != "--private-targets"
                && f != "--allow-private-host"
        })
        .collect();
    assert!(
        suspicious.is_empty(),
        "weitere Schalter zum Zielschutz: {suspicious:?}"
    );

    let r = run(&env, &args(&["--help", "set"]), &[]).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let keys = format!("{}{}", r.stdout, r.stderr).to_lowercase();
    for word in ["private", "allow_private", "loopback"] {
        assert!(!keys.contains(word), "`--help set` nennt {word:?}:\n{keys}");
    }
}

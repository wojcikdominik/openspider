//! Unabhängige Abnahmetests F2: JavaScript-Rendering von Seiten auf privaten Adressen
//! (CRAWL-078, Nachtrag 14.12.2026; CRAWL-083; OUT-275 Klärung 15).
//!
//! Geschrieben nur aus `docs/spec/01-crawl.md` (CRAWL-078, CRAWL-083) und `docs/spec/06-output-ops.md`
//! (OUT-275, Klärung 15), mit echtem Chromium gegen die eigene Fixture
//! `tests/fixtures/acceptance-f2-render-private`. Alle Hostnamen liegen unter `.test` und zeigen auf
//! 127.0.0.1 (Engine: `network.resolve`, Browser: `--host-resolver-rules`); kein Test verbindet nach außen.
//!
//! **Browser-Anfragen von Engine-Abrufen trennen:** Die Seite `page.html` setzt die Adressen ihrer
//! Skripte, Stylesheets und `fetch()`-Ziele unter `/dyn/` erst zur Laufzeit aus Teilen zusammen und
//! entfernt die eingefügten Elemente nach dem Laden wieder. Diese Adressen stehen also weder im
//! Roh-HTML noch als Link im gerenderten DOM; die Engine kann sie nicht kennen. Jede Anfrage an
//! `/dyn/…` am Server stammt deshalb vom Browser. Dass der Inhalt ankam, zeigt die Wirkung: jedes
//! Skript, Stylesheet und jede `fetch()`-Antwort setzt eine Marke, der Titel des gerenderten DOM ist
//! die sortierte Liste der Marken.
//!
//! **Öffentliche Seite:** Ohne Verbindung nach außen gibt es im Crawl keine Seite auf einer
//! öffentlichen Adresse, und die Engine hat keine Testschnittstelle, die eine Loopback-Seite für das
//! Rendering als öffentlich einstuft (die Einstufung „gilt im Test als öffentlich“ von OUT-275 betrifft
//! nur den Zielschutz). Die Fälle „öffentliche Seite“ und „gemischt“ laufen deshalb eine Ebene tiefer
//! am Renderer (`os_render`): Er bekommt wie von der Engine das Hauptdokument samt der Adresse, von der
//! die Engine es erhalten hat; als öffentliche Adresse dient `203.0.113.7` (Dokumentationsnetz, es wird
//! nie verbunden, weil das Hauptdokument eingespielt wird).
// acceptance: independent

use std::sync::Arc;

use os_engine::testing::test_deps;
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_fetch::{FetchConfig, HttpFetcher};
use os_model::{CrawlConfig, HeaderEntry, RenderingMode};
use os_render::api::MainResponse;
use os_render::{LaunchOpts, RenderOpts, Renderer};
use os_store::{CrawlFile, OpenMode};
use os_testsite::{RequestRecord, TestSite};

const FIXTURE: &str = "acceptance-f2-render-private";
const UA: &str = "F2-Abnahme-Agent (Test)";
const LANG: &str = "de-DE,de;q=0.9";
const PROBE_HEADER: &str = "X-F2-Probe";
const PROBE_VALUE: &str = "same-identity";
/// Öffentliche Adresse für den Renderer-Fall (RFC 5737, TEST-NET-3); es wird nie dorthin verbunden.
const PUBLIC_ADDRESS: &str = "203.0.113.7";

/// Echte Browser laufen nacheinander (ein Chromium zur Zeit).
static BROWSER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Chromium muss da sein; fehlt es, ist der Test rot und sagt das deutlich (übersprungen zählt nicht).
fn require_chromium() {
    match os_render::provision::resolve(None) {
        Ok(found) => println!("F2-CHROMIUM: {} ({:?})", found.path.display(), found.source),
        Err(e) => {
            panic!("CHROMIUM FEHLT – dieser Test ist NICHT gelaufen und zählt nicht als grün: {e}")
        }
    }
}

struct Crawled {
    site: TestSite,
    file: CrawlFile,
    _dir: tempfile::TempDir,
}

impl Crawled {
    fn alpha(&self, path: &str) -> String {
        format!("http://alpha.test:{}{path}", self.site.port())
    }
    fn text(&self, sql: &str, url: &str) -> Option<String> {
        self.file
            .conn()
            .query_row(sql, [url], |r| r.get(0))
            .unwrap_or(None)
    }
    fn int(&self, sql: &str, url: &str) -> i64 {
        self.file
            .conn()
            .query_row(sql, [url], |r| r.get(0))
            .unwrap()
    }
    fn title(&self, path: &str) -> String {
        self.text("SELECT title_1 FROM urls WHERE url = ?1", &self.alpha(path))
            .unwrap_or_default()
    }
    fn render_status(&self, path: &str) -> Option<String> {
        self.text(
            "SELECT r.status FROM render_pages r JOIN urls u ON u.id = r.url_id WHERE u.url = ?1",
            &self.alpha(path),
        )
    }
    /// GET-Anfragen an `path` (ohne Query), in Eingangsreihenfolge.
    fn gets(&self, path: &str) -> Vec<RequestRecord> {
        self.site
            .requests()
            .into_iter()
            .filter(|r| r.method == "GET" && r.path() == path)
            .collect()
    }
}

/// Crawl ab `http://alpha.test:<port>/start` (Weiterleitung mit Cookie auf `/page.html`).
/// `alpha.test` und `beta.test` zeigen auf 127.0.0.1, der Port kommt aus der URL; so erreicht
/// `alpha.test:<port2>` den zweiten Listener der Testsite.
async fn crawl_loopback(mode: RenderingMode) -> Crawled {
    let site = TestSite::start(FIXTURE)
        .await
        .unwrap_or_else(|e| panic!("Testsite {FIXTURE} startet nicht: {e}"));
    let mut cfg = CrawlConfig::default();
    cfg.rendering.mode = mode;
    cfg.rendering.ajax_timeout_s = 2.0;
    cfg.rendering.screenshots.enabled = false;
    cfg.speed.threads = 1;
    cfg.user_agent.http = Some(UA.into());
    cfg.http.accept_language = Some(LANG.into());
    cfg.http.headers.push(HeaderEntry {
        name: PROBE_HEADER.into(),
        value: PROBE_VALUE.into(),
        host: None,
    });
    cfg.network.resolve = vec!["alpha.test=127.0.0.1".into(), "beta.test=127.0.0.1".into()];

    let deps = test_deps();
    let fetch_cfg = FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone())
        .expect("Abrufkonfiguration");
    let fetcher = Arc::new(HttpFetcher::new(fetch_cfg).expect("HTTP-Abrufer"));
    let dir = tempfile::tempdir().expect("temporäres Verzeichnis");
    let path = dir.path().join("crawl.ospider");
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider {
            start_url: format!("http://alpha.test:{}/start", site.port()),
        },
        file: path.clone(),
        project: "test".into(),
        name: "acceptance-f2".into(),
    };
    let handle = start_crawl(fetcher, request, deps)
        .await
        .unwrap_or_else(|e| panic!("Crawl startet nicht: {e}"));
    let summary = handle
        .wait()
        .await
        .unwrap_or_else(|e| panic!("Crawl schlägt fehl: {e}"));
    println!("F2-CRAWL ({mode:?}): {summary:?}");
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).expect("Crawl-Datei öffnen");
    Crawled {
        site,
        file,
        _dir: dir,
    }
}

async fn crawl_js() -> Crawled {
    require_chromium();
    let c = crawl_loopback(RenderingMode::JavaScript).await;
    assert_eq!(
        c.render_status("/page.html").as_deref(),
        Some("ok"),
        "page.html muss gerendert sein"
    );
    c
}

/// Die neun Browser-Ziele: (Marke, Pfad, erwarteter Host-Header).
fn browser_targets(c: &Crawled) -> Vec<(String, String, String)> {
    let (p1, p2) = (c.site.port(), c.site.port2());
    let mut out = Vec::new();
    for (kind, ext) in [("js", "js"), ("css", "css"), ("fetch", "txt")] {
        for (target, host) in [
            ("same", format!("alpha.test:{p1}")),
            ("port", format!("alpha.test:{p2}")),
            ("host", format!("beta.test:{p1}")),
        ] {
            out.push((
                format!("{kind}-{target}"),
                format!("/dyn/{kind}-{target}.{ext}"),
                host,
            ));
        }
    }
    out
}

// Kriterium „Seite auf einem Hostnamen, der auf Loopback zeigt, mit externem Skript, Stylesheet und
// fetch() – je einmal vom selben Ursprung, von einem anderen Port desselben Hostnamens und von einem
// zweiten Hostnamen auf Loopback“: Der Browser stellt jede Anfrage (am Server über /dyn/ erkennbar),
// die Skripte laufen und verändern das DOM, das gerenderte Ergebnis enthält die Änderung.
// spec: CRAWL-078
#[tokio::test]
async fn loopback_page_browser_loads_script_stylesheet_and_fetch_from_all_three_origins() {
    let _guard = BROWSER.lock().await;
    let c = crawl_js().await;
    let title = c.title("/page.html");
    println!("F2-TITEL page.html (gerendert): {title:?}");
    let marks: Vec<&str> = title.split(' ').collect();
    let mut failures = Vec::new();
    for (mark, path, host) in browser_targets(&c) {
        let requests = c.gets(&path);
        let from_host = requests
            .iter()
            .filter(|r| r.header("host") == Some(host.as_str()))
            .count();
        println!(
            "F2-ZIEL {path} an {host}: {} GET, davon {from_host} mit passendem Host; Marke im DOM: {}",
            requests.len(),
            marks.contains(&mark.as_str())
        );
        if from_host == 0 {
            failures.push(format!("keine Browser-Anfrage an http://{host}{path}"));
        }
        if !marks.contains(&mark.as_str()) {
            failures.push(format!("Marke {mark:?} fehlt im gerenderten Titel"));
        }
    }
    // Statisch eingebundenes Skript und Stylesheet desselben Ursprungs wirken ebenfalls.
    for mark in ["static-js", "static-css"] {
        if !marks.contains(&mark) {
            failures.push(format!("Marke {mark:?} fehlt im gerenderten Titel"));
        }
    }
    assert!(
        failures.is_empty(),
        "CRAWL-078 (Nachtrag 14.12.2026) verletzt:\n{}\nTitel: {title:?}",
        failures.join("\n")
    );
}

// Kriterium „Der Browser verwendet denselben User-Agent, dieselben Header, Cookies … wie der
// HTTP-Client“ für eine Seite auf Loopback. Geprüft an Anfragen, die nur der Browser stellt (/dyn/).
// Das Cookie setzt allein die Weiterleitung /start, die nur die Engine sieht.
// spec: CRAWL-078
#[tokio::test]
async fn loopback_page_browser_requests_keep_user_agent_headers_and_cookies() {
    let _guard = BROWSER.lock().await;
    let c = crawl_js().await;
    let engine_page = c
        .gets("/page.html")
        .into_iter()
        .next()
        .expect("die Engine ruft page.html ab");
    assert!(
        engine_page
            .header("cookie")
            .is_some_and(|v| v.contains("f2_cookie=from-engine")),
        "Vorbedingung: die Engine sendet das Cookie aus /start beim Abruf von page.html: {:?}",
        engine_page.headers
    );
    let mut failures = Vec::new();
    for (_, path, host) in browser_targets(&c) {
        let same_hostname = host.starts_with("alpha.test:");
        for r in c.gets(&path) {
            let ua = r.header("user-agent");
            if ua != Some(UA) {
                failures.push(format!(
                    "{path} ({host}): User-Agent {ua:?}, erwartet {UA:?}"
                ));
            }
            // Eigene Header gelten für die Crawl-Domain (CRAWL-115), also für alpha.test auf beiden Ports.
            // Ein fetch() an einen anderen Ursprung bleibt außen vor (dort entscheidet CORS).
            let cross_origin_fetch =
                path.starts_with("/dyn/fetch-") && !path.ends_with("-same.txt");
            if same_hostname && !cross_origin_fetch {
                if r.header(PROBE_HEADER) != Some(PROBE_VALUE) {
                    failures.push(format!(
                        "{path} ({host}): {PROBE_HEADER} = {:?}",
                        r.header(PROBE_HEADER)
                    ));
                }
                if r.header("accept-language") != Some(LANG) {
                    failures.push(format!(
                        "{path} ({host}): Accept-Language = {:?}",
                        r.header("accept-language")
                    ));
                }
            }
            if host == format!("alpha.test:{}", c.site.port())
                && !r
                    .header("cookie")
                    .is_some_and(|v| v.contains("f2_cookie=from-engine"))
            {
                failures.push(format!(
                    "{path} ({host}): Cookie der Engine fehlt: {:?}",
                    r.header("cookie")
                ));
            }
        }
    }
    let same_origin = c.gets("/dyn/fetch-same.txt").len() + c.gets("/dyn/js-same.js").len();
    assert!(
        same_origin > 0,
        "keine Browser-Anfrage desselben Ursprungs, Identität nicht prüfbar (siehe Test zu den drei Ursprüngen)"
    );
    assert!(
        failures.is_empty(),
        "CRAWL-078 „dieselbe Identität im Browser“ verletzt:\n{}",
        failures.join("\n")
    );
}

// robots.txt gilt auch für Ressourcen, die der Browser einer Loopback-Seite anfordert: Das Skript unter
// Disallow: /blocked/ wird nicht geladen (0 Anfragen, keine Wirkung) und als blockiert gemeldet.
// spec: CRAWL-078
// spec: CRAWL-083
#[tokio::test]
async fn loopback_page_robots_txt_still_blocks_browser_resources() {
    let _guard = BROWSER.lock().await;
    let c = crawl_js().await;
    let requests = c.gets("/blocked/app.js");
    assert_eq!(
        requests.len(),
        0,
        "robots.txt sperrt /blocked/, trotzdem angefragt: {:?}",
        requests.iter().map(|r| &r.headers).collect::<Vec<_>>()
    );
    let title = c.title("/page.html");
    assert!(
        !title.split(' ').any(|m| m == "blocked-js"),
        "gesperrtes Skript lief: {title:?}"
    );
    let blocked = c.int(
        "SELECT COUNT(*) FROM render_blocked b JOIN urls u ON u.id = b.url_id \
         WHERE u.url = ?1 AND b.url LIKE '%/blocked/app.js' AND b.reason = 'robots'",
        &c.alpha("/page.html"),
    );
    assert!(
        blocked >= 1,
        "gesperrtes Skript fehlt in den blockierten Ressourcen von page.html"
    );
}

// „/csr.html liefert im JS-Modus Titel und Links aus dem Skript; im Textmodus nicht“ – hier für eine
// Seite auf einem Loopback-Hostnamen, deren externes Skript Überschrift und Link einfügt.
// spec: CRAWL-078
#[tokio::test]
async fn loopback_page_title_heading_and_link_come_from_script_only_in_js_mode() {
    let _guard = BROWSER.lock().await;
    let text = crawl_loopback(RenderingMode::Text).await;
    assert_eq!(text.title("/page.html"), "Rohfassung");
    assert_eq!(
        text.text(
            "SELECT h1_1 FROM urls WHERE url = ?1",
            &text.alpha("/page.html")
        ),
        None
    );
    assert_eq!(
        text.int(
            "SELECT COUNT(*) FROM urls WHERE url = ?1",
            &text.alpha("/from-js.html")
        ),
        0,
        "Textmodus darf den Skript-Link nicht kennen"
    );
    drop(text);

    let js = crawl_js().await;
    let title = js.title("/page.html");
    assert!(
        title.split(' ').any(|m| m == "static-js"),
        "Titel stammt nicht aus dem Skript: {title:?}"
    );
    assert_eq!(
        js.text(
            "SELECT h1_1 FROM urls WHERE url = ?1",
            &js.alpha("/page.html")
        )
        .as_deref(),
        Some("Aus dem Skript")
    );
    assert_eq!(
        js.int(
            "SELECT COUNT(*) FROM urls WHERE url = ?1 AND in_tables = 1",
            &js.alpha("/from-js.html")
        ),
        1,
        "Link aus dem Skript wurde nicht gefunden"
    );
}

// „Der Browser lädt keine URL zweimal von der Website, wenn die Engine die Antwort bereits hat.“ Ob das
// nach dem Nachtrag für Seiten auf privaten Adressen weiter gilt, lässt die Spec offen (Bericht,
// Spec-Unklarheit). Dieser Test beobachtet nur und gibt die Zahl aus; er prüft sie nicht.
// spec: CRAWL-078
#[tokio::test]
async fn loopback_page_main_document_fetch_count_is_reported() {
    let _guard = BROWSER.lock().await;
    let c = crawl_js().await;
    let page = c.gets("/page.html");
    let from_js = c.gets("/from-js.html");
    println!(
        "F2-BEOBACHTUNG Hauptdokument: /page.html {} GET-Abrufe, /from-js.html {} GET-Abrufe (Seiten auf Loopback, JS-Modus)",
        page.len(),
        from_js.len()
    );
    for (i, r) in page.iter().enumerate() {
        println!(
            "F2-BEOBACHTUNG /page.html Abruf {}: conn {}, User-Agent {:?}, Cookie {:?}, Sec-Fetch-Mode {:?}",
            i + 1,
            r.conn_id,
            r.header("user-agent"),
            r.header("cookie"),
            r.header("sec-fetch-mode")
        );
    }
    assert!(!page.is_empty(), "page.html wurde gar nicht abgerufen");
}

// ---------------------------------------------------------------------------------------------------
// Renderer-Ebene: öffentliche Seite und gemischte Seiten (siehe Modulkommentar).

async fn launch_renderer() -> Renderer {
    require_chromium();
    Renderer::launch(LaunchOpts {
        host_resolver_rules: vec![
            "MAP intra.test 127.0.0.1".into(),
            "MAP public.test 127.0.0.1".into(),
        ],
        ..Default::default()
    })
    .await
    .unwrap_or_else(|e| panic!("CHROMIUM startet nicht – Test NICHT gelaufen: {e}"))
}

/// Rendert `probe-page.html?n=<n>` wie die Engine: mit eingespieltem Hauptdokument und der Adresse,
/// von der die Engine es erhalten hat.
async fn render_probe(
    renderer: &Renderer,
    site: &TestSite,
    host: &str,
    address: &str,
    n: u32,
) -> os_render::RenderedPage {
    let body = std::fs::read_to_string(
        os_testsite::fixtures_root()
            .join(FIXTURE)
            .join("probe-page.html"),
    )
    .expect("Fixture probe-page.html")
    .replace("{{PORT}}", &site.port().to_string());
    let opts = RenderOpts {
        ajax_timeout_ms: 1_500,
        screenshots: false,
        main_response: Some(MainResponse {
            status: 200,
            headers: vec![("Content-Type".into(), "text/html; charset=utf-8".into())],
            body: body.into_bytes(),
        }),
        main_response_address: Some(address.parse().expect("IP-Adresse")),
        ..RenderOpts::default()
    };
    let url = format!("http://{host}:{}/probe-page.html?n={n}", site.port());
    renderer
        .render(&url, &opts)
        .await
        .unwrap_or_else(|e| panic!("Rendern von {url} schlägt fehl: {e}"))
}

/// Anfragen des Browsers an die Loopback-Ziele des Durchgangs `n` (alle Methoden).
fn probe_requests(site: &TestSite, n: u32) -> Vec<String> {
    let prefix = format!("/probe/{n}-");
    site.requests()
        .into_iter()
        .filter(|r| r.path().starts_with(&prefix))
        .map(|r| format!("{} {} (Host {:?})", r.method, r.path(), r.header("host")))
        .collect()
}

/// Kriterium „Seite, die für den Test als öffentlich gilt, mit einem Skript, das per fetch() und per
/// eingefügtem <img> ein Ziel auf Loopback anspricht: 0 Anfragen des Browsers an dieses Ziel; die Seite
/// wird trotzdem gerendert.“ Öffentlich gilt die Seite, weil die Engine ihr Hauptdokument von einer
/// öffentlichen Adresse erhalten hat (Renderer-Ebene, siehe Modulkommentar).
// spec: CRAWL-078
#[tokio::test]
async fn public_page_script_reaches_no_loopback_target_and_page_is_still_rendered() {
    let _guard = BROWSER.lock().await;
    let site = TestSite::start(FIXTURE).await.unwrap();
    let renderer = launch_renderer().await;
    let page = render_probe(&renderer, &site, "public.test", PUBLIC_ADDRESS, 7).await;
    renderer.close().await;
    let probes = probe_requests(&site, 7);
    let main = site
        .requests()
        .into_iter()
        .filter(|r| r.path() == "/probe-page.html")
        .count();
    println!(
        "F2-OEFFENTLICH Anfragen an Loopback-Ziele: {probes:?}; Abrufe des Hauptdokuments: {main}"
    );
    assert!(
        page.dom_html.contains("skript-gelaufen-7"),
        "öffentliche Seite wurde nicht gerendert (Skript lief nicht)"
    );
    assert_eq!(
        main, 0,
        "Hauptdokument einer öffentlichen Seite: Antwort der Engine wird wiederverwendet (kein Abruf)"
    );
    assert!(
        probes.is_empty(),
        "Skript einer öffentlichen Seite erreichte Loopback-Ziele: {probes:?}"
    );
}

/// Kriterium „gemischter Crawl … verhält sich nach dem gebauten Umfang (je Seite oder je Crawl); der
/// Test nennt den Umfang“. Beobachteter Umfang: **je Seite**, am Renderer in einer Browser-Sitzung –
/// Loopback-Seite, öffentliche Seite, wieder Loopback-Seite (beide Richtungen des Wechsels). Ein
/// gemischter Crawl über die Engine ist ohne Verbindung nach außen nicht prüfbar (Bericht).
// spec: CRAWL-078
#[tokio::test]
async fn mixed_pages_follow_the_address_of_each_page_in_one_browser_session() {
    let _guard = BROWSER.lock().await;
    let site = TestSite::start(FIXTURE).await.unwrap();
    let renderer = launch_renderer().await;
    let first = render_probe(&renderer, &site, "intra.test", "127.0.0.1", 1).await;
    let public = render_probe(&renderer, &site, "public.test", PUBLIC_ADDRESS, 2).await;
    let back = render_probe(&renderer, &site, "intra.test", "127.0.0.1", 3).await;
    renderer.close().await;
    for (n, page) in [(1, &first), (2, &public), (3, &back)] {
        println!(
            "F2-GEMISCHT Durchgang {n}: Skript gelaufen {}, Anfragen {:?}",
            page.dom_html.contains(&format!("skript-gelaufen-{n}")),
            probe_requests(&site, n)
        );
        assert!(
            page.dom_html.contains(&format!("skript-gelaufen-{n}")),
            "Durchgang {n} nicht gerendert"
        );
    }
    let mut failures = Vec::new();
    for n in [1, 3] {
        for i in 0..2 {
            for kind in ["fetch.txt", "img.png"] {
                let path = format!("/probe/{n}-{i}-{kind}");
                if !site.requests().iter().any(|r| r.path() == path) {
                    failures.push(format!(
                        "Loopback-Seite (Durchgang {n}): keine Anfrage an {path}"
                    ));
                }
            }
        }
    }
    let leaked = probe_requests(&site, 2);
    if !leaked.is_empty() {
        failures.push(format!(
            "öffentliche Seite (Durchgang 2) erreichte Loopback: {leaked:?}"
        ));
    }
    assert!(
        failures.is_empty(),
        "Umfang je Seite verletzt:\n{}",
        failures.join("\n")
    );
}

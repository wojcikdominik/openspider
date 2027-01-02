//! M4-BILD: Bilder aus der Crawl-Datei und der Bildlader (08 AI-026) gegen die Fixture `tests/fixtures/ai/images/`
//! (eigener Host `img.ai.test`, fremder Host `cdn-extern.test`); Tempo in simulierter Zeit mit einem Abrufer im Speicher.
use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_engine::ai_images::{load_images, CrawlImageLoader, ImageFetchPlan};
use os_engine::testing::{crawl_fixture_with, test_deps, FixtureCrawl, TokioClock};
use os_fetch::guard::{GuardRule, PrivateTargets, ProtectedFetcher, TestNetwork};
use os_fetch::{
    Fetch, FetchOutcome, FetchPurpose, FetchRequest, FetchResult, HttpFetcher, MemorySecretStore,
};
use os_model::ai::hook::{ImageLoadError, ImageLoader};
use os_model::config::{BasicAuth, HeaderEntry};
use os_model::{Clock, CrawlConfig, ManualClock, RobotsMode, SystemClock};
use os_testsite::TestSite;

const HOST: &str = "img.ai.test";
const EXTERN: &str = "cdn-extern.test";

fn url(path: &str) -> String {
    format!("http://{HOST}{path}")
}

fn base_config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.http.retries_5xx = 0;
    cfg.http.retries_network = 0;
    cfg.speed.auto = false;
    cfg
}

async fn crawl(cfg: CrawlConfig) -> (FixtureCrawl, PathBuf) {
    let fx = crawl_fixture_with("ai/images", &url("/"), cfg, test_deps()).await;
    fx.file.checkpoint_and_truncate().unwrap();
    let path = fx.dir.path().join("crawl.ospider");
    fx.site.reset_request_log();
    (fx, path)
}

fn with_site(cfg: &CrawlConfig, site: &TestSite) -> CrawlConfig {
    let mut cfg = cfg.clone();
    cfg.network.resolve.push(format!("*.test={}", site.addr()));
    cfg
}

fn loader(
    fx: &FixtureCrawl,
    path: &Path,
    cfg: &CrawlConfig,
    secrets: &MemorySecretStore,
) -> CrawlImageLoader {
    let cfg = with_site(cfg, &fx.site);
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let plan = ImageFetchPlan::new(&cfg, secrets, clock.clone()).unwrap();
    let build = |c: &os_fetch::FetchConfig| -> Arc<dyn Fetch> {
        Arc::new(
            HttpFetcher::new(c.clone())
                .unwrap()
                .refusing_declared_oversize(),
        )
    };
    let (internal, external) = (build(&plan.internal), build(&plan.external));
    CrawlImageLoader::new(path, &cfg, plan, internal, external, clock).unwrap()
}

fn header<'a>(r: &'a os_testsite::RequestRecord, name: &str) -> Option<&'a str> {
    r.headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

// spec: AI-026
// spec: AI-030
// spec: AI-056
// Einträge je Paar (Bild-URL, normalisierter Alt-Text): Leerraum unterscheidet nicht, Groß- und Kleinschreibung schon.
// Kontext und Titel stammen von der Seite mit der kleinsten Adresse; nur verlinkte Bilder gehören nicht dazu.
#[tokio::test]
async fn entries_are_pairs_of_image_and_normalized_alt_text() {
    let mut cfg = base_config();
    cfg.extraction.store_html = true;
    let (_fx, path) = crawl(cfg.clone()).await;
    let pages = os_engine::ai_input::load_pages(&path, &cfg).unwrap();
    let images = load_images(&path, &pages).unwrap();
    let mut pairs: Vec<(String, Option<String>, u64)> = images
        .iter()
        .map(|i| (i.url.clone(), i.alt.clone(), i.pages))
        .collect();
    pairs.sort();
    let some = |s: &str| Some(s.to_string());
    assert_eq!(
        pairs,
        [
            (format!("http://{EXTERN}/x.png"), some("Fremd"), 1),
            (url("/img/a.png"), some("Alpha"), 2),
            (url("/img/a.png"), some("alpha"), 1),
            (url("/img/deco.png"), some(""), 1),
            (url("/img/noalt.png"), None, 1),
        ]
    );
    let alpha = images
        .iter()
        .find(|i| i.alt.as_deref() == Some("Alpha"))
        .unwrap();
    assert_eq!(alpha.page_url, url("/"));
    assert_eq!(alpha.page_title.as_deref(), Some("Bilder"));
    assert_eq!(alpha.page_lang.as_deref(), Some("de"));
    assert_eq!(alpha.context.as_deref(), Some("MOCK-ID:bild-a Legende A"));
    assert!(alpha.internal && alpha.status_code == Some(200));
    assert_eq!(alpha.size_bytes, Some(4_096));
    let foreign = images.iter().find(|i| i.url.contains(EXTERN)).unwrap();
    assert!(!foreign.internal);
}

// spec: AI-026
// Regeln des Crawls: User-Agent, eigene Header, Anmeldung nur am eigenen Host; robots.txt je Ursprung einmal; keine Seite
// abgerufen; `urls` und Manifest unverändert. Fremder Host: ohne Anmeldung und eigene Header.
#[tokio::test]
async fn loads_follow_the_crawl_configuration_and_leave_the_file_alone() {
    let mut cfg = base_config();
    cfg.user_agent.http = Some("BildTest/1.0".into());
    cfg.http.headers = vec![HeaderEntry {
        name: "X-Projekt".into(),
        value: "eigen".into(),
        host: None,
    }];
    let (fx, path) = crawl(cfg.clone()).await;
    cfg.auth.basic = vec![BasicAuth {
        prefix: url("/"),
        username: "tester".into(),
        secret_ref: "bild".into(),
    }];
    cfg.ai.images.include_external = true;
    let secrets = MemorySecretStore::new();
    secrets.set("bild", "geheim");
    let before = std::fs::read(&path).unwrap();
    let l = loader(&fx, &path, &cfg, &secrets);
    let bytes = l.load(&url("/img/a.png")).await.unwrap();
    assert_eq!(bytes.0.len(), 4_096);
    assert_eq!(l.load(&url("/weiter/ok")).await.unwrap().0.len(), 4_096);
    let foreign = format!("http://{EXTERN}/x.png");
    assert_eq!(l.load(&foreign).await.unwrap().0.len(), 1_024);
    assert_eq!(fx.site.count(HOST, "/robots.txt"), 1);
    assert_eq!(fx.site.count(EXTERN, "/robots.txt"), 1);
    assert_eq!(fx.site.count(HOST, "/"), 0, "keine Seite");
    let requests = fx.site.requests();
    let own = requests
        .iter()
        .find(|r| r.path_and_query == "/img/a.png")
        .unwrap();
    assert_eq!(header(own, "user-agent"), Some("BildTest/1.0"));
    assert_eq!(header(own, "x-projekt"), Some("eigen"));
    assert!(header(own, "authorization").unwrap().starts_with("Basic "));
    for r in requests.iter().filter(|r| r.host == EXTERN) {
        assert_eq!(header(r, "user-agent"), Some("BildTest/1.0"));
        for name in ["authorization", "x-projekt", "cookie"] {
            assert_eq!(header(r, name), None, "{name}");
        }
    }
    drop(l);
    assert_eq!(std::fs::read(&path).unwrap(), before, "Datei unverändert");
}

/// Lader mit einer Formularsitzung (Login auf `HOST`) und stellbarer Uhr.
fn session_loader(
    fx: &FixtureCrawl,
    path: &Path,
    cookies: serde_json::Value,
    clock: Arc<ManualClock>,
) -> CrawlImageLoader {
    let mut cfg = with_site(&base_config(), &fx.site);
    cfg.ai.images.include_external = true;
    cfg.auth.form = vec![os_model::config::FormLogin {
        login_url: url("/anmelden"),
        profile: Some("mitglied".into()),
        ..Default::default()
    }];
    let secrets = MemorySecretStore::new();
    let session = serde_json::json!({ "finalUrl": url("/"), "cookies": cookies, "storage": [] });
    secrets.set("form-session/mitglied", &session.to_string());
    let plan = ImageFetchPlan::new(&cfg, &secrets, clock.clone()).unwrap();
    let internal = Arc::new(HttpFetcher::new(plan.internal.clone()).unwrap());
    let external = Arc::new(HttpFetcher::new(plan.external.clone()).unwrap());
    CrawlImageLoader::new(path, &cfg, plan, internal, external, clock).unwrap()
}

fn cookie(domain: &str, expires: Option<i64>) -> serde_json::Value {
    serde_json::json!({
        "name": "sitzung", "value": "w", "domain": domain, "path": "/",
        "secure": false, "httpOnly": true, "expires": expires,
    })
}

// spec: AI-026
// spec: CRAWL-120
// Abgelaufene Formularsitzung (frühestes Ablaufdatum, auch über eine Domain mit führendem Punkt) → `auth`, 0 Abrufe, keine
// robots.txt; fremde Hosts bleiben erreichbar. Läuft sie zwischen zwei Bildern ab, endet der Abruf ab dort. Cookies ohne
// Ablaufdatum gelten weiter.
#[tokio::test]
async fn an_expired_form_session_stops_loading_from_its_hosts() {
    let (fx, path) = crawl(base_config()).await;
    let image = url("/img/a.png");
    let clock = || Arc::new(ManualClock::new(SystemClock.now()));
    let now = SystemClock.now().unix_millis() / 1000;

    for cookies in [
        serde_json::json!([cookie(HOST, None), cookie(HOST, Some(now - 5))]),
        serde_json::json!([cookie(".ai.test", Some(now - 5))]),
    ] {
        let l = session_loader(&fx, &path, cookies, clock());
        assert_eq!(l.load(&image).await, Err(ImageLoadError::Auth));
        assert_eq!(fx.site.total_requests(), 0);
    }
    let gone = serde_json::json!([cookie(HOST, Some(now - 5))]);
    let l = session_loader(&fx, &path, gone, clock());
    assert!(l.load(&format!("http://{EXTERN}/x.png")).await.is_ok());

    let c = clock();
    let soon = serde_json::json!([cookie(HOST, Some(now + 600)), cookie(HOST, None)]);
    let l = session_loader(&fx, &path, soon, c.clone());
    assert!(l.load(&image).await.is_ok());
    c.advance(Duration::from_secs(601));
    fx.site.reset_request_log();
    assert_eq!(l.load(&image).await, Err(ImageLoadError::Auth));
    assert_eq!(fx.site.total_requests(), 0);

    let c = clock();
    let l = session_loader(
        &fx,
        &path,
        serde_json::json!([cookie(HOST, None)]),
        c.clone(),
    );
    c.advance(Duration::from_secs(86_400 * 400));
    assert!(l.load(&image).await.is_ok());
}

// spec: AI-026
// spec: CRAWL-120
// Nachtrag 23.12.2026, Punkt 12: Sperrt der Sitzungsschutz die Bildadresse selbst → `auth`, ein Weiterleitungsziel →
// `redirects`; in beiden Fällen kein Abruf der gesperrten Adresse.
#[tokio::test]
async fn the_session_guard_names_the_reason() {
    let (fx, path) = crawl(base_config()).await;
    let mut cfg = base_config();
    cfg.auth.session_guard = vec![".*/img/a\\.png".into()];
    cfg.auth.form = vec![os_model::config::FormLogin {
        login_url: url("/anmelden"),
        profile: Some("mitglied".into()),
        ..Default::default()
    }];
    let secrets = MemorySecretStore::new();
    let session = serde_json::json!({ "finalUrl": "", "cookies": [], "storage": [] });
    secrets.set("form-session/mitglied", &session.to_string());
    let l = loader(&fx, &path, &cfg, &secrets);
    let direct = l.load(&url("/img/a.png")).await;
    let redirected = l.load(&url("/weiter/ok")).await;
    assert_eq!(direct, Err(ImageLoadError::Auth));
    assert_eq!(redirected, Err(ImageLoadError::Redirects));
    assert_eq!(fx.site.count(HOST, "/img/a.png"), 0);
}

// spec: AI-026
// robots.txt sperrt → kein Abruf des Bildes, auch als Ziel einer Weiterleitung; Modus „ignorieren“ → geladen.
#[tokio::test]
async fn robots_txt_is_checked_for_every_target() {
    let (fx, path) = crawl(base_config()).await;
    let secrets = MemorySecretStore::new();
    let l = loader(&fx, &path, &base_config(), &secrets);
    for p in ["/gesperrt/b.png", "/weiter/gesperrt"] {
        assert_eq!(l.load(&url(p)).await, Err(ImageLoadError::Robots), "{p}");
    }
    assert_eq!(fx.site.count(HOST, "/gesperrt/b.png"), 0);
    let mut cfg = base_config();
    cfg.robots.mode = RobotsMode::Ignore;
    let l = loader(&fx, &path, &cfg, &secrets);
    assert!(l.load(&url("/gesperrt/b.png")).await.is_ok());
}

// spec: AI-026
// Weiterleitungen über der Grenze, HTTP-Fehler, Zeitlimit, 401; Weiterleitung auf einen fremden Host ohne die Option.
#[tokio::test]
async fn failures_have_the_detail_of_the_spec() {
    let (fx, path) = crawl(base_config()).await;
    let mut cfg = base_config();
    cfg.advanced.response_timeout_s = 1;
    cfg.limits.max_redirects = 3;
    let l = loader(&fx, &path, &cfg, &MemorySecretStore::new());
    for (p, detail) in [
        ("/weiter/schleife", "redirects"),
        ("/weiter/extern", "redirects"),
        ("/fehler/404.png", "http_404"),
        ("/fehler/503.png", "http_503"),
        ("/fehler/401.png", "auth"),
        ("/fehler/haengt.png", "timeout"),
    ] {
        let e = l.load(&url(p)).await.unwrap_err();
        assert_eq!(e.detail().as_deref(), Some(detail), "{p}");
    }
    assert_eq!(
        fx.site.count(HOST, "/weiter/schleife"),
        4,
        "3 Weiterleitungen"
    );
    assert_eq!(fx.site.count(EXTERN, "/x.png"), 0);
}

// spec: AI-026
// spec: AI-018
// Weiterleitung eines internen Bildes auf einen fremden Host nur mit Option und Einwilligung (`foreign_redirects`); fehlt
// eines, geht dort nichts ein, auch keine robots.txt.
#[tokio::test]
async fn redirects_to_foreign_hosts_need_the_option_and_the_consent() {
    let (fx, path) = crawl(base_config()).await;
    let from = url("/weiter/extern");
    for (option, consent) in [(false, false), (false, true), (true, false)] {
        let mut cfg = base_config();
        cfg.ai.images.include_external = option;
        let l = loader(&fx, &path, &cfg, &MemorySecretStore::new());
        assert_eq!(
            l.load_following(&from, consent).await,
            Err(ImageLoadError::Redirects),
            "{option} {consent}"
        );
        assert_eq!(l.load(&from).await, Err(ImageLoadError::Redirects));
    }
    let foreign = |r: &os_testsite::RequestRecord| r.host == EXTERN;
    assert_eq!(fx.site.requests().iter().filter(|r| foreign(r)).count(), 0);
    let mut cfg = base_config();
    cfg.ai.images.include_external = true;
    let l = loader(&fx, &path, &cfg, &MemorySecretStore::new());
    assert_eq!(l.load_following(&from, true).await.unwrap().0.len(), 1_024);
    assert_eq!(fx.site.count(EXTERN, "/robots.txt"), 1);
}

// spec: AI-026
// Fehlt das Kennwort des Crawls, wird der Host nicht abgerufen: `auth`, 0 Abrufe, auch keine robots.txt.
#[tokio::test]
async fn hosts_with_missing_credentials_are_not_contacted() {
    let (fx, path) = crawl(base_config()).await;
    let mut cfg = base_config();
    cfg.auth.basic = vec![BasicAuth {
        prefix: url("/intern/"),
        username: "tester".into(),
        secret_ref: "fehlt".into(),
    }];
    let l = loader(&fx, &path, &cfg, &MemorySecretStore::new());
    assert_eq!(l.load(&url("/img/a.png")).await, Err(ImageLoadError::Auth));
    assert_eq!(fx.site.total_requests(), 0);
}

// spec: AI-026
// 21 MiB: mit `Content-Length` kein Byte des Körpers, ohne Angabe Abbruch kurz nach 20 MiB.
#[tokio::test]
async fn oversized_images_stop_at_the_header_or_at_the_limit() {
    let (fx, path) = crawl(base_config()).await;
    let mut cfg = base_config();
    // Geprüft wird die Größe, nicht die Dauer: Auf langsamen Rechnern brauchen die 20 MiB in Stücken länger als die 20 s
    // der Voreinstellung, und der Abruf endete vorher mit `timeout`. Das Zeitlimit prüft
    // `failures_have_the_detail_of_the_spec`.
    cfg.advanced.response_timeout_s = 300;
    let l = loader(&fx, &path, &cfg, &MemorySecretStore::new());
    for p in ["/gross/angekuendigt.png", "/gross/stueckweise.png"] {
        assert_eq!(l.load(&url(p)).await, Err(ImageLoadError::TooLarge), "{p}");
    }
    let site_cfg = with_site(&cfg, &fx.site);
    let plan =
        ImageFetchPlan::new(&site_cfg, &MemorySecretStore::new(), Arc::new(SystemClock)).unwrap();
    let f = HttpFetcher::new(plan.internal.clone())
        .unwrap()
        .refusing_declared_oversize();
    const LIMIT: u64 = 20 * 1024 * 1024;
    for (p, max) in [
        ("/gross/angekuendigt.png", 0),
        ("/gross/stueckweise.png", LIMIT + 64 * 1024),
    ] {
        let result = f
            .fetch(FetchRequest {
                attempt: 0,
                body_limit: Default::default(),
                url: url(p).parse().unwrap(),
                purpose: FetchPurpose::Resource,
                cookies: None,
                max_body_bytes: LIMIT,
            })
            .await;
        let FetchOutcome::Response(r) = result.outcome else {
            panic!("{p}")
        };
        assert!(
            r.truncated && r.transferred_bytes <= max,
            "{p}: {}",
            r.transferred_bytes
        );
    }
}

// spec: AI-026
// spec: OUT-275
// Crawl mit `private_targets = block`: ohne geschützte Abrufer kein Lader; geschützt gehen weder die Auflösung auf eine
// private Adresse noch die Weiterleitung dorthin hinaus.
#[tokio::test]
async fn protected_crawls_never_connect_to_private_targets() {
    let (fx, path) = crawl(base_config()).await;
    os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite)
        .unwrap()
        .set_meta("private_targets", "block")
        .unwrap();
    let mut cfg = base_config();
    cfg.ai.images.include_external = true;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let secrets = MemorySecretStore::new();

    let plan = ImageFetchPlan::new(&cfg, &secrets, clock.clone()).unwrap();
    let plain: Arc<dyn Fetch> = Arc::new(HttpFetcher::new(plan.internal.clone()).unwrap());
    let refused = CrawlImageLoader::new(&path, &cfg, plan, plain.clone(), plain, clock.clone());
    assert!(matches!(
        refused,
        Err(os_engine::EngineError::PrivateTargetsRequired)
    ));

    let build = |cfg: &CrawlConfig, net: &TestNetwork| {
        let plan = ImageFetchPlan::new(cfg, &secrets, clock.clone()).unwrap();
        let guarded = |c: &os_fetch::FetchConfig| -> Arc<dyn Fetch> {
            Arc::new(
                ProtectedFetcher::with_test_network(
                    HttpFetcher::new(c.clone()).unwrap(),
                    GuardRule::new(PrivateTargets::Block),
                    net.clone(),
                )
                .unwrap(),
            )
        };
        let (i, e) = (guarded(&plan.internal), guarded(&plan.external));
        CrawlImageLoader::new(&path, cfg, plan, i, e, clock.clone()).unwrap()
    };
    let net = TestNetwork::new();
    net.answer(HOST, ["10.0.0.5".parse::<IpAddr>().unwrap()]);
    let l = build(&cfg, &net);
    assert_eq!(
        l.load(&url("/img/a.png")).await,
        Err(ImageLoadError::PrivateTarget)
    );
    assert_eq!(net.connection_attempts(), 0);

    let net = TestNetwork::new();
    net.treat_as_public(fx.site.addr().ip());
    let l = build(&with_site(&cfg, &fx.site), &net);
    assert_eq!(
        l.load_following(&url("/weiter/privat"), true).await,
        Err(ImageLoadError::PrivateTarget)
    );
    assert_eq!(fx.site.count(HOST, "/weiter/privat"), 1);
}

/// Abrufer im Speicher: jeder Abruf dauert `delay`, Beginn und Gleichzeitigkeit werden mitgeschrieben.
struct Stub {
    delay: Duration,
    start: tokio::time::Instant,
    log: Mutex<Vec<(Duration, String)>>,
    active: AtomicUsize,
    most: AtomicUsize,
    aborted: Arc<AtomicUsize>,
}

struct Running<'a>(&'a Stub, bool);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
        if !self.1 {
            self.0.aborted.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl Fetch for Stub {
    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            self.log
                .lock()
                .unwrap()
                .push((self.start.elapsed(), req.url.path().to_string()));
            let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            let mut running = Running(self, false);
            tokio::time::sleep(self.delay).await;
            running.1 = true;
            FetchResult {
                url: req.url,
                started_at: os_model::Timestamp::now_utc(),
                outcome: FetchOutcome::NoResponse {
                    reason: os_model::NoResponseReason::DnsLookupFailed,
                    detail: String::new(),
                    elapsed_ms: 0,
                },
            }
        })
    }
}

fn stub(delay: Duration) -> Arc<Stub> {
    Arc::new(Stub {
        delay,
        start: tokio::time::Instant::now(),
        log: Mutex::default(),
        active: AtomicUsize::new(0),
        most: AtomicUsize::new(0),
        aborted: Arc::default(),
    })
}

fn stub_loader(path: &Path, cfg: &CrawlConfig, stub: &Arc<Stub>) -> CrawlImageLoader {
    let clock: Arc<dyn Clock> = TokioClock::new();
    let plan = ImageFetchPlan::new(cfg, &MemorySecretStore::new(), clock.clone()).unwrap();
    CrawlImageLoader::new(path, cfg, plan, stub.clone(), stub.clone(), clock).unwrap()
}

// spec: AI-026
// Tempo in simulierter Zeit: 2 URLs je Sekunde, 6 Bilder eines Hosts → in keinem 1-s-Fenster mehr als 2 Abrufe; ohne
// Grenze nie mehr als 2 gleichzeitige Abrufe je Host.
#[test]
fn pace_and_parallel_loads_per_host_are_limited() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (fx, path) = rt.block_on(crawl(base_config()));
    let sim = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap();
    let urls: Vec<String> = (0..6).map(|i| url(&format!("/img/{i}.png"))).collect();
    sim.block_on(async {
        let mut cfg = base_config();
        cfg.robots.mode = RobotsMode::Ignore;
        cfg.speed.max_urls_per_sec = Some(2.0);
        let s = stub(Duration::from_millis(1_200));
        let l = stub_loader(&path, &cfg, &s);
        futures_util::future::join_all(urls.iter().map(|u| l.load(u))).await;
        let log = s.log.lock().unwrap().clone();
        assert_eq!(log.len(), 6, "{log:?}");
        for (i, (at, _)) in log.iter().enumerate() {
            let window = log[i..]
                .iter()
                .filter(|(t, _)| *t < *at + Duration::from_secs(1))
                .count();
            assert!(window <= 2, "{log:?}");
        }
        assert!(s.most.load(Ordering::SeqCst) <= 2);

        let s = stub(Duration::from_millis(300));
        cfg.speed.max_urls_per_sec = None;
        let l = stub_loader(&path, &cfg, &s);
        futures_util::future::join_all(urls.iter().map(|u| l.load(u))).await;
        assert_eq!(s.most.load(Ordering::SeqCst), 2, "genutzt und eingehalten");
    });
    drop(fx);
}

// spec: AI-026
// Verwerfen der Zukunft beendet den laufenden Abruf und jede Wartezeit (Wiederholung, Tempo) sofort.
#[test]
fn dropping_a_load_ends_the_fetch_and_every_wait() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (fx, path) = rt.block_on(crawl(base_config()));
    let sim = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap();
    sim.block_on(async {
        let mut cfg = base_config();
        cfg.robots.mode = RobotsMode::Ignore;
        let s = stub(Duration::from_secs(3_600));
        let l = stub_loader(&path, &cfg, &s);
        let address = url("/img/a.png");
        let cut = tokio::time::timeout(Duration::from_secs(5), l.load(&address)).await;
        assert!(cut.is_err());
        assert_eq!(s.aborted.load(Ordering::SeqCst), 1);
        assert_eq!(s.active.load(Ordering::SeqCst), 0);
        // Der freie Platz je Host ist wieder da: Ein weiterer Abruf beginnt sofort.
        let again = tokio::time::timeout(Duration::from_secs(1), l.load(&address)).await;
        assert!(again.is_err());
        assert_eq!(s.log.lock().unwrap().len(), 2);
    });
    drop(fx);
}

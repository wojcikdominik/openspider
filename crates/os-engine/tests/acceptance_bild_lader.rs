//! Unabhängige Abnahme von AI-026 am Lader der Engine (`os_engine::ai_images`): Tempo und Gleichzeitigkeit in simulierter
//! Zeit, robots.txt einmal je Ursprung, Formularsitzung des Crawls und die Pflicht zum Zielschutz.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

#[path = "../../os-app/tests/acceptance_bild_support/server.rs"]
mod server;

use std::collections::BTreeMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_engine::ai_images::{CrawlImageLoader, ImageFetchPlan};
use os_fetch::secrets::MemorySecretStore;
use os_fetch::{Fetch, FetchOutcome, FetchRequest, FetchResult, HttpFetcher, HttpResponse};
use os_model::ai::hook::{ImageLoadError, ImageLoader};
use os_model::config::FormLogin;
use os_model::time::{IdSource, SeededIds};
use os_model::{Clock, CrawlConfig, SystemClock, Timestamp};
use os_render::login::{CapturedSession, LoginCookie};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use server::{Antwort, Bildserver};

/// Crawl-Datei mit den internen Adressen `intern`.
fn crawl(dir: &tempfile::TempDir, cfg: &CrawlConfig, intern: &[&str]) -> PathBuf {
    let jetzt = Timestamp::from_db("2026-12-23T10:00:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: SeededIds::new(2612).new_crawl_id(jetzt),
        mode: os_model::CrawlMode::Spider,
        start_url: Some("http://ai.test/".into()),
        list_source: None,
        project: "Abnahme".into(),
        name: "Abnahme".into(),
        config: cfg.clone(),
        created_at: jetzt,
    };
    let datei = dir.path().join("bild.ospider");
    let f = CrawlFile::create(&datei, &init, StorageProfile::Balanced).unwrap();
    for (i, u) in intern.iter().enumerate() {
        let url = url::Url::parse(u).unwrap();
        f.conn()
            .execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length) \
                 VALUES(?1,?2,?2,?3,1,'Done','Seed',0,?4)",
                (
                    i as i64 + 1,
                    u,
                    url.origin().ascii_serialization(),
                    u.len() as i64,
                ),
            )
            .unwrap();
    }
    datei
}

// ---------------------------------------------------------------------------------------------------------------
// Simulierte Zeit

/// Uhr auf der simulierten tokio-Zeit.
struct Uhr(tokio::time::Instant);

impl Clock for Uhr {
    fn now(&self) -> Timestamp {
        Timestamp::from_db("2026-12-23T10:00:00.000Z")
            .unwrap()
            .plus(self.0.elapsed())
    }
    fn monotonic(&self) -> Duration {
        self.0.elapsed()
    }
}

#[derive(Debug, Clone)]
struct Ruf {
    host: String,
    pfad: String,
    von: Duration,
    bis: Duration,
}

/// Abrufer ohne Netz: jede Antwort dauert `dauer` simulierte Zeit.
struct Netz {
    start: tokio::time::Instant,
    dauer: Duration,
    rufe: Mutex<Vec<Ruf>>,
}

impl Netz {
    fn neu(start: tokio::time::Instant, dauer: Duration) -> Arc<Self> {
        Arc::new(Self {
            start,
            dauer,
            rufe: Mutex::default(),
        })
    }
    fn rufe(&self) -> Vec<Ruf> {
        self.rufe.lock().unwrap().clone()
    }
    fn bilder(&self) -> Vec<Ruf> {
        let mut r = self.rufe();
        r.retain(|r| r.pfad != "/robots.txt");
        r
    }
}

fn hoechstens_zugleich(rufe: &[Ruf]) -> usize {
    rufe.iter()
        .map(|a| {
            rufe.iter()
                .filter(|b| b.von <= a.von && a.von < b.bis)
                .count()
        })
        .max()
        .unwrap_or(0)
}

impl Fetch for Netz {
    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            let von = self.start.elapsed();
            tokio::time::sleep(self.dauer).await;
            let robots = req.url.path() == "/robots.txt";
            self.rufe.lock().unwrap().push(Ruf {
                host: req.url.host_str().unwrap_or_default().into(),
                pfad: req.url.path().into(),
                von,
                bis: self.start.elapsed(),
            });
            let body: &'static [u8] = if robots {
                b"User-agent: *\nDisallow: /nie/\n"
            } else {
                b"\x89PNG\r\n\x1a\n"
            };
            FetchResult {
                url: req.url,
                started_at: Timestamp::from_db("2026-12-23T10:00:00.000Z").unwrap(),
                outcome: FetchOutcome::Response(HttpResponse {
                    request_headers: Vec::new(),
                    set_cookies: Vec::new(),
                    content_length: Some(body.len() as u64),
                    untruncated_bytes: Some(body.len() as u64),
                    synthetic: None,
                    attempts: 1,
                    status: 200,
                    reason_phrase: None,
                    status_text: "OK".into(),
                    http_version: "HTTP/1.1".into(),
                    headers: Vec::new(),
                    body: body.into(),
                    size_bytes: body.len() as u64,
                    transferred_bytes: body.len() as u64,
                    response_time_ms: self.dauer.as_millis() as u32,
                    truncated: false,
                    decode_error: None,
                    md5_hex: String::new(),
                }),
            }
        })
    }
}

/// Lädt alle Adressen gleichzeitig über einen Lader mit simuliertem Netz.
async fn lade_alle(cfg: &CrawlConfig, adressen: &[String], dauer: Duration) -> Arc<Netz> {
    let start = tokio::time::Instant::now();
    let uhr: Arc<dyn Clock> = Arc::new(Uhr(start));
    let dir = tempfile::tempdir().unwrap();
    let intern: Vec<&str> = adressen.iter().map(String::as_str).collect();
    let datei = crawl(&dir, cfg, &intern);
    let netz = Netz::neu(start, dauer);
    let plan = ImageFetchPlan::new(cfg, &MemorySecretStore::new(), uhr.clone()).unwrap();
    let lader = CrawlImageLoader::new(&datei, cfg, plan, netz.clone(), netz.clone(), uhr).unwrap();
    let r = futures_util::future::join_all(adressen.iter().map(|a| lader.load(a))).await;
    assert!(r.iter().all(Result::is_ok), "{r:?}");
    netz
}

fn adressen(hosts: usize, je_host: usize) -> Vec<String> {
    (0..hosts)
        .flat_map(|h| (0..je_host).map(move |b| format!("http://h{h}.test/{b}.png")))
        .collect()
}

// spec: AI-026
// „Tempo: Crawl-Grenze 2 URLs je Sekunde, 6 Bilder auf einem Host → in keinem 1-s-Fenster mehr als 2 Abrufe, nie mehr als
// 2 gleichzeitig (…, simulierte Uhr).“ Die Grenze zählt die robots.txt mit.
#[tokio::test(start_paused = true)]
async fn urls_je_sekunde_des_crawls_gilt_fuer_bilder() {
    let mut cfg = CrawlConfig::default();
    cfg.speed.threads = 10;
    cfg.speed.max_urls_per_sec = Some(2.0);
    let netz = lade_alle(&cfg, &adressen(1, 6), Duration::from_millis(1_700)).await;
    let mut von: Vec<Duration> = netz.rufe().iter().map(|r| r.von).collect();
    von.sort();
    assert_eq!(von.len(), 7, "6 Bilder und robots.txt");
    for a in &von {
        let n = von
            .iter()
            .filter(|b| *b >= a && **b < *a + Duration::from_secs(1))
            .count();
        assert!(n <= 2, "{n} Abrufe ab {a:?}: {von:?}");
    }
    assert!(
        hoechstens_zugleich(&netz.bilder()) <= 2,
        "{:?}",
        netz.rufe()
    );
}

// spec: AI-026
// „die Grenzen für parallele Verbindungen … des Crawls, dazu höchstens zwei gleichzeitige Bildabrufe je Host“;
// „höchstens vier Bilder zugleich“; robots.txt „je Ursprung einmal pro KI-Lauf“.
#[tokio::test(start_paused = true)]
async fn gleichzeitige_abrufe_je_host_und_insgesamt() {
    let auto = |c: &mut CrawlConfig| c.speed.auto = true;
    let zehn = |c: &mut CrawlConfig| c.speed.threads = 10;
    let einer = |c: &mut CrawlConfig| c.speed.threads = 1;
    let je_host = |c: &mut CrawlConfig| {
        c.speed.threads = 10;
        c.speed.max_per_host = Some(1);
    };
    type Anpassen<'a> = &'a dyn Fn(&mut CrawlConfig);
    let faelle: [(&str, Anpassen<'_>, usize, usize); 4] = [
        ("10 Threads", &zehn, 2, 4),
        ("automatisch", &auto, 2, 4),
        ("1 Thread", &einer, 1, 1),
        ("1 Verbindung je Host", &je_host, 1, 4),
    ];
    for (name, anpassen, max_host, max_alle) in faelle {
        let mut cfg = CrawlConfig::default();
        anpassen(&mut cfg);
        for (hosts, bilder) in [(1, 24), (6, 3)] {
            let netz = lade_alle(&cfg, &adressen(hosts, bilder), Duration::from_millis(300)).await;
            let alle = netz.bilder();
            assert_eq!(alle.len(), hosts * bilder, "{name}: jedes Bild einmal");
            assert!(
                hoechstens_zugleich(&alle) <= max_alle,
                "{name}, {hosts} Hosts: {}",
                hoechstens_zugleich(&alle)
            );
            let mut robots = BTreeMap::<String, usize>::new();
            for r in netz.rufe().iter().filter(|r| r.pfad == "/robots.txt") {
                *robots.entry(r.host.clone()).or_default() += 1;
            }
            for h in 0..hosts {
                let host = format!("h{h}.test");
                let eigene: Vec<Ruf> = alle.iter().filter(|r| r.host == host).cloned().collect();
                let n = hoechstens_zugleich(&eigene);
                assert!(n <= max_host, "{name}: {n} gleichzeitig auf {host}");
                assert_eq!(robots.get(&host), Some(&1), "{name}: robots.txt {host}");
            }
        }
    }
}

// spec: AI-026
// spec: OUT-275
// „Für einen Crawl mit private_targets = block lädt jede Oberfläche geschützt“: Ein Abrufer ohne Zielschutz wird
// abgelehnt, bevor etwas geladen wird.
#[tokio::test(start_paused = true)]
async fn geschuetzter_crawl_verlangt_geschuetzte_abrufer() {
    let cfg = CrawlConfig::default();
    let dir = tempfile::tempdir().unwrap();
    let datei = crawl(&dir, &cfg, &["http://ai.test/a.png"]);
    CrawlFile::open(&datei, OpenMode::ReadWrite)
        .unwrap()
        .set_meta("private_targets", "block")
        .unwrap();
    let uhr: Arc<dyn Clock> = Arc::new(SystemClock);
    let netz = Netz::neu(tokio::time::Instant::now(), Duration::ZERO);
    let plan = ImageFetchPlan::new(&cfg, &MemorySecretStore::new(), uhr.clone()).unwrap();
    let r = CrawlImageLoader::new(&datei, &cfg, plan, netz.clone(), netz.clone(), uhr);
    assert!(r.is_err(), "Lader ohne Zielschutz angenommen");
    assert_eq!(netz.rufe().len(), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Formularsitzung

fn cookie(name: &str, domain: &str, ablauf: Option<i64>) -> LoginCookie {
    LoginCookie {
        name: name.into(),
        value: "wert-026".into(),
        domain: domain.into(),
        path: "/".into(),
        secure: false,
        http_only: true,
        expires: ablauf,
    }
}

/// Bildserver mit `ai.test` (intern) und `cdn-extern.test`; Lader mit echtem HTTP und der Sitzung `sitzung`.
fn mit_sitzung(sitzung: Option<Vec<LoginCookie>>) -> (Bildserver, CrawlImageLoader) {
    let s = Bildserver::start();
    s.setze("ai.test", "/robots.txt", Antwort::text(""));
    s.setze("cdn-extern.test", "/robots.txt", Antwort::text(""));
    for (h, p) in [
        ("ai.test", "/mitglied.png"),
        ("ai.test", "/abmelden.png"),
        ("cdn-extern.test", "/e.png"),
    ] {
        s.setze(h, p, Antwort::png(vec![1, 2, 3]));
    }
    let mut cfg = CrawlConfig::default();
    cfg.network.resolve = vec![format!("*.test=127.0.0.1:{}", s.port)];
    cfg.ai.images.include_external = true;
    cfg.auth.form = vec![FormLogin {
        login_url: "http://ai.test/anmelden".into(),
        profile: Some("mitglied".into()),
        ..FormLogin::default()
    }];
    cfg.auth.session_guard = vec![".*abmelden.*".into()];
    let geheimnisse = MemorySecretStore::new();
    if let Some(cookies) = sitzung {
        let c = CapturedSession {
            final_url: "http://ai.test/konto".into(),
            cookies,
            storage: Vec::new(),
        };
        geheimnisse.set("form-session/mitglied", &serde_json::to_string(&c).unwrap());
    }
    let uhr: Arc<dyn Clock> = Arc::new(SystemClock);
    let dir = tempfile::tempdir().unwrap();
    let datei = crawl(&dir, &cfg, &["http://ai.test/mitglied.png"]);
    let plan = ImageFetchPlan::new(&cfg, &geheimnisse, uhr.clone()).unwrap();
    let innen = Arc::new(HttpFetcher::new(plan.internal.clone()).unwrap());
    let aussen = Arc::new(HttpFetcher::new(plan.external.clone()).unwrap());
    let lader = CrawlImageLoader::new(&datei, &cfg, plan, innen, aussen, uhr).unwrap();
    (s, lader)
}

// spec: AI-026
// „Anmeldung: … Sitzung des Crawls nach dessen Host-Regeln (CRAWL-117 bis 121), nie an fremde Hosts“; dazu gehört der
// Sitzungsschutz (CRAWL-120): Eine Adresse, die die Sitzung beendet, wird nicht abgerufen.
#[tokio::test]
async fn sitzung_des_crawls_geht_nur_an_eigene_hosts() {
    let (s, lader) = mit_sitzung(Some(vec![
        cookie("sitzung", "ai.test", None),
        cookie("fremd", "cdn-extern.test", None),
    ]));
    assert!(lader.load("http://ai.test/mitglied.png").await.is_ok());
    assert!(lader.load("http://cdn-extern.test/e.png").await.is_ok());
    assert!(lader.load("http://ai.test/abmelden.png").await.is_err());
    let a = &s.abrufe_von("ai.test", "/mitglied.png")[0];
    assert_eq!(a.kopfzeile("cookie"), Some("sitzung=wert-026"));
    let e = &s.abrufe_von("cdn-extern.test", "/e.png")[0];
    assert_eq!(e.kopfzeile("cookie"), None);
    assert_eq!(s.zahl("ai.test", "/abmelden.png"), 0);
}

// spec: AI-026
// „Ist die Anmeldung des Crawls nicht mehr verfügbar, werden Bilder der betroffenen Hosts nicht abgerufen.“
#[tokio::test]
async fn ohne_gespeicherte_sitzung_wird_der_host_nicht_abgerufen() {
    let (s, lader) = mit_sitzung(None);
    assert_eq!(
        lader.load("http://ai.test/mitglied.png").await,
        Err(ImageLoadError::Auth)
    );
    assert_eq!(s.zahl_host("ai.test"), 0);
}

// spec: AI-026
// spec: CRAWL-120
// Dieselbe Regel für eine abgelaufene Sitzung („Abgelaufen“, sobald das früheste Ablaufdatum der übernommenen Cookies
// überschritten ist, CRAWL-120): Sie ist nicht mehr verfügbar; ein Abruf ohne ihre Cookies liefe anonym
// gegen den geschützten Bereich.
#[tokio::test]
async fn mit_abgelaufener_sitzung_wird_der_host_nicht_abgerufen() {
    let (s, lader) = mit_sitzung(Some(vec![cookie("sitzung", "ai.test", Some(1_000_000))]));
    let r = lader.load("http://ai.test/mitglied.png").await;
    assert_eq!(
        (r, s.ohne_robots()),
        (Err(ImageLoadError::Auth), Vec::<String>::new())
    );
}

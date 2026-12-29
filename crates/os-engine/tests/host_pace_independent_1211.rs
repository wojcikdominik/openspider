// acceptance: independent
//! Unabhängige Abnahme zum Nachtrag 11.12.2026 zu CRAWL-146 „Anzeige der Drosselung“ (Kern, simulierte Uhr).
//!
//! Erwartungen allein aus `docs/spec/01-crawl.md`:
//! - CRAWL-146: 429/503 mit `Retry-After` → Host pausiert mindestens so lange; ohne `Retry-After` verdoppelt sich der
//!   Mindestabstand (Start 1 s, höchstens 60 s), nach 20 erfolgreichen Antworten halbiert er sich bis 0.
//! - CRAWL-097: nach einem 429 gilt für den Host 60 s lang die Drosselung („Gedrosselt“), `Retry-After` wird beachtet.
//! - Nachtrag 11.12.2026: Der Kern meldet Beginn und Ende je Host als Notice im Tick (`crawl-throttled`,
//!   `crawl-throttle-cleared`, Argument `host`). „Ende“ heißt: Mindestabstand 0 und keine laufende Pause oder
//!   60-s-Drosselung mehr.
//!
//! Testfixture nach Spec: lokale Host-Antworten mit simulierter Uhr (tokio `start_paused`, Zeit nur per `advance`).
//! Ein „Tick“ ist hier, was der Fortschritts-Tick des Kerns tut: `report_throttle_changes` und dann die vorgemerkten
//! Meldungen abholen.
use os_engine::host_pace::{HostPacer, NetworkNotice};
use os_fetch::{FetchOutcome, FetchResult, HttpResponse};
use os_model::{Clock, CrawlConfig, Timestamp};
use std::time::Duration;
use url::Url;

struct SimClock(tokio::time::Instant);
impl Clock for SimClock {
    fn now(&self) -> Timestamp {
        Timestamp::UNIX_EPOCH.plus(self.monotonic())
    }
    fn monotonic(&self) -> Duration {
        self.0.elapsed()
    }
}

/// Lokale Host-Antwort (Fixture): Statuscode und optional `Retry-After`.
fn answer(url: &Url, status: u16, retry_after: Option<&str>) -> FetchResult {
    FetchResult {
        url: url.clone(),
        started_at: Timestamp::UNIX_EPOCH,
        outcome: FetchOutcome::Response(HttpResponse {
            status,
            request_headers: vec![],
            set_cookies: vec![],
            content_length: None,
            untruncated_bytes: None,
            synthetic: None,
            attempts: 1,
            reason_phrase: None,
            status_text: String::new(),
            http_version: "HTTP/1.1".into(),
            headers: retry_after
                .map(|v| vec![("retry-after".into(), v.into())])
                .unwrap_or_default(),
            body: Default::default(),
            size_bytes: 0,
            transferred_bytes: 0,
            response_time_ms: 5,
            truncated: false,
            decode_error: None,
            md5_hex: String::new(),
        }),
    }
}

struct Fixture {
    pacer: HostPacer,
    clock: SimClock,
    cfg: CrawlConfig,
}

impl Fixture {
    fn new() -> Self {
        Self::with(CrawlConfig::default())
    }
    fn with(cfg: CrawlConfig) -> Self {
        Fixture {
            pacer: HostPacer::new(None),
            clock: SimClock(tokio::time::Instant::now()),
            cfg,
        }
    }
    fn respond(&self, url: &Url, status: u16, retry_after: Option<&str>) {
        self.pacer.on_result(
            url,
            &answer(url, status, retry_after),
            &self.cfg,
            &self.clock,
        );
    }
    fn successes(&self, url: &Url, n: usize) {
        for _ in 0..n {
            self.respond(url, 200, None);
        }
    }
    /// Ein Fortschritts-Tick: Zustandswechsel auswerten und die Meldungen für die Oberfläche abholen.
    fn tick(&self) -> Vec<NetworkNotice> {
        self.pacer.report_throttle_changes(&self.clock);
        std::mem::take(&mut *self.pacer.notices().lock().unwrap())
    }
    async fn advance(&self, d: Duration) {
        tokio::time::advance(d).await;
    }
}

fn url(s: &str) -> Url {
    s.parse().unwrap()
}
fn begin(host: &str) -> NetworkNotice {
    NetworkNotice::Throttled { host: host.into() }
}
fn end(host: &str) -> NetworkNotice {
    NetworkNotice::ThrottleCleared { host: host.into() }
}
fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

// spec: CRAWL-146
// spec: CRAWL-097
#[tokio::test(start_paused = true)]
async fn ein_429_ohne_retry_after_meldet_den_beginn_einmal_mit_host() {
    let f = Fixture::new();
    let u = url("https://slow.test/a");
    assert_eq!(f.tick(), vec![], "vor der Drosselung keine Meldung");
    f.respond(&u, 429, None);
    assert_eq!(f.tick(), vec![begin("slow.test")]);
    // Solange die Drosselung anhält, kein weiterer Beginn und kein Ende.
    f.advance(secs(1)).await;
    assert_eq!(f.tick(), vec![]);
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn derselbe_host_zweimal_gedrosselt_meldet_den_beginn_nur_einmal() {
    let f = Fixture::new();
    let u = url("https://slow.test/a");
    f.respond(&u, 429, None);
    f.respond(&u, 429, None);
    assert_eq!(f.tick(), vec![begin("slow.test")]);
    f.respond(&url("https://slow.test/b"), 429, None);
    f.advance(secs(5)).await;
    f.respond(&u, 429, Some("3"));
    assert_eq!(
        f.tick(),
        vec![],
        "weitere Überlastantworten desselben Hosts: kein zweiter Beginn"
    );
}

// spec: CRAWL-146
// spec: CRAWL-097
#[tokio::test(start_paused = true)]
async fn ende_erst_wenn_mindestabstand_null_und_60_s_drosselung_vorbei() {
    let f = Fixture::new();
    let u = url("https://slow.test/a");
    f.respond(&u, 429, None);
    assert_eq!(f.tick(), vec![begin("slow.test")]);
    // 20 Erfolge: Mindestabstand 1 s → 0; die 60-s-Drosselung nach CRAWL-097 läuft aber noch.
    f.successes(&u, 20);
    assert_eq!(
        f.tick(),
        vec![],
        "Mindestabstand 0, aber die 60-s-Drosselung läuft noch"
    );
    f.advance(secs(59)).await;
    assert_eq!(f.tick(), vec![], "nach 59 s läuft die 60-s-Drosselung noch");
    f.advance(secs(2)).await;
    assert_eq!(
        f.tick(),
        vec![end("slow.test")],
        "nach 61 s ist der Host nicht mehr gedrosselt"
    );
    f.advance(secs(10)).await;
    assert_eq!(f.tick(), vec![], "das Ende wird genau einmal gemeldet");
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn kein_ende_solange_ein_mindestabstand_gilt() {
    let f = Fixture::new();
    let u = url("https://slow.test/a");
    // Zwei 429 ohne Retry-After: Mindestabstand 1 s → 2 s.
    f.respond(&u, 429, None);
    f.respond(&u, 429, None);
    assert_eq!(f.tick(), vec![begin("slow.test")]);
    // Die 60-s-Drosselung ist vorbei, der Mindestabstand (2 s) gilt weiter.
    f.advance(secs(61)).await;
    assert_eq!(f.tick(), vec![], "Mindestabstand 2 s: noch gedrosselt");
    f.successes(&u, 20);
    assert_eq!(
        f.tick(),
        vec![],
        "nach 20 Erfolgen Mindestabstand 1 s: noch gedrosselt"
    );
    f.successes(&u, 19);
    assert_eq!(
        f.tick(),
        vec![],
        "19 weitere Erfolge: Mindestabstand weiterhin 1 s"
    );
    f.successes(&u, 1);
    assert_eq!(
        f.tick(),
        vec![end("slow.test")],
        "40. Erfolg: Mindestabstand 0, keine Pause → Ende"
    );
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn retry_after_bei_503_pause_endet_mit_ablauf_der_wartezeit() {
    let f = Fixture::new();
    let u = url("https://busy.test/a");
    f.respond(&u, 503, Some("30"));
    assert_eq!(f.tick(), vec![begin("busy.test")]);
    f.advance(secs(29)).await;
    assert_eq!(f.tick(), vec![], "die Pause nach Retry-After läuft noch");
    f.advance(secs(2)).await;
    assert_eq!(
        f.tick(),
        vec![end("busy.test")],
        "Pause vorbei, kein Mindestabstand (Retry-After verdoppelt nicht), keine 60-s-Drosselung (kein 429)"
    );
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn retry_after_wird_auf_300_s_gekappt_und_die_pause_endet_danach() {
    let f = Fixture::new();
    let u = url("https://busy.test/a");
    f.respond(&u, 503, Some("999"));
    assert_eq!(f.tick(), vec![begin("busy.test")]);
    f.advance(secs(299)).await;
    assert_eq!(f.tick(), vec![]);
    f.advance(secs(2)).await;
    assert_eq!(f.tick(), vec![end("busy.test")]);
}

// spec: CRAWL-146
// spec: CRAWL-097
#[tokio::test(start_paused = true)]
async fn ein_429_mit_retry_after_endet_erst_nach_der_60_s_drosselung() {
    let f = Fixture::new();
    let u = url("https://slow.test/a");
    f.respond(&u, 429, Some("10"));
    assert_eq!(f.tick(), vec![begin("slow.test")]);
    f.advance(secs(11)).await;
    assert_eq!(
        f.tick(),
        vec![],
        "Pause nach Retry-After vorbei, 60-s-Drosselung läuft noch"
    );
    f.advance(secs(50)).await;
    assert_eq!(f.tick(), vec![end("slow.test")]);
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn haeufung_von_503_ohne_retry_after_meldet_beginn_einmal_und_ende_bei_abstand_null() {
    let f = Fixture::new();
    let u = url("https://busy.test/a");
    f.respond(&u, 503, None);
    f.respond(&u, 503, None);
    assert_eq!(
        f.tick(),
        vec![begin("busy.test")],
        "503 ohne Retry-After verdoppelt den Mindestabstand"
    );
    f.successes(&u, 19);
    assert_eq!(
        f.tick(),
        vec![],
        "vor 20 Erfolgen kann der Abstand nicht 0 sein"
    );
    // Spätestens nach 2 × 20 Erfolgen ist der Mindestabstand 0; ohne 429 gibt es keine 60-s-Drosselung.
    let mut seen = Vec::new();
    for _ in 0..41 {
        f.successes(&u, 1);
        seen.extend(f.tick());
    }
    assert_eq!(seen, vec![end("busy.test")]);
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn zwei_hosts_beginn_und_ende_werden_je_host_gemeldet() {
    let f = Fixture::new();
    let a = url("https://alpha.test/");
    let b = url("https://beta.test/");
    f.respond(&a, 429, None);
    f.successes(&a, 20);
    let first = f.tick();
    assert_eq!(first, vec![begin("alpha.test")]);
    f.advance(secs(30)).await;
    f.respond(&b, 429, None);
    f.successes(&b, 20);
    assert_eq!(f.tick(), vec![begin("beta.test")]);
    // t = 61 s: alpha ist frei, beta noch in seiner 60-s-Drosselung (bis t = 90 s).
    f.advance(secs(31)).await;
    assert_eq!(f.tick(), vec![end("alpha.test")]);
    f.advance(secs(20)).await;
    assert_eq!(f.tick(), vec![], "beta bleibt gedrosselt");
    f.advance(secs(10)).await;
    assert_eq!(f.tick(), vec![end("beta.test")]);
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn zwei_hosts_gleichzeitig_gedrosselt_melden_zwei_beginne() {
    let f = Fixture::new();
    f.respond(&url("https://alpha.test/"), 429, None);
    f.respond(&url("https://beta.test/x"), 503, Some("5"));
    let mut notices = f.tick();
    notices.sort_by_key(|n| format!("{n:?}"));
    assert_eq!(notices, vec![begin("alpha.test"), begin("beta.test")]);
    // beta: Pause 5 s, kein Abstand → Ende nach 5 s; alpha bleibt (Abstand 1 s, 60-s-Drosselung).
    f.advance(secs(6)).await;
    assert_eq!(f.tick(), vec![end("beta.test")]);
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn ende_und_erneuter_beginn_werden_wieder_gemeldet() {
    let f = Fixture::new();
    let u = url("https://slow.test/a");
    f.respond(&u, 503, Some("2"));
    assert_eq!(f.tick(), vec![begin("slow.test")]);
    f.advance(secs(3)).await;
    assert_eq!(f.tick(), vec![end("slow.test")]);
    f.respond(&u, 503, Some("2"));
    assert_eq!(
        f.tick(),
        vec![begin("slow.test")],
        "erneute Drosselung nach dem Ende"
    );
    f.advance(secs(3)).await;
    assert_eq!(f.tick(), vec![end("slow.test")]);
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn nie_gedrosselter_host_erzeugt_weder_beginn_noch_ende() {
    let f = Fixture::new();
    let quiet = url("https://quiet.test/");
    let slow = url("https://slow.test/");
    for status in [200, 301, 404, 500, 200] {
        f.respond(&quiet, status, None);
    }
    f.successes(&quiet, 25);
    assert_eq!(f.tick(), vec![]);
    f.respond(&slow, 503, Some("4"));
    let mut seen = f.tick();
    for _ in 0..10 {
        f.advance(secs(1)).await;
        f.respond(&quiet, 200, None);
        seen.extend(f.tick());
    }
    assert_eq!(
        seen,
        vec![begin("slow.test"), end("slow.test")],
        "für quiet.test darf weder Beginn noch Ende gemeldet werden"
    );
}

// spec: CRAWL-146
// spec: CRAWL-097
#[tokio::test(start_paused = true)]
async fn ohne_adaptive_drosselung_meldet_die_60_s_drosselung_nach_429_beginn_und_ende() {
    let mut cfg = CrawlConfig::default();
    cfg.speed.adaptive_throttle = false;
    let f = Fixture::with(cfg);
    let u = url("https://slow.test/");
    f.respond(&u, 429, None);
    assert_eq!(
        f.tick(),
        vec![begin("slow.test")],
        "CRAWL-097: 60-s-Drosselung nach 429"
    );
    f.advance(secs(59)).await;
    assert_eq!(f.tick(), vec![]);
    f.advance(secs(2)).await;
    assert_eq!(f.tick(), vec![end("slow.test")]);
}

// spec: CRAWL-146
#[tokio::test(start_paused = true)]
async fn ende_wird_auch_ohne_weitere_antwort_allein_durch_zeitablauf_gemeldet() {
    let f = Fixture::new();
    let u = url("https://slow.test/a");
    f.respond(&u, 429, Some("1"));
    assert_eq!(f.tick(), vec![begin("slow.test")]);
    // Keine Antwort mehr von diesem Host; nur die Zeit läuft (Ticks alle 100 ms).
    let mut seen = Vec::new();
    for _ in 0..700 {
        f.advance(Duration::from_millis(100)).await;
        seen.extend(f.tick());
    }
    assert_eq!(seen, vec![end("slow.test")]);
}

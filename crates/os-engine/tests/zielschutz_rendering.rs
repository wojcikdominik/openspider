//! S1c (OUT-275, AGENT-020): Engine-Crawls mit dem geschützten Abruf aus `os_fetch::guard` und dem Rendering über die
//! Engine-Sitzung. Alle Ziele liegen auf Loopback; im geschützten Lauf stuft die Testschnittstelle
//! ([`os_fetch::guard::TestNetwork`]) `127.0.0.1` als öffentlich ein, sodass `allow` und `block` dieselbe Fixture erreichen.
//!
//! * „Gleiches Verhalten“: derselbe Fixture-Crawl liefert mit `allow` und mit `block` dieselben Zeilen in `q_urls` und
//!   `q_links`, ohne und mit Rendering (mit Digest-Anmeldung, Testzertifikat nach OUT-270 und zwei Tabs).
//! * Messung (ohne feste Grenze, `#[ignore]`): Crawl über mehr als 64 Hostnamen mit `allow` und mit `block`.

use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use os_engine::testing::test_deps;
use os_engine::{start_crawl, CrawlRequest, CrawlSource};
use os_fetch::guard::{GuardRule, PrivateTargets, ProtectedFetcher, TestNetwork};
use os_fetch::{BasicAuthEntry, Fetch, FetchConfig, HttpFetcher};
use os_model::{CrawlConfig, ProxyMode, RenderingMode};
use os_store::{CrawlFile, OpenMode};
use os_testsite::TestSite;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

static CHROMIUM: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Testsite mit Request-Log (Zähler je Host und Pfad).
async fn logged(dir: std::path::PathBuf) -> TestSite {
    TestSite::start_dir_with(
        dir,
        os_testsite::SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .unwrap()
}

/// Ergebnis eines Crawls: Crawl-Datei (im Arbeitsverzeichnis) und – für `block` – die Zahl der gebauten Clients und
/// der Verbindungsversuche des geschützten Abrufs.
struct Crawled {
    file: CrawlFile,
    _dir: tempfile::TempDir,
    clients_built: Option<u64>,
    connection_attempts: Option<u64>,
}

/// Crawlt `start` mit `cfg`. `fetch_cfg` ist die Abrufkonfiguration; mit `protected` läuft der Crawl über den
/// geschützten Abruf im Modus `block`, ohne Positivliste, Loopback per Testschnittstelle als öffentlich eingestuft.
async fn crawl(
    cfg: CrawlConfig,
    fetch_cfg: FetchConfig,
    start: String,
    protected: bool,
) -> Crawled {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider");
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider { start_url: start },
        file: path.clone(),
        project: "s1c".into(),
        name: "s1c".into(),
    };
    let inner = HttpFetcher::new(fetch_cfg).unwrap();
    let (clients_built, connection_attempts) = if protected {
        let test = TestNetwork::new();
        test.treat_as_public(LOOPBACK);
        let fetcher = Arc::new(
            ProtectedFetcher::with_test_network(
                inner,
                GuardRule::new(PrivateTargets::Block),
                test.clone(),
            )
            .unwrap(),
        );
        assert!(fetcher.target_protection().blocks_private_targets());
        let handle = start_crawl(fetcher.clone(), request, test_deps())
            .await
            .unwrap();
        handle.wait().await.unwrap();
        (
            Some(fetcher.clients_built()),
            Some(test.connection_attempts() as u64),
        )
    } else {
        let handle = start_crawl(Arc::new(inner), request, test_deps())
            .await
            .unwrap();
        handle.wait().await.unwrap();
        (None, None)
    };
    Crawled {
        file: CrawlFile::open(&path, OpenMode::ReadWrite).unwrap(),
        _dir: dir,
        clients_built,
        connection_attempts,
    }
}

/// Alle Zeilen einer Sicht der Leseschnittstelle als Text, ohne die Spalten in `skip` (IDs der Reihenfolge, Zeiten),
/// sortiert.
fn view_rows(file: &CrawlFile, view: &str, skip: &[&str]) -> Vec<String> {
    let mut stmt = file
        .conn()
        .prepare(&format!("PRAGMA table_info({view})"))
        .unwrap();
    let columns: Vec<String> = stmt
        .query_map([], |r| r.get(1))
        .unwrap()
        .collect::<Result<Vec<String>, _>>()
        .unwrap()
        .into_iter()
        .filter(|c| !skip.contains(&c.as_str()))
        .collect();
    assert!(!columns.is_empty(), "{view}");
    let expr = columns
        .iter()
        .map(|c| format!("'{c}=' || quote(\"{c}\")"))
        .collect::<Vec<_>>()
        .join(" || ' ' || ");
    let mut stmt = file
        .conn()
        .prepare(&format!("SELECT {expr} FROM {view}"))
        .unwrap();
    let mut rows = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<Vec<String>, _>>()
        .unwrap();
    rows.sort();
    rows
}

fn status_of(file: &CrawlFile, url: &str) -> i64 {
    file.conn()
        .query_row(
            "SELECT COALESCE(status_code, -1) FROM q_urls WHERE address = ?1",
            [url],
            |r| r.get(0),
        )
        .unwrap_or_else(|e| panic!("{url} fehlt in q_urls: {e}"))
}

/// Mini-Server mit Digest-Anmeldung (`os-testsite` kennt keine Challenge-Anmeldung): `/geheim` antwortet ohne gültig
/// aufgebauten `Authorization: Digest …`-Header mit 401 und Challenge, sonst 200. Er hält die Header (ohne die
/// zufälligen Teile `cnonce` und `response`) fest.
struct DigestServer {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for DigestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl DigestServer {
    async fn start() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let shared = seen.clone();
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve_digest(stream, shared.clone()));
            }
        });
        DigestServer { port, seen, task }
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }
}

async fn serve_digest(stream: TcpStream, seen: Arc<Mutex<Vec<String>>>) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    loop {
        let mut line = String::new();
        if read.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }
        let target = line.split_whitespace().nth(1).unwrap_or("/").to_string();
        let mut authorization = None;
        loop {
            let mut header = String::new();
            if read.read_line(&mut header).await.unwrap_or(0) == 0 {
                return;
            }
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                if name.eq_ignore_ascii_case("authorization") {
                    authorization = Some(value.trim().to_string());
                }
            }
        }
        let (status, extra, body) = match (target.as_str(), authorization) {
            ("/geheim", Some(a))
                if a.starts_with("Digest ")
                    && a.contains("username=\"user\"")
                    && a.contains("realm=\"s1c\"")
                    && a.contains("nonce=\"s1c\"")
                    && a.contains("uri=\"/geheim\"")
                    && a.contains("response=\"")
                    && a.contains("cnonce=\"") =>
            {
                let stable = a
                    .split(", ")
                    .filter(|p| !p.starts_with("cnonce=") && !p.starts_with("response="))
                    .collect::<Vec<_>>()
                    .join(", ");
                seen.lock().unwrap().push(stable);
                (
                    "200 OK",
                    String::new(),
                    "<!doctype html><html><head><title>Geheim</title></head><body><h1>Geheim</h1></body></html>",
                )
            }
            ("/geheim", _) => (
                "401 Unauthorized",
                "WWW-Authenticate: Digest realm=\"s1c\", nonce=\"s1c\", qop=\"auth\", algorithm=MD5\r\n"
                    .to_string(),
                "",
            ),
            _ => ("404 Not Found", String::new(), ""),
        };
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n{extra}\r\n{body}",
            body.len()
        );
        if write.write_all(response.as_bytes()).await.is_err() {
            return;
        }
    }
}

// spec: OUT-275
// spec: OUT-270
// spec: CRAWL-118
// Kriterium „Gleiches Verhalten“: Derselbe Fixture-Crawl mit `allow` (normaler Abruf, normale Rendering-Sitzung) und mit
// `block` (geschützter Abruf, Browser hinter dem Gateway; Fixture-Adresse im Test öffentlich) liefert dieselben Zeilen
// in `q_urls` und `q_links` – einmal ohne Rendering (Testzertifikat aus den Netzeinstellungen nach OUT-270, Seite hinter
// Digest-Anmeldung), einmal mit Rendering in zwei Tabs (der langsame `fetch` zweier Seiten läuft gleichzeitig).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn requires_chromium_allow_and_block_give_the_same_rows() {
    let _chromium = CHROMIUM.lock().await;
    let site = logged(os_testsite::fixtures_root().join("s1c-rendering")).await;
    let digest = DigestServer::start().await;
    let certs = tempfile::tempdir().unwrap();
    let ca = certs.path().join("test-ca.pem");
    std::fs::write(&ca, site.ca_cert_pem()).unwrap();
    let start = format!("http://gleich.test:{}/", site.port());
    let secure = format!("https://gleich.test:{}/sicher", site.port());
    let secret = "http://auth.test/geheim";
    for rendering in [false, true] {
        let mut cfg = CrawlConfig::default();
        cfg.network.resolve = vec![
            format!("gleich.test={}", site.addr()),
            format!("xhr.test={}", site.addr()),
            format!("auth.test=127.0.0.1:{}", digest.port),
        ];
        if rendering {
            cfg.rendering.mode = RenderingMode::JavaScript;
            cfg.rendering.tabs = Some(2);
            cfg.rendering.ajax_timeout_s = 2.0;
            cfg.rendering.screenshots.enabled = false;
            cfg.speed.threads = 2;
        } else {
            cfg.speed.threads = 1;
        }
        let mut results = Vec::new();
        for protected in [false, true] {
            site.reset_request_log();
            let mut fetch_cfg =
                FetchConfig::from_crawl_config(&cfg, &*test_deps().secrets, test_deps().clock)
                    .unwrap();
            fetch_cfg.network.proxy.mode = ProxyMode::None;
            fetch_cfg.basic_auth.push(BasicAuthEntry {
                prefix: "http://auth.test/".into(),
                username: "user".into(),
                password: "kennwort".into(),
            });
            if rendering {
                // Zusätzliche Truststore-Zertifikate kann der Browser nicht übernehmen (M2-N01, unabhängig vom
                // Zielschutz); im Lauf mit Rendering vertraut nur der Abruf der Test-CA.
                fetch_cfg.extra_root_certs = vec![site.ca_cert_pem().into_bytes()];
            } else {
                fetch_cfg
                    .network
                    .trusted_certificates
                    .push(ca.to_string_lossy().into_owned());
            }
            let run = crawl(cfg.clone(), fetch_cfg, start.clone(), protected).await;
            let label = format!("protected={protected}, rendering={rendering}");
            assert_eq!(status_of(&run.file, &start), 200, "{label}");
            assert_eq!(status_of(&run.file, &secure), 200, "{label}");
            assert_eq!(status_of(&run.file, secret), 200, "{label}");
            let headers = digest.take();
            assert!(!headers.is_empty(), "{label}: keine Digest-Anmeldung");
            if rendering {
                let rendered: i64 = run
                    .file
                    .conn()
                    .query_row(
                        "SELECT COUNT(*) FROM render_pages WHERE status = 'ok'",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert!(rendered >= 5, "{label}: {rendered} gerenderte Seiten");
                // Der Link, den das Skript von /a einfügt, ist gefunden: die Seite ist ausgewertet.
                assert_eq!(
                    status_of(
                        &run.file,
                        &format!("http://gleich.test:{}/aus-a", site.port())
                    ),
                    200,
                    "{label}"
                );
                // Beobachtung, keine Bedingung: Wie viele Tabs die Sitzung tatsächlich öffnet, begrenzt auch der freie
                // Speicher der Maschine (`tab_limit`).
                println!(
                    "{label}: höchstens {} gleichzeitige Abrufe von xhr.test",
                    site.max_concurrency_for_host("xhr.test")
                );
            }
            if protected {
                assert!(run.connection_attempts.unwrap() > 0, "{label}");
            }
            results.push((
                view_rows(
                    &run.file,
                    "q_urls",
                    &["url_id", "response_time", "crawl_timestamp"],
                ),
                view_rows(&run.file, "q_links", &["source_url_id", "target_url_id"]),
                headers,
            ));
        }
        let (allow, block) = (&results[0], &results[1]);
        assert_eq!(allow.0, block.0, "q_urls (rendering={rendering})");
        assert_eq!(allow.1, block.1, "q_links (rendering={rendering})");
        assert_eq!(allow.2, block.2, "Digest-Header (rendering={rendering})");
    }
}

/// Fixture für die Messung: `pages` Seiten, Seite `u` liegt auf `h<u % hosts>.viele.test` und verweist auf die Seiten
/// `3u+1` bis `3u+3`. Die Breitensuche wechselt so reihum über alle Hostnamen.
fn many_hosts_site(dir: &Path, pages: usize, hosts: usize) {
    for u in 0..pages {
        let mut html = format!(
            "<!doctype html><html><head><title>Seite {u}</title></head><body><h1>Seite {u}</h1>\n"
        );
        for child in (3 * u + 1)..=(3 * u + 3) {
            if child < pages {
                html.push_str(&format!(
                    "<a href=\"http://h{}.viele.test:{{{{PORT}}}}/p{child}.html\">Seite {child}</a>\n",
                    child % hosts
                ));
            }
        }
        html.push_str("</body></html>\n");
        let mut file = std::fs::File::create(dir.join(format!("p{u}.html"))).unwrap();
        file.write_all(html.as_bytes()).unwrap();
    }
}

// spec: OUT-275
// Messung, keine feste Grenze: Der geschützte Abruf hält höchstens 64 festgelegte Clients vor. Ein Crawl über deutlich
// mehr Hostnamen (100, reihum) läuft einmal mit `allow` und einmal mit `block`; ausgegeben werden Laufzeiten, Zahl der
// Client-Neuaufbauten und Verbindungen des Fixture-Servers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "Benchmark: Zielschutz über mehr als 64 Hostnamen (Messung ohne Grenze)"]
async fn many_hostnames_allow_against_block() {
    const PAGES: usize = 1500;
    const HOSTS: usize = 100;
    let dir = tempfile::tempdir().unwrap();
    many_hosts_site(dir.path(), PAGES, HOSTS);
    let site = logged(dir.path().to_path_buf()).await;
    let mut cfg = CrawlConfig::default();
    cfg.scope.all_subdomains = true;
    cfg.speed.threads = 5;
    cfg.network.resolve = vec![
        "viele.test=127.0.0.1".into(),
        "*.viele.test=127.0.0.1".into(),
    ];
    let start = format!("http://viele.test:{}/p0.html", site.port());
    let mut report = Vec::new();
    for protected in [false, true] {
        site.reset_request_log();
        let connections_before = site.connections();
        let mut fetch_cfg =
            FetchConfig::from_crawl_config(&cfg, &*test_deps().secrets, test_deps().clock).unwrap();
        fetch_cfg.network.proxy.mode = ProxyMode::None;
        let began = Instant::now();
        let run = crawl(cfg.clone(), fetch_cfg, start.clone(), protected).await;
        let elapsed = began.elapsed();
        let crawled: i64 = run
            .file
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM q_urls WHERE crawled = 1 AND status_code = 200",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let line = format!(
            "{}: {:.2} s, {crawled} Seiten mit 200, {} Requests, {} neue Verbindungen am Server, Client-Neuaufbauten {}, \
             Verbindungsversuche (Testschnittstelle) {}",
            if protected { "block" } else { "allow" },
            elapsed.as_secs_f64(),
            site.total_requests(),
            site.connections() - connections_before,
            run.clients_built.map_or("-".into(), |n| n.to_string()),
            run.connection_attempts.map_or("-".into(), |n| n.to_string()),
        );
        println!("MESSUNG {line}");
        assert!(crawled as usize >= PAGES, "{line}");
        report.push(line);
    }
    println!(
        "MESSUNG {HOSTS} Hostnamen, {PAGES} Seiten:\n{}",
        report.join("\n")
    );
}

/// Abrufer, der Schutz meldet, ihn aber nicht mit dem Browser teilt (kein `target_guard`).
struct SilentGuard(HttpFetcher);

impl Fetch for SilentGuard {
    fn target_protection(&self) -> os_fetch::guard::TargetProtection {
        os_fetch::guard::TargetProtection::Guarded {
            private_targets: PrivateTargets::Block,
            exceptions: false,
        }
    }

    fn fetch(
        &self,
        req: os_fetch::http::FetchRequest,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = os_fetch::http::FetchResult> + Send + '_>>
    {
        self.0.fetch(req)
    }
}

// spec: OUT-275
// Startet der Browser unter dem Zielschutz nicht (hier: der Abruf teilt seinen Schutz nicht), beginnt der Crawl nicht:
// Fehler vor dem Crawl, keine Crawl-Datei, kein Request – nie ein Rendering ohne Schutz.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rendering_without_a_shared_guard_never_starts_the_crawl() {
    let site = logged(os_testsite::fixtures_root().join("s1c-rendering")).await;
    let mut cfg = CrawlConfig::default();
    cfg.network.resolve = vec![format!("eigen.test={}", site.addr())];
    cfg.rendering.mode = RenderingMode::JavaScript;
    let deps = test_deps();
    let mut fetch_cfg =
        FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
    fetch_cfg.network.proxy.mode = ProxyMode::None;
    let fetcher = Arc::new(SilentGuard(HttpFetcher::new(fetch_cfg).unwrap()));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crawl.ospider");
    let request = CrawlRequest {
        config: cfg,
        source: CrawlSource::Spider {
            start_url: format!("http://eigen.test:{}/", site.port()),
        },
        file: path.clone(),
        project: String::new(),
        name: "s1c".into(),
    };
    let error = match start_crawl(fetcher, request, deps).await {
        Ok(_) => panic!("Crawl startete ohne geschützten Browser"),
        Err(e) => e.to_string(),
    };
    assert!(error.contains("Zielschutz"), "{error}");
    assert!(!path.exists());
    assert_eq!(site.total_requests(), 0);
}

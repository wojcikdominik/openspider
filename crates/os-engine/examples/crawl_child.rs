//! Kindprozess für Absturz- und Lasttests (CRAWL-125, PERF-005): crawlt eine Site in eine Crawl-Datei und meldet
//! den Fortschritt auf stdout, damit der Elternprozess ihn gezielt hart beenden kann (SIGKILL bzw.
//! `TerminateProcess`). Geliefert von M1-P19, benutzt von `lifecycle_crash.rs` und M1-P28.
//!
//! ```text
//! crawl_child --file <crawl.ospider> --start <url>
//!             [--resolve <host=ip[:port]>]...   # network.resolve, z. B. '*.test=127.0.0.1:8080'
//!             [--threads <n>] [--max-urls <n>] [--max-depth <n>]
//!             [--config <datei.osconfig>]       # Basis-Konfiguration (TOML); die Schalter oben überschreiben sie
//!             [--resume]                        # vorhandene Datei fortsetzen statt neu anlegen
//!             [--ca-cert <datei.pem>]           # zusätzliche Test-CA für https
//!             [--pause-after <n>]               # nach n Abrufen pausieren; ein Leser hält dabei einen Stand
//!             [--hold-sink-after <n>]           # ab n gespeicherten Seiten nichts mehr festschreiben (Prüfsenke)
//!             [--slow-sink-ms <n>]              # jeder Commit dauert n ms länger (langsame Platte)
//! ```
//!
//! Ausgabe (eine Zeile je Ereignis, sofort geleert):
//!
//! * `READY pid=<pid>` – die Crawl-Datei existiert, der Crawl läuft.
//! * `PROGRESS crawled=<n> queued=<n> discovered=<n>` – bei jeder Änderung von `crawled` (höchstens alle 20 ms).
//! * `DONE state=<Completed|Paused|…> end_reason=<…|-> crawled=<n>` – regulärer Abschluss oder Pause.
//! * `HOLDING wal=<bytes>` – nur mit `--pause-after`: die Pause ist quittiert, der Leser hält das WAL fest, der
//!   Prozess wartet auf den harten Abbruch (CRAWL-126).
//! * `STORED pages=<n> batches=<n>` – nur mit `--hold-sink-after`: ein Batch ist festgeschrieben (Summe der Seiten
//!   und Batches bis hier). Ab der ersten Zeile mit `pages` ≥ `--hold-sink-after` folgt kein Commit mehr: Die Senke
//!   verwirft noch [`DROPPED_BEFORE_HOLD`] Seiten und hält dann an, der Crawl endet also nicht von selbst; ein Abbruch
//!   danach trifft einen bekannten gespeicherten Stand und eine große ungeschriebene Lücke (K-49), unabhängig vom
//!   Tempo des Rechners.
//!
//! Exit-Code: 0 bei Abschluss oder Pause, 130 nach Strg+C (der Crawl wird zuvor pausiert), 1 bei einem Fehler
//! (Meldung auf stderr). Ein harter Abbruch hinterlässt eine Datei im Zustand „Unterbrochen“ (Heartbeat).

use std::io::Write as _;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use os_engine::{
    resume_crawl, start_crawl, CrawlHandle, CrawlRequest, CrawlSource, CrawlSummary, EngineDeps,
    SinkFactory,
};
use os_fetch::{FetchConfig, HttpFetcher, MemorySecretStore};
use os_model::{Clock, CrawlConfig, RandomIds, SystemClock, WriteBatch};
use os_store::{CrawlSink, SqliteSink, StorageProfile, StoreError};

struct Args {
    file: PathBuf,
    start: String,
    resolve: Vec<String>,
    threads: Option<u32>,
    max_urls: Option<u64>,
    max_depth: Option<u32>,
    config: Option<PathBuf>,
    ca_cert: Option<PathBuf>,
    resume: bool,
    pause_after: Option<u64>,
    hold_sink_after: Option<u64>,
    slow_sink: Option<Duration>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        file: PathBuf::new(),
        start: String::new(),
        resolve: Vec::new(),
        threads: None,
        max_urls: None,
        max_depth: None,
        config: None,
        ca_cert: None,
        resume: false,
        pause_after: None,
        hold_sink_after: None,
        slow_sink: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .ok_or_else(|| format!("{name} braucht einen Wert"))
        };
        match flag.as_str() {
            "--file" => args.file = PathBuf::from(value("--file")?),
            "--start" => args.start = value("--start")?,
            "--resolve" => args.resolve.push(value("--resolve")?),
            "--threads" => {
                args.threads = Some(
                    value("--threads")?
                        .parse()
                        .map_err(|e| format!("--threads: {e}"))?,
                )
            }
            "--max-urls" => {
                args.max_urls = Some(
                    value("--max-urls")?
                        .parse()
                        .map_err(|e| format!("--max-urls: {e}"))?,
                )
            }
            "--max-depth" => {
                args.max_depth = Some(
                    value("--max-depth")?
                        .parse()
                        .map_err(|e| format!("--max-depth: {e}"))?,
                )
            }
            "--config" => args.config = Some(PathBuf::from(value("--config")?)),
            "--ca-cert" => args.ca_cert = Some(PathBuf::from(value("--ca-cert")?)),
            "--resume" => args.resume = true,
            "--pause-after" => {
                args.pause_after = Some(
                    value("--pause-after")?
                        .parse()
                        .map_err(|e| format!("--pause-after: {e}"))?,
                )
            }
            "--hold-sink-after" => {
                args.hold_sink_after = Some(
                    value("--hold-sink-after")?
                        .parse()
                        .map_err(|e| format!("--hold-sink-after: {e}"))?,
                )
            }
            "--slow-sink-ms" => {
                args.slow_sink = Some(Duration::from_millis(
                    value("--slow-sink-ms")?
                        .parse()
                        .map_err(|e| format!("--slow-sink-ms: {e}"))?,
                ))
            }
            other => return Err(format!("unbekannter Schalter {other}")),
        }
    }
    if args.file.as_os_str().is_empty() {
        return Err("--file fehlt".to_string());
    }
    if !args.resume && args.start.is_empty() {
        return Err("--start fehlt".to_string());
    }
    Ok(args)
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// Seiten, die die Prüfsenke nach dem letzten Commit verwirft, bevor sie anhält. Ohne sie bliebe die Lücke auf langsamen
/// Rechnern klein: Bei einer stehenden Senke beginnen nach `UNWRITTEN_MAX_AGE` keine neuen Abrufe mehr (CRAWL-125).
/// Mehr als die Lücke, auf die `lifecycle_crash.rs` wartet, und deutlich weniger als die Seiten der Test-Site.
const DROPPED_BEFORE_HOLD: u64 = 400;

/// Prüfsenke für `--hold-sink-after`: schreibt jeden Batch in die echte `SqliteSink` und meldet den Stand mit
/// `STORED`; sind mindestens `hold_after` Seiten gespeichert, erreicht nichts mehr die Datei: Sie verwirft
/// [`DROPPED_BEFORE_HOLD`] Seiten und hält danach jeden weiteren Batch fest, bis der Prozess beendet wird. Der
/// Writer-Thread ist ein Betriebssystem-Thread; das Warten blockiert nur ihn.
struct HoldingSink {
    inner: Box<dyn CrawlSink>,
    hold_after: u64,
    pages: u64,
    dropped: u64,
    batches: u64,
}

impl CrawlSink for HoldingSink {
    fn write(&mut self, batch: WriteBatch) -> Result<(), StoreError> {
        let pages = batch.pages.len() as u64;
        if self.pages >= self.hold_after {
            if self.dropped < DROPPED_BEFORE_HOLD {
                self.dropped += pages;
                return Ok(());
            }
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
        self.inner.write(batch)?;
        self.pages += pages;
        self.batches += 1;
        say(&format!(
            "STORED pages={} batches={}",
            self.pages, self.batches
        ));
        Ok(())
    }

    fn checkpoint(&mut self) -> Result<(), StoreError> {
        self.inner.checkpoint()
    }

    fn durable(&mut self) -> Result<(), StoreError> {
        self.inner.durable()
    }
}

/// Prüfsenke für `--slow-sink-ms`: die echte `SqliteSink`, jeder Commit dauert um `delay` länger.
struct SlowSink {
    inner: Box<dyn CrawlSink>,
    delay: Duration,
}

impl CrawlSink for SlowSink {
    fn write(&mut self, batch: WriteBatch) -> Result<(), StoreError> {
        std::thread::sleep(self.delay);
        self.inner.write(batch)
    }

    fn checkpoint(&mut self) -> Result<(), StoreError> {
        self.inner.checkpoint()
    }

    fn durable(&mut self) -> Result<(), StoreError> {
        self.inner.durable()
    }
}

fn slow_sink_factory(delay: Duration, clock: Arc<dyn Clock>) -> SinkFactory {
    Arc::new(move |path: &Path, profile: StorageProfile| {
        let inner = Box::new(SqliteSink::open(path, profile)?.with_clock(clock.clone()));
        Ok(Box::new(SlowSink { inner, delay }) as Box<dyn CrawlSink>)
    })
}

fn holding_sink_factory(hold_after: u64, clock: Arc<dyn Clock>) -> SinkFactory {
    Arc::new(move |path: &Path, profile: StorageProfile| {
        let sqlite = SqliteSink::open(path, profile)?.with_clock(clock.clone());
        let sink: Box<dyn CrawlSink> = Box::new(HoldingSink {
            inner: Box::new(sqlite),
            hold_after,
            pages: 0,
            dropped: 0,
            batches: 0,
        });
        Ok(sink)
    })
}

fn deps(hold_sink_after: Option<u64>, slow_sink: Option<Duration>) -> EngineDeps {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    EngineDeps {
        clock: clock.clone(),
        ids: Arc::new(RandomIds),
        profile: StorageProfile::Balanced,
        secrets: Arc::new(MemorySecretStore::new()),
        sink_factory: match (hold_sink_after, slow_sink) {
            (Some(pages), _) => Some(holding_sink_factory(pages, clock)),
            (None, Some(delay)) => Some(slow_sink_factory(delay, clock)),
            (None, None) => None,
        },
        on_finished: None,
        owner_kind: "cli",
        renderer: None,
        ai_queue: None,
    }
}

fn report(summary: &CrawlSummary) {
    say(&format!(
        "DONE state={} end_reason={} crawled={}",
        summary.state.as_str(),
        summary.end_reason.map_or("-", |r| r.as_str()),
        summary.crawled
    ));
}

async fn run(args: Args) -> Result<i32, String> {
    let mut cfg = match &args.config {
        Some(p) => {
            let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
            CrawlConfig::from_toml_str(&text).map_err(|e| e.to_string())?
        }
        None if args.resume => {
            // Konfiguration der Datei weiterverwenden
            os_store::CrawlFile::open(&args.file, os_store::OpenMode::ReadOnly)
                .and_then(|f| f.config())
                .map_err(|e| e.to_string())?
        }
        None => CrawlConfig::default(),
    };
    cfg.network.resolve.extend(args.resolve.iter().cloned());
    if let Some(t) = args.threads {
        cfg.speed.threads = t;
    }
    if let Some(n) = args.max_urls {
        cfg.limits.max_urls = n;
    }
    if let Some(d) = args.max_depth {
        cfg.limits.max_depth = Some(d);
    }
    let deps = deps(args.hold_sink_after, args.slow_sink);
    let mut fetch_cfg = FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone())
        .map_err(|e| e.to_string())?;
    if let Some(p) = &args.ca_cert {
        fetch_cfg.extra_root_certs =
            vec![std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?];
    }
    let fetcher = Arc::new(HttpFetcher::new(fetch_cfg).map_err(|e| e.to_string())?);

    let handle: CrawlHandle = if args.resume {
        resume_crawl(fetcher, args.file.clone(), Some(cfg), deps)
            .await
            .map_err(|e| e.to_string())?
    } else {
        start_crawl(
            fetcher,
            CrawlRequest {
                config: cfg,
                source: CrawlSource::Spider {
                    start_url: args.start.clone(),
                },
                file: args.file.clone(),
                project: "crawl_child".to_string(),
                name: "crawl_child".to_string(),
            },
            deps,
        )
        .await
        .map_err(|e| e.to_string())?
    };
    say(&format!("READY pid={}", std::process::id()));

    let mut watch = handle.watch();
    let progress = async move {
        let mut last = u64::MAX;
        while watch.changed().await.is_ok() {
            let p = watch.borrow_and_update().clone();
            if p.crawled != last {
                last = p.crawled;
                say(&format!(
                    "PROGRESS crawled={} queued={} discovered={}",
                    p.crawled, p.queued, p.discovered
                ));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::spawn(progress);

    if let Some(n) = args.pause_after {
        let mut watch = handle.watch();
        while watch.borrow_and_update().crawled < n {
            if watch.changed().await.is_err() {
                break;
            }
        }
        // Ein Leser hält einen älteren Stand: der Abschluss-Checkpoint kann das WAL nicht zurückführen.
        let reader = os_store::CrawlFile::open(&args.file, os_store::OpenMode::ReadOnly)
            .map_err(|e| e.to_string())?;
        reader
            .conn()
            .execute_batch("BEGIN")
            .map_err(|e| e.to_string())?;
        reader
            .conn()
            .query_row("SELECT COUNT(*) FROM urls", [], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?;
        handle.pause();
        let summary = handle.wait().await.map_err(|e| e.to_string())?;
        report(&summary);
        let mut wal = args.file.as_os_str().to_owned();
        wal.push("-wal");
        let bytes = std::fs::metadata(PathBuf::from(wal)).map_or(0, |m| m.len());
        say(&format!("HOLDING wal={bytes}"));
        loop {
            tokio::time::sleep(Duration::from_secs(3600)).await;
            let _ = reader.conn();
        }
    }

    let interrupted = {
        let ctrl_c = tokio::signal::ctrl_c();
        tokio::pin!(ctrl_c);
        tokio::select! {
            _ = &mut ctrl_c => true,
            _ = wait_for(&handle) => false,
        }
    };
    if interrupted {
        handle.pause();
    }
    let summary = handle.wait().await.map_err(|e| e.to_string())?;
    report(&summary);
    Ok(if interrupted { 130 } else { 0 })
}

/// Wartet, bis der Fortschritt einen Endzustand meldet (das Handle wird erst danach verbraucht).
async fn wait_for(handle: &CrawlHandle) {
    let mut watch = handle.watch();
    loop {
        let state = watch.borrow().state;
        if matches!(
            state,
            os_model::CrawlState::Completed
                | os_model::CrawlState::Paused
                | os_model::CrawlState::Failed
        ) {
            return;
        }
        if watch.changed().await.is_err() {
            return;
        }
    }
}

#[tokio::main]
async fn main() {
    let code = match parse_args() {
        Ok(args) => match run(args).await {
            Ok(code) => code,
            Err(msg) => {
                eprintln!("{msg}");
                1
            }
        },
        Err(msg) => {
            eprintln!("{msg}");
            eprintln!("Aufruf: crawl_child --file <datei> --start <url> [--resolve h=ip:port]... [--threads n] [--resume] [--hold-sink-after n] [--slow-sink-ms n]");
            1
        }
    };
    std::process::exit(code);
}

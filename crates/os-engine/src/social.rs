//! Social-Bilder prüfen (TECH-323): Status, Format, Größe und Maße der Bilder aus `og:image` und `twitter:image`.
//!
//! Der Abruf ist ein **Hilfsabruf**: Er legt keine Zeile in `urls` an und zählt nirgends mit. Sonst gelten alle Regeln des
//! Crawls: derselbe Abrufer (User-Agent, Header, Anmeldung, Proxy, „URLs je Sekunde“), Zielschutz vor robots.txt, robots.txt,
//! Tempo und Obergrenze je Host, Sitzungsschutz, Wiederholungen, Weiterleitungen bis CRAWL-072. Gelesen werden höchstens
//! `social.image_max_bytes` und das eine Byte (bzw. der Netzblock), an dem die Überschreitung erkennbar ist. Eigene Header
//! gehen nur an Hosts der Crawl-Domain (CRAWL-115), je Sprung einer Weiterleitungskette neu entschieden.
//!
//! Geprüft wird, wenn die Warteschlange des Crawls leer ist (`crawl::run`), vor dem Endzustand: Dann steht fest, welche
//! Bilder der Crawl selbst abgerufen hat; deren Antwort wird übernommen. Pause und Stopp wirken vor jedem Abruf; beim
//! Fortsetzen fehlen in `social_images` genau die offenen Bilder. Ein Bild wird je Crawl höchstens einmal abgerufen, auch
//! als gemeinsames Ziel mehrerer Weiterleitungen.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use os_fetch::robots::RobotsDecision;
use os_fetch::{BodyLimit, Fetch, FetchOutcome, FetchPurpose, FetchRequest, FetchResult};
use os_model::{
    CrawlConfig, CrawlMode, NoResponseReason, ParsedPage, SocialImageWrite, Timestamp, WriteBatch,
};
use os_store::{CrawlFile, OpenMode, StoreError};
use os_url::ScopeClass;
use tokio::sync::OnceCell;
use tokio::task::JoinSet;
use url::Url;

use crate::error::EngineError;
use crate::redirect;
use crate::retry::{self, RetryDecision};
use crate::worker::{Failure, Shared, STOP_NONE};

/// `crawl_meta`-Schlüssel: Social-Metadaten wurden bei diesem Crawl erhoben (`1`) oder nicht (`0`). Fehlt er, stammt die
/// Datei aus einer Version ohne diese Erfassung.
pub(crate) const META_CAPTURED: &str = "social_captured";

/// So viele offene Bilder je Abfrage der Crawl-Datei.
const PAGE: usize = 500;

/// Meta-Eintrag eines beginnenden Crawls.
pub(crate) fn captured_meta(cfg: &CrawlConfig) -> (String, String) {
    let on = cfg.extraction.social && cfg.mode != CrawlMode::Serp;
    (META_CAPTURED.to_string(), i32::from(on).to_string())
}

fn enabled(cfg: &CrawlConfig) -> bool {
    cfg.extraction.social && cfg.extraction.social_images
}

/// Stand der Prüfung innerhalb eines Laufs.
#[derive(Debug, Default)]
pub(crate) struct Social {
    /// Seit der letzten Prüfung kam eine Seite mit Social-Bild hinzu (oder der Lauf setzt einen Crawl fort).
    pending: AtomicBool,
    running: AtomicBool,
}

/// Was am Ende der Warteschlange zu tun ist.
pub(crate) enum Next {
    /// Nichts offen: Der Crawl ist fertig.
    Done,
    /// Prüfung jetzt starten.
    Start,
    /// Die Prüfung läuft noch.
    Running,
}

impl Social {
    /// Merkt sich, dass offene Bilder in der Datei stehen können.
    pub(crate) fn mark(&self, cfg: &CrawlConfig) {
        if enabled(cfg) {
            self.pending.store(true, Ordering::SeqCst);
        }
    }

    /// Wie [`mark`](Self::mark), wenn die Seite ein Social-Bild nennt.
    pub(crate) fn note(&self, cfg: &CrawlConfig, page: &ParsedPage) {
        let image = |p: &str| {
            page.social
                .iter()
                .any(|t| t.property == p && t.url.is_some())
        };
        if image("og:image") || image("twitter:image") {
            self.mark(cfg);
        }
    }

    /// Steht noch Arbeit aus? Dann hält ein Pause- oder Stoppwunsch noch etwas an (CRAWL-130).
    pub(crate) fn open(&self) -> bool {
        self.running.load(Ordering::SeqCst) || self.pending.load(Ordering::SeqCst)
    }

    pub(crate) fn next(&self) -> Next {
        if self.running.load(Ordering::SeqCst) {
            Next::Running
        } else if self.pending.swap(false, Ordering::SeqCst) {
            self.running.store(true, Ordering::SeqCst);
            Next::Start
        } else {
            Next::Done
        }
    }
}

/// Eine laufende Prüfung. Endet sie, bevor jedes offene Bild ein Ergebnis hat, bleibt Arbeit gemeldet, und zwar bevor sie
/// als beendet gilt: Sonst sähe die Steuerschleife dazwischen einen fertigen Crawl.
struct Running<'a> {
    social: &'a Social,
    complete: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if !self.complete {
            self.social.pending.store(true, Ordering::SeqCst);
        }
        self.social.running.store(false, Ordering::SeqCst);
    }
}

/// Prüft alle offenen Social-Bilder der Crawl-Datei.
pub(crate) async fn run<F: Fetch>(sh: Arc<Shared<F>>, file: PathBuf) {
    let mut running = Running {
        social: &sh.social,
        complete: false,
    };
    match check_all(&sh, file).await {
        Ok(complete) => running.complete = complete,
        Err(Failure::Writer) => sh.abort.store(true, Ordering::SeqCst),
        Err(Failure::Engine(e)) => sh.fail(e),
    }
}

fn stopped<F: Fetch>(sh: &Shared<F>) -> bool {
    sh.ctl.stop.load(Ordering::SeqCst) != STOP_NONE || sh.abort.load(Ordering::SeqCst)
}

/// CRAWL-120: Eine Adresse, die die Sitzung beenden würde, wird nie abgerufen.
fn guarded<F: Fetch>(sh: &Shared<F>, address: &str) -> bool {
    let core = sh.lock_core();
    core.session_guard
        .as_ref()
        .is_some_and(|g| g.blocks(address))
}

/// Liefert, ob jedes offene Bild geprüft ist. Pause und Stopp lassen Bilder offen; vom Sitzungsschutz gesperrte Bilder
/// zählen nicht als offen, sie bekommen auch später kein Ergebnis.
async fn check_all<F: Fetch>(sh: &Arc<Shared<F>>, file: PathBuf) -> Result<bool, Failure> {
    // Checkpoint statt `flush`: Gelesen wird aus der Datei, und eine Senke darf bis zum Checkpoint sammeln (CRAWL-124).
    sh.writer.checkpoint().await?;
    let cx = Arc::new(Cx {
        store: Arc::new(Mutex::new(blocking(move || Store::open(&file)).await?)),
        hops: Mutex::default(),
    });
    let mut after = String::new();
    // Auch nach einem Wunsch wird weiter gelesen: Nur so steht fest, ob noch ein Bild offen ist.
    loop {
        let from = after.clone();
        let open = cx.read(move |s| s.open_images(&from)).await?;
        let Some(last) = open.last() else {
            return Ok(true);
        };
        after.clone_from(last);
        let mut open = open.into_iter();
        let mut set: JoinSet<Result<bool, Failure>> = JoinSet::new();
        let mut complete = true;
        loop {
            let threads = sh.ctl.threads.load(Ordering::SeqCst);
            let threads = threads.min(sh.ctl.memory_threads.load(Ordering::SeqCst));
            while set.len() < threads.max(1) as usize && !stopped(sh) {
                let Some(url) = open.next() else {
                    break;
                };
                let (sh, cx) = (Arc::clone(sh), Arc::clone(&cx));
                set.spawn(crate::heap(move || async move {
                    check_one(&sh, &cx, url).await
                }));
            }
            match set.join_next().await {
                None => break,
                Some(Ok(checked)) => complete &= checked?,
                Some(Err(e)) => {
                    return Err(Failure::Engine(EngineError::Join(format!(
                        "Prüfung der Social-Bilder: {e}"
                    ))))
                }
            }
        }
        complete &= open.all(|url| guarded(sh, &url));
        // Danach stehen die Ergebnisse in der Datei; im Speicher bleiben nur Ziele von Weiterleitungen.
        sh.writer.checkpoint().await?;
        if !complete {
            return Ok(false);
        }
        cx.lock_hops().retain(|_, h| h.redirected);
    }
}

/// Liefert `false`, wenn das Bild wegen Pause oder Stopp offen bleibt.
async fn check_one<F: Fetch>(
    sh: &Arc<Shared<F>>,
    cx: &Cx,
    address: String,
) -> Result<bool, Failure> {
    let mut url = address.clone();
    let mut hops = 0;
    let answer = loop {
        let hop = match cx.hop(sh, &url, hops > 0).await {
            Ok(hop) => hop,
            Err(Halt::Interrupted) => return Ok(false),
            Err(Halt::Guarded) => return Ok(true),
            Err(Halt::Failed(e)) => return Err(e),
        };
        match hop.redirect {
            Some(target) if hops < sh.cfg.limits.max_redirects => {
                hops += 1;
                url = target;
            }
            _ => break hop.answer,
        }
    };
    let mut batch = WriteBatch::default();
    batch.social_images.push(SocialImageWrite {
        url: address,
        final_url: answer.final_url.unwrap_or(url),
        status_code: answer.status_code,
        status: answer.status,
        content_type: answer.content_type,
        format: answer.format,
        size_bytes: answer.size_bytes,
        dimensions: answer.dimensions,
        fetched_at: answer.fetched_at,
    });
    sh.writer.send(batch).await?;
    Ok(true)
}

/// Warum ein Bild ohne Ergebnis bleibt.
enum Halt {
    /// Pause oder Stopp: Das Bild bleibt offen.
    Interrupted,
    /// Sitzungsschutz (CRAWL-120): Das Bild bekommt nie ein Ergebnis.
    Guarded,
    Failed(Failure),
}

impl From<Failure> for Halt {
    fn from(e: Failure) -> Self {
        Halt::Failed(e)
    }
}

/// Antwort einer Adresse.
#[derive(Debug, Clone, PartialEq)]
struct Answer {
    /// Abweichende Endadresse einer schon geprüften Weiterleitungskette.
    final_url: Option<String>,
    status_code: u16,
    status: String,
    content_type: Option<String>,
    format: Option<String>,
    size_bytes: Option<u64>,
    dimensions: Option<(u32, u32)>,
    fetched_at: Timestamp,
}

#[derive(Debug, Clone)]
struct Hop {
    answer: Answer,
    /// Ziel, wenn die Antwort weiterleitet.
    redirect: Option<String>,
}

#[derive(Default)]
struct HopEntry {
    cell: Arc<OnceCell<Hop>>,
    /// Als Ziel einer Weiterleitung erreicht: kann in einem späteren Abschnitt wieder vorkommen.
    redirected: bool,
}

struct Cx {
    store: Arc<Mutex<Store>>,
    hops: Mutex<HashMap<String, HopEntry>>,
}

impl Cx {
    fn lock_hops(&self) -> std::sync::MutexGuard<'_, HashMap<String, HopEntry>> {
        self.hops.lock().unwrap_or_else(|p| p.into_inner())
    }

    async fn read<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
    ) -> Result<T, Failure> {
        let store = Arc::clone(&self.store);
        blocking(move || f(&store.lock().unwrap_or_else(|p| p.into_inner()))).await
    }

    /// Antwort einer Adresse: aus dem Crawl, sonst durch einen Abruf; gleichzeitige Anfragen teilen sich ihn.
    async fn hop<F: Fetch>(
        &self,
        sh: &Arc<Shared<F>>,
        url: &str,
        redirected: bool,
    ) -> Result<Hop, Halt> {
        let cell = {
            let mut hops = self.lock_hops();
            let entry = hops.entry(url.to_string()).or_default();
            entry.redirected |= redirected;
            Arc::clone(&entry.cell)
        };
        cell.get_or_try_init(|| async {
            let address = url.to_string();
            if let Some(known) = self.read(move |s| s.known(&address)).await? {
                return Ok(known);
            }
            crate::heap(|| fetch(sh, url)).await
        })
        .await
        .cloned()
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, StoreError> + Send + 'static,
) -> Result<T, Failure> {
    match tokio::task::spawn_blocking(f).await {
        Ok(result) => result.map_err(|e| Failure::Engine(EngineError::Store(e))),
        Err(e) => Err(Failure::Engine(EngineError::Join(e.to_string()))),
    }
}

/// Zweck eines Bildabrufs nach der Zugehörigkeitsregel des Crawls für Ressourcen: Außerhalb der Crawl-Domain gilt
/// `External`, damit eigene Header und `Accept-Language` nicht an fremde Hosts gehen (CRAWL-115).
fn purpose<F: Fetch>(sh: &Shared<F>, url: &Url) -> FetchPurpose {
    let norm = crate::fragments::normalize(url, sh.cfg.advanced.crawl_fragments);
    if sh.scope.classify(&norm) == ScopeClass::Internal {
        FetchPurpose::Resource
    } else {
        FetchPurpose::External
    }
}

/// Abrufer für die robots.txt eines Bild-Hosts: Auch sie bekommt außerhalb der Crawl-Domain keine eigenen Header, je
/// Sprung ihrer Weiterleitungen (CRAWL-115). Beim Fortsetzen gespeicherte Dateien gelten weiter und werden nicht abgerufen.
struct RobotsFetcher<F: Fetch>(Arc<Shared<F>>);

impl<F: Fetch> Fetch for RobotsFetcher<F> {
    fn fetch(
        &self,
        mut req: FetchRequest,
    ) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        if purpose(&self.0, &req.url) == FetchPurpose::External
            && !self.0.fetcher.has_stored_robots(&req.url)
        {
            req.purpose = FetchPurpose::External;
        }
        self.0.fetcher.fetch(req)
    }
}

/// Eine Adresse nach den Regeln des Crawls abrufen (Ablauf wie `worker::run_item`).
async fn fetch<F: Fetch>(sh: &Arc<Shared<F>>, address: &str) -> Result<Hop, Halt> {
    let url = Url::parse(address)
        .map_err(|e| Failure::Engine(EngineError::Invalid(format!("Social-Bild: {e}"))))?;
    let halt = || {
        if stopped(sh) {
            Err(Halt::Interrupted)
        } else {
            Ok(())
        }
    };
    if guarded(sh, address) {
        return Err(Halt::Guarded);
    }
    let cookies = sh.lock_core().session_jar(0);
    let purpose = purpose(sh, &url);
    let robots = RobotsFetcher(Arc::clone(sh));
    let mut attempt = 0;
    loop {
        let wait = {
            let _host = sh.host_pacer.acquire(&url).await;
            halt()?;
            // Zielschutz vor robots.txt, damit auch deren Abruf nie an eine gesperrte Adresse geht; danach noch einmal,
            // weil sich die Auflösung des Namens geändert haben kann.
            if let Some(denied) = sh.fetcher.target_denial(&url).await {
                return Ok(hop_of(sh, &url, &denied));
            }
            let decision = crate::heap(|| sh.gate.check(&robots, &url)).await.decision;
            halt()?;
            if let Some(denied) = sh.fetcher.target_denial(&url).await {
                return Ok(hop_of(sh, &url, &denied));
            }
            if let RobotsDecision::Blocked { unreachable, .. } = decision {
                let reason = if unreachable {
                    NoResponseReason::BlockedByRobotsUnreachable
                } else {
                    NoResponseReason::BlockedByRobots
                };
                return Ok(no_response(reason, sh.clock.now()));
            }
            let delay = sh.gate.crawl_delay(&url.origin().ascii_serialization());
            sh.host_pacer
                .before_fetch(&url, delay, &sh.cfg, &*sh.clock)
                .await;
            halt()?;
            let start_delay = sh.fetcher.start_delay();
            if !start_delay.is_zero() {
                sh.host_pacer.sleep_unless_cancelled(start_delay).await;
                halt()?;
            }
            let max = sh.cfg.social.image_max_bytes;
            let result = sh
                .fetcher
                .fetch(FetchRequest {
                    url: url.clone(),
                    purpose,
                    cookies: cookies.clone(),
                    max_body_bytes: max,
                    attempt,
                    body_limit: BodyLimit {
                        max_decoded_bytes: max,
                        abort_media_after: Some(64 * 1024),
                    },
                })
                .await;
            sh.host_pacer.on_result(&url, &result, &sh.cfg, &*sh.clock);
            match retry::decide(&result, attempt, &sh.cfg) {
                RetryDecision::Done => return Ok(hop_of(sh, &url, &result)),
                RetryDecision::RetryAfter(wait) => wait,
            }
        };
        attempt += 1;
        sh.host_pacer.sleep_unless_cancelled(wait).await;
        halt()?;
    }
}

fn no_response(reason: NoResponseReason, at: Timestamp) -> Hop {
    Hop {
        answer: Answer {
            final_url: None,
            status_code: 0,
            status: reason.status_text().to_string(),
            content_type: None,
            format: None,
            size_bytes: None,
            dimensions: None,
            fetched_at: at,
        },
        redirect: None,
    }
}

fn hop_of<F: Fetch>(sh: &Shared<F>, url: &Url, result: &FetchResult) -> Hop {
    let r = match &result.outcome {
        FetchOutcome::NoResponse { reason, .. } => return no_response(*reason, result.started_at),
        FetchOutcome::Response(r) => r,
    };
    let redirect = redirect::is_redirect_status(r.status)
        .then(|| redirect::http_target(url, &r.headers))
        .flatten()
        .map(|t| t.target.encoded);
    let content_type = r.header("content-type").map(str::to_string);
    // Eine Fehlerseite oder defekte Kompression sagt nichts über das Bild.
    let header = (r.status == 200 && r.decode_error.is_none())
        .then(|| os_parse::images::image_header(&r.body))
        .flatten();
    let size = if r.truncated {
        // Ohne `Content-Length` steht nur fest, dass die Grenze überschritten ist.
        let over = sh.cfg.social.image_max_bytes.saturating_add(1);
        r.untruncated_bytes.unwrap_or(over).max(over)
    } else {
        r.size_bytes
    };
    Hop {
        answer: Answer {
            final_url: None,
            status_code: r.status,
            status: r.status_text.clone(),
            format: header
                .map(|h| h.format)
                .or_else(|| os_parse::images::declared_format(content_type.as_deref()))
                .filter(|_| r.status == 200)
                .map(str::to_string),
            content_type,
            size_bytes: Some(size),
            dimensions: header.and_then(|h| h.dimensions),
            fetched_at: result.started_at,
        },
        redirect,
    }
}

/// Lesezugriff auf die Crawl-Datei.
struct Store(CrawlFile);

impl Store {
    fn open(path: &Path) -> Result<Self, StoreError> {
        CrawlFile::open(path, OpenMode::ReadOnly).map(Store)
    }

    /// Die nächsten offenen Bild-URLs nach `after`: je Seite der Grundmenge (TECH-320) das erste `og:image` und das erste
    /// `twitter:image`.
    fn open_images(&self, after: &str) -> Result<Vec<String>, StoreError> {
        let mut stmt = self.0.conn().prepare_cached(
            "SELECT DISTINCT t.url FROM social_tags t JOIN urls u ON u.id = t.page_id \
             WHERE t.url IS NOT NULL AND t.url > ?1 AND t.property IN ('og:image', 'twitter:image') \
               AND u.is_internal = 1 AND u.content_class = 'HTML' AND u.status_code = 200 \
               AND NOT EXISTS (SELECT 1 FROM social_tags e WHERE e.page_id = t.page_id \
                 AND e.property = t.property AND e.position < t.position) \
               AND NOT EXISTS (SELECT 1 FROM social_images s WHERE s.url = t.url) \
             ORDER BY t.url LIMIT ?2",
        )?;
        let rows = stmt.query_map((after, PAGE as i64), |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Antwort, die diese Prüfung oder der Crawl selbst schon hat.
    fn known(&self, url: &str) -> Result<Option<Hop>, StoreError> {
        let conn = self.0.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT final_url, status_code, status, content_type, format, size_bytes, width, height, fetched_at \
             FROM social_images WHERE url = ?1",
        )?;
        if let Some(r) = stmt.query([url])?.next()? {
            let (width, height): (Option<u32>, Option<u32>) = (r.get(6)?, r.get(7)?);
            return Ok(Some(Hop {
                answer: Answer {
                    final_url: r.get(0)?,
                    status_code: r.get::<_, Option<u16>>(1)?.unwrap_or(0),
                    status: r.get(2)?,
                    content_type: r.get(3)?,
                    format: r.get(4)?,
                    size_bytes: size(r.get(5)?),
                    dimensions: width.zip(height),
                    fetched_at: timestamp(&r.get::<_, String>(8)?),
                },
                redirect: None,
            }));
        }
        let mut stmt = conn.prepare_cached(
            "SELECT u.status_code, u.status, u.content_type, u.size_bytes, t.url, \
               (SELECT e.v_text FROM url_ext e WHERE e.url_id = u.id AND e.key = 'social.image_header'), u.crawl_timestamp \
             FROM urls u LEFT JOIN urls t ON t.id = u.redirect_target_id \
             WHERE u.url = ?1 AND u.status_code IS NOT NULL AND u.crawl_timestamp IS NOT NULL",
        )?;
        let mut rows = stmt.query([url])?;
        let Some(r) = rows.next()? else {
            return Ok(None);
        };
        let status_code: u16 = r.get(0)?;
        let content_type: Option<String> = r.get(2)?;
        let header: Option<String> = r.get(5)?;
        let header = header
            .as_deref()
            .and_then(os_parse::images::parse_header_fact);
        Ok(Some(Hop {
            redirect: r
                .get::<_, Option<String>>(4)?
                .filter(|_| redirect::is_redirect_status(status_code)),
            answer: Answer {
                final_url: None,
                status_code,
                status: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                format: header
                    .map(|h| h.format)
                    .or_else(|| os_parse::images::declared_format(content_type.as_deref()))
                    .filter(|_| status_code == 200)
                    .map(str::to_string),
                content_type,
                // 0 steht hier für „nicht erfasst“ (`extraction.page_size` aus) oder „keine Antwort“.
                size_bytes: size(r.get(3)?).filter(|n| *n > 0),
                dimensions: header.and_then(|h| h.dimensions),
                fetched_at: timestamp(&r.get::<_, String>(6)?),
            },
        }))
    }
}

fn size(value: Option<i64>) -> Option<u64> {
    value.and_then(|n| u64::try_from(n).ok())
}

fn timestamp(text: &str) -> Timestamp {
    Timestamp::from_db(text).unwrap_or(Timestamp::from_unix_millis(0))
}

#[cfg(test)]
mod pause_tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::time::Duration;

    use os_model::{CrawlState, EndReason, Progress};
    use tokio::sync::watch;

    use super::*;
    use crate::testing::{test_deps, SimFetcher, SimSite};
    use crate::worker::{Control, STOP_PAUSE, STOP_STOP};
    use crate::{resume_crawl, start_crawl, CrawlRequest, CrawlSource, CrawlSummary, EngineDeps};

    const IMAGES: [&str; 3] = [
        "https://site.test/1.png",
        "https://site.test/2.png",
        "https://site.test/3.png",
    ];

    /// Wann der Wunsch eintrifft.
    #[derive(Clone, Copy, PartialEq)]
    enum At {
        /// Während der Prüfung dieses Bildes, die Antwort ist da; sein Ergebnis wird noch gespeichert.
        Fetch(usize),
        /// Unmittelbar vor dem Abruf dieses Bildes; er beginnt nicht mehr.
        Before(usize),
    }

    /// Setzt den Wunsch während der Bildprüfung, ohne die Steuerschleife zu wecken: Sie liest ihn erst, wenn die Prüfung
    /// zu Ende ist, wie lange deren Schreiben und Lesen auch dauert. Dafür steht die Uhr von tokio vom Wunsch bis zum Ende
    /// der Steuerschleife, und mit ihr jeder Takt; dann weckt nur noch die beendete Prüfung.
    struct Interrupting {
        inner: Arc<SimFetcher>,
        at: At,
        request: u8,
        crawl: Mutex<Option<(Arc<Control>, watch::Receiver<Progress>)>>,
    }

    impl Interrupting {
        async fn interrupt(&self) {
            let (control, mut progress) = loop {
                let crawl = self.crawl.lock().unwrap().clone();
                match crawl {
                    Some(crawl) => break crawl,
                    None => tokio::time::sleep(Duration::from_millis(1)).await,
                }
            };
            // Eine angehaltene Uhr springt sonst zum nächsten Takt, sobald nichts zu tun ist; eine laufende Blocking-Aufgabe
            // verhindert das (Doku zu `tokio::time::pause`).
            tokio::time::pause();
            let (release, held) = std::sync::mpsc::channel::<()>();
            tokio::task::spawn_blocking(move || {
                let _ = held.recv();
            });
            // Die Steuerschleife holt schon fällige Takte nach und wartet wieder: `yield_now` kehrt erst zurück, wenn keine
            // andere Aufgabe mehr bereit ist.
            control.notify.notify_one();
            for _ in 0..3 {
                tokio::task::yield_now().await;
            }
            progress.mark_unchanged();
            control.stop.store(self.request, Ordering::SeqCst);
            // Ohne Takt meldet die Steuerschleife den Fortschritt erst wieder, wenn das Ende feststeht.
            tokio::spawn(async move {
                let _ = progress.changed().await;
                tokio::time::resume();
                drop(release);
            });
        }
    }

    impl Fetch for Interrupting {
        fn target_denial<'a>(
            &'a self,
            url: &'a Url,
        ) -> Pin<Box<dyn Future<Output = Option<FetchResult>> + Send + 'a>> {
            Box::pin(async move {
                if matches!(self.at, At::Before(n) if IMAGES[n] == url.as_str()) {
                    self.interrupt().await;
                }
                None
            })
        }

        fn fetch(
            &self,
            req: FetchRequest,
        ) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
            Box::pin(async move {
                let interrupt = matches!(self.at, At::Fetch(n) if IMAGES[n] == req.url.as_str());
                let result = self.inner.fetch(req).await;
                if interrupt {
                    self.interrupt().await;
                }
                result
            })
        }
    }

    struct Run {
        summary: CrawlSummary,
        fetcher: Arc<SimFetcher>,
        file: PathBuf,
        _dir: tempfile::TempDir,
    }

    impl Run {
        fn counts(&self) -> [usize; 3] {
            IMAGES.map(|url| self.fetcher.count(url))
        }

        fn stored(&self) -> i64 {
            CrawlFile::open(&self.file, OpenMode::ReadOnly)
                .unwrap()
                .conn()
                .query_row("SELECT COUNT(*) FROM social_images", [], |r| r.get(0))
                .unwrap()
        }
    }

    /// Drei Seiten mit je einem Bild, ein Thread.
    async fn crawl(at: At, request: u8, cfg: CrawlConfig, deps: EngineDeps) -> Run {
        let mut site = SimSite::new().page(
            "https://site.test/",
            "<a href=\"/1.html\">1</a><a href=\"/2.html\">2</a><a href=\"/3.html\">3</a>",
        );
        for (n, image) in (1..).zip(IMAGES) {
            site = site
                .page(
                    &format!("https://site.test/{n}.html"),
                    &format!("<head><meta property=\"og:image\" content=\"{image}\"></head>"),
                )
                .asset(image, "image/png", "PNG");
        }
        let inner = SimFetcher::new(site);
        let fetcher = Arc::new(Interrupting {
            inner: Arc::clone(&inner),
            at,
            request,
            crawl: Mutex::default(),
        });
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("crawl.ospider");
        let mut config = cfg;
        config.speed.threads = 1;
        let handle = start_crawl(
            Arc::clone(&fetcher),
            CrawlRequest {
                config,
                source: CrawlSource::Spider {
                    start_url: "https://site.test/".into(),
                },
                file: file.clone(),
                project: "social".into(),
                name: "social".into(),
            },
            deps,
        )
        .await
        .unwrap();
        *fetcher.crawl.lock().unwrap() = Some((handle.control(), handle.watch()));
        Run {
            summary: handle.wait().await.unwrap(),
            fetcher: inner,
            file,
            _dir: dir,
        }
    }

    // spec: TECH-323, CRAWL-126
    #[tokio::test]
    async fn a_check_that_ends_by_a_pause_leaves_the_crawl_paused_and_resumable() {
        for (at, before) in [
            (At::Fetch(0), [1, 0, 0]),
            (At::Before(1), [1, 0, 0]),
            // Nur das zuletzt begonnene Bild bleibt offen.
            (At::Before(2), [1, 1, 0]),
        ] {
            let run = crawl(at, STOP_PAUSE, CrawlConfig::default(), test_deps()).await;
            assert_eq!(run.summary.state, CrawlState::Paused);
            assert_eq!(run.counts(), before);

            let resumed = resume_crawl(
                Arc::clone(&run.fetcher),
                run.file.clone(),
                None,
                test_deps(),
            )
            .await
            .unwrap()
            .wait()
            .await
            .unwrap();
            assert_eq!(resumed.state, CrawlState::Completed);
            assert_eq!(resumed.end_reason, Some(EndReason::QueueEmpty));
            assert_eq!(run.counts(), [1, 1, 1], "jedes Bild genau einmal");
            assert_eq!(run.stored(), 3);
        }
    }

    // spec: TECH-323, CRAWL-130
    #[tokio::test]
    async fn a_check_that_ends_by_a_stop_is_no_natural_end() {
        let run = crawl(At::Fetch(0), STOP_STOP, CrawlConfig::default(), test_deps()).await;
        assert_eq!(run.summary.state, CrawlState::Completed);
        assert_eq!(run.summary.end_reason, Some(EndReason::Stopped));
        assert_eq!(run.counts(), [1, 0, 0]);
    }

    // spec: TECH-323, CRAWL-130
    #[tokio::test]
    async fn a_pause_during_the_last_image_does_not_change_the_end() {
        let run = crawl(
            At::Fetch(2),
            STOP_PAUSE,
            CrawlConfig::default(),
            test_deps(),
        )
        .await;
        assert_eq!(run.summary.state, CrawlState::Completed);
        assert_eq!(run.summary.end_reason, Some(EndReason::QueueEmpty));
        assert_eq!(run.stored(), 3);
    }

    // spec: TECH-323, CRAWL-120
    #[tokio::test]
    async fn an_image_blocked_by_the_session_guard_does_not_keep_the_crawl_open() {
        // Das gesperrte Bild ist beim Wunsch noch nicht an der Reihe.
        let secrets = os_fetch::secrets::MemorySecretStore::new();
        secrets.set(
            "form-session/fixture",
            r#"{"finalUrl":"https://site.test/","cookies":[],"storage":[]}"#,
        );
        let mut deps = test_deps();
        deps.secrets = Arc::new(secrets);
        let mut cfg = CrawlConfig::default();
        cfg.auth.form = vec![os_model::config::FormLogin {
            login_url: "https://site.test/login".into(),
            profile: Some("fixture".into()),
            ..Default::default()
        }];
        cfg.auth.session_guard = vec![regex_literal(IMAGES[2])];
        let run = crawl(At::Fetch(1), STOP_PAUSE, cfg, deps).await;
        assert_eq!(run.summary.state, CrawlState::Completed);
        assert_eq!(run.summary.end_reason, Some(EndReason::QueueEmpty));
        assert_eq!(run.counts(), [1, 1, 0]);
        assert_eq!(run.stored(), 2);
    }

    fn regex_literal(url: &str) -> String {
        url.replace('.', "\\.")
    }
}

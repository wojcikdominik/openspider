//! Bilder für KI-Läufe (08 AI-026, M4-BILD): Einträge aus der Crawl-Datei ([`load_images`]) und der Lader
//! ([`CrawlImageLoader`]), der jedes Bild unmittelbar vor dem KI-Request nach den Regeln des Crawls neu lädt.
//!
//! * **Konfiguration des Crawls** ([`ImageFetchPlan`]): User-Agent, eigene Header, Proxy, Host-Auflösung, Zeitlimit,
//!   Wiederholungen ([`crate::retry`]) und höchstens so viele Weiterleitungen wie CRAWL-072; jedes Ziel wird einzeln geprüft.
//! * **robots.txt** im Modus des Crawls, je Ursprung einmal pro Lader frisch (ein Lader gilt für einen KI-Lauf).
//! * **Tempo:** eine gemeinsame Grenze „URLs je Sekunde“ über alle Abrufe (robots.txt eingeschlossen), je Host höchstens
//!   zwei gleichzeitige Abrufe, Crawl-delay und Drosselung über [`HostPacer`].
//! * **Anmeldung:** Basic, Digest und Sitzung des Crawls nur an interne Ursprünge des Crawls. Fremde Hosts laufen über
//!   einen eigenen Abrufer ohne Anmeldung, Cookies und eigene Header. Fehlt eine Anmeldung oder ist ihre Sitzung abgelaufen
//!   (CRAWL-120), wird der Host nicht abgerufen (`auth`).
//! * **Zielschutz** (OUT-275): Der Aufrufer liefert die Abrufer; ein mit `block` begonnener Crawl verlangt geschützte.
//! * Bytes stehen nur im Arbeitsspeicher. Wird die Zukunft eines Abrufs verworfen, enden Abruf und Wartezeiten sofort.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use os_fetch::guard::PrivateTargets;
use os_fetch::rate::RateLimiter;
use os_fetch::robots::{RobotsDecision, RobotsGate, RobotsGateConfig};
use os_fetch::{
    BodyLimit, CookieJar, Fetch, FetchConfig, FetchOutcome, FetchPurpose, FetchRequest,
    FetchResult, SecretStore,
};
use os_model::ai::hook::{
    ImageAiFields, ImageBytes, ImageLoad, ImageLoadError, ImageLoader, PageAiFields, RunImages,
    IMAGE_MAX_BYTES,
};
use os_model::{Clock, CrawlConfig, NoResponseReason};
use os_store::{CrawlFile, OpenMode, StoreError};
use os_url::{RuleDecision, RuleSet};
use tokio::sync::Semaphore;
use url::Url;

use crate::error::EngineError;
use crate::host_pace::HostPacer;
use crate::redirect;
use crate::retry::{self, RetryDecision};

/// Höchstens so viele gleichzeitige Bildabrufe je Host (AI-026).
const MAX_PER_HOST: u32 = 2;
/// Höchstens so viele Bilder zugleich (AI-026); mehr hält der Laufrahmen nicht.
const MAX_PARALLEL: usize = 4;

/// Einträge je eindeutigem Paar (Bild-URL, normalisierter Alt-Text) mit mindestens einer `<img>`-Instanz (Grundmenge der
/// Filter ONPAGE-175 bis 177), intern und extern. Kontext, Titel und Sprache stammen von der Seite mit der alphabetisch
/// kleinsten Adresse unter den Einbindungen des Paars. `pages` sind die Eingabefelder aus
/// [`crate::ai_input::load_pages`] (Quelle des Bildkontexts, AI-032).
pub fn load_images(path: &Path, pages: &[PageAiFields]) -> Result<Vec<ImageAiFields>, StoreError> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
    let by_id: HashMap<i64, &PageAiFields> = pages.iter().map(|p| (p.url_id, p)).collect();
    let mut stmt = file.conn().prepare(
        "SELECT i.image_id, u.url, u.is_internal, u.status_code, u.content_type, \
         COALESCE(u.size_bytes, (SELECT CAST(h.value AS INTEGER) FROM http_headers h WHERE h.url_id = u.id \
           AND h.direction = 'response' AND lower(h.name) = 'content-length' LIMIT 1)), \
         COALESCE((SELECT v_int FROM url_ext WHERE url_id = u.id AND key = 'image.real_w'), i.real_w), \
         COALESCE((SELECT v_int FROM url_ext WHERE url_id = u.id AND key = 'image.real_h'), i.real_h), \
         CASE WHEN i.alt_present = 1 THEN COALESCE(i.alt, '') END, i.page_id, p.address, p.title_1 \
         FROM image_instances i JOIN urls u ON u.id = i.image_id JOIN urls p ON p.id = i.page_id \
         WHERE i.source IN ('img', 'srcset') ORDER BY i.image_id, p.address, i.position",
    )?;
    let mut out: Vec<ImageAiFields> = Vec::new();
    let mut index: BTreeMap<(i64, Option<String>), usize> = BTreeMap::new();
    let mut seen_pages: BTreeSet<(usize, i64)> = BTreeSet::new();
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let url_id: i64 = r.get(0)?;
        let alt = r
            .get::<_, Option<String>>(8)?
            .map(|a| os_parse::text::normalize_ws(&a));
        let page_id: i64 = r.get(9)?;
        let page = by_id.get(&page_id);
        let entry = match index.get(&(url_id, alt.clone())) {
            Some(&i) => i,
            None => {
                let edge = |i: usize| -> Result<Option<u32>, StoreError> {
                    Ok(r.get::<_, Option<i64>>(i)?
                        .and_then(|n| u32::try_from(n).ok())
                        .filter(|n| *n > 0))
                };
                let url: String = r.get(1)?;
                out.push(ImageAiFields {
                    url_id,
                    internal: r.get(2)?,
                    status_code: r
                        .get::<_, Option<i64>>(3)?
                        .and_then(|s| u16::try_from(s).ok()),
                    content_type: r
                        .get::<_, Option<String>>(4)?
                        .map(|t| t.to_ascii_lowercase()),
                    size_bytes: r
                        .get::<_, Option<i64>>(5)?
                        .and_then(|n| u64::try_from(n).ok()),
                    dimensions: edge(6)?.zip(edge(7)?),
                    context: None,
                    page_url: r.get(10)?,
                    page_title: page
                        .and_then(|p| p.title.clone())
                        .or(r.get::<_, Option<String>>(11)?),
                    page_lang: page.and_then(|p| p.html_lang.clone()),
                    pages: 0,
                    page_ids: Vec::new(),
                    alt: alt.clone(),
                    url,
                });
                index.insert((url_id, alt.clone()), out.len() - 1);
                let new = out.len() - 1;
                out[new].context = page.and_then(|p| context_of(p, &out[new].url, alt.as_deref()));
                new
            }
        };
        if seen_pages.insert((entry, page_id)) {
            out[entry].pages += 1;
            out[entry].page_ids.push(page_id);
        }
    }
    Ok(out)
}

/// Wurde der Crawl mit `private_targets = block` begonnen (OUT-275)? Dann braucht der Lader geschützte Abrufer.
pub fn needs_protection(path: &Path) -> Result<bool, StoreError> {
    CrawlFile::open(path, OpenMode::ReadOnly)?.started_protected()
}

/// Bildkontext der passenden Einbindung auf der Seite.
fn context_of(page: &PageAiFields, url: &str, alt: Option<&str>) -> Option<String> {
    page.images
        .iter()
        .filter(|i| {
            i.alt
                .as_deref()
                .map(os_parse::text::normalize_ws)
                .as_deref()
                == alt
                && os_url::eq_for_compare(&i.src, url)
        })
        .find_map(|i| i.context.clone().filter(|c| !c.is_empty()))
}

/// Bilder eines KI-Laufs ohne Lader (Voranschlag); der Lauf setzt [`RunImages::loader`].
pub fn run_images(
    path: &Path,
    cfg: &CrawlConfig,
    pages: &[PageAiFields],
) -> Result<RunImages, StoreError> {
    Ok(RunImages {
        entries: load_images(path, pages)?,
        include_external: cfg.ai.images.include_external,
        loader: None,
    })
}

/// Abrufkonfigurationen aus der gespeicherten Konfiguration des Crawls. Der Aufrufer baut daraus zwei Abrufer (mit
/// Netzwerkeinstellungen und – bei `block` – Zielschutz) und übergibt sie an [`CrawlImageLoader::new`].
pub struct ImageFetchPlan {
    /// Interne Ursprünge: Anmeldung, eigene Header und Cookies des Crawls.
    pub internal: FetchConfig,
    /// Fremde Hosts: ohne Anmeldung, eigene Header und Cookies.
    pub external: FetchConfig,
    access: Access,
}

/// Anmeldung und Sitzung eines Laufs.
struct Access {
    jar: Option<Arc<CookieJar>>,
    /// Hosts, deren Anmeldung nicht mehr verfügbar ist.
    missing: BTreeSet<String>,
    /// Übernommene Formularsitzungen mit Ablaufdatum.
    sessions: Vec<Session>,
    /// Sitzungsschutz (CRAWL-120), nur bei aktiver Formularsitzung.
    session_rules: Option<RuleSet>,
}

/// Formularsitzung, die abläuft (CRAWL-120: sobald das früheste Ablaufdatum ihrer Cookies überschritten ist). Cookies ohne
/// Ablaufdatum gelten weiter; eine Sitzung nur aus solchen steht hier nicht.
struct Session {
    /// Unix-Sekunden.
    expires: i64,
    /// Betroffene Hosts: Host der Login-URL und die Domains der Cookies (mit führendem Punkt samt Unterdomains).
    domains: BTreeSet<String>,
}

impl Session {
    fn of(login_url: &str, captured: &os_render::login::CapturedSession) -> Option<Self> {
        let expires = captured.cookies.iter().filter_map(|c| c.expires).min()?;
        let login = Url::parse(login_url).ok().map(|u| host_key(&u));
        Some(Self {
            expires,
            domains: captured
                .cookies
                .iter()
                .map(|c| c.domain.to_ascii_lowercase())
                .chain(login)
                .filter(|d| !d.is_empty())
                .collect(),
        })
    }

    fn covers(&self, host: &str) -> bool {
        self.domains.iter().any(|d| match d.strip_prefix('.') {
            Some(base) => host == base || host.ends_with(d.as_str()),
            None => host == d,
        })
    }
}

impl Access {
    /// Ist die Anmeldung für diesen internen Host nicht (mehr) verfügbar?
    fn lost(&self, url: &Url, clock: &dyn Clock) -> bool {
        let host = host_key(url);
        if self.missing.contains(&host) {
            return true;
        }
        let now = clock.now().unix_millis() / 1000;
        self.sessions
            .iter()
            .any(|s| s.expires <= now && s.covers(&host))
    }
}

fn host_key(url: &Url) -> String {
    url.host_str().unwrap_or_default().to_ascii_lowercase()
}

impl ImageFetchPlan {
    /// `secrets` löst auch Formularsitzungen auf (`form-session/<Name>`,
    /// [`crate::EngineDeps::with_form_profile_dir`]). Eine fehlende Anmeldung ist kein Fehler: Ihre Hosts werden nicht
    /// abgerufen (`auth`), und es öffnet sich kein Anmeldedialog.
    ///
    /// # Errors
    /// Ungültige Abrufkonfiguration bzw. ungültiges Muster des Sitzungsschutzes.
    pub fn new(
        cfg: &CrawlConfig,
        secrets: &dyn SecretStore,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, EngineError> {
        let config = |cfg: &CrawlConfig| {
            FetchConfig::from_crawl_config(cfg, secrets, clock.clone())
                .map(|c| FetchConfig {
                    // Die Grenze gilt gemeinsam für beide Abrufer ([`CrawlImageLoader`]).
                    max_urls_per_sec: None,
                    max_body_bytes: IMAGE_MAX_BYTES,
                    ..c
                })
                .map_err(|e| EngineError::Invalid(e.to_string()))
        };
        let mut missing = BTreeSet::new();
        let mut note = |address: &str| {
            if let Ok(url) = Url::parse(address) {
                missing.insert(host_key(&url));
            }
        };
        let mut own = cfg.clone();
        own.auth.basic.retain(|b| {
            let known = secrets.get(&b.secret_ref).is_some();
            if !known {
                note(&b.prefix);
            }
            known
        });
        let mut jar = Arc::new(CookieJar::new());
        let mut sessions = Vec::new();
        let mut session = false;
        for form in &cfg.auth.form {
            let Some(name) = &form.profile else {
                continue;
            };
            session = true;
            match secrets
                .get(&format!("form-session/{name}"))
                .and_then(|s| serde_json::from_str(&s).ok())
            {
                Some(captured) => {
                    sessions.extend(Session::of(&form.login_url, &captured));
                    crate::session_guard::restore_cookies(&jar, &captured, clock.now());
                }
                None => note(&form.login_url),
            }
        }
        let session_rules = session
            .then(|| crate::session_guard::guard_rules(cfg))
            .transpose()?;
        let mut foreign = cfg.clone();
        foreign.auth = Default::default();
        foreign.http.headers.clear();
        foreign.http.accept_language = None; // CRAWL-116: gilt wie ein eigener Header
        foreign.advanced.cookies = os_model::CookieMode::None;
        let internal = config(&own)?;
        if internal.cookies == os_model::CookieMode::None {
            jar = Arc::default();
        }
        Ok(Self {
            external: config(&foreign)?,
            internal,
            access: Access {
                jar: Some(jar),
                missing,
                sessions,
                session_rules,
            },
        })
    }
}

/// Wählt je Ziel den Abrufer und hält die gemeinsame Grenze „URLs je Sekunde“ ein (auch für robots.txt).
struct Paced {
    internal: Arc<dyn Fetch>,
    external: Arc<dyn Fetch>,
    origins: BTreeSet<String>,
    limiter: Option<RateLimiter>,
}

impl Paced {
    fn is_internal(&self, url: &Url) -> bool {
        self.origins.contains(&url.origin().ascii_serialization())
    }
    fn of(&self, url: &Url) -> &Arc<dyn Fetch> {
        if self.is_internal(url) {
            &self.internal
        } else {
            &self.external
        }
    }
}

impl Fetch for Paced {
    fn target_denial<'a>(
        &'a self,
        url: &'a Url,
    ) -> Pin<Box<dyn std::future::Future<Output = Option<FetchResult>> + Send + 'a>> {
        self.of(url).target_denial(url)
    }

    fn fetch(
        &self,
        req: FetchRequest,
    ) -> Pin<Box<dyn std::future::Future<Output = FetchResult> + Send + '_>> {
        Box::pin(async move {
            if let Some(limiter) = &self.limiter {
                limiter.acquire().await;
            }
            self.of(&req.url).clone().fetch(req).await
        })
    }
}

/// Lader eines KI-Laufs ([`ImageLoader`]).
pub struct CrawlImageLoader {
    cfg: CrawlConfig,
    clock: Arc<dyn Clock>,
    fetch: Paced,
    access: Access,
    robots: RobotsGate,
    pacer: HostPacer,
    slots: Semaphore,
}

impl std::fmt::Debug for CrawlImageLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrawlImageLoader").finish_non_exhaustive()
    }
}

impl CrawlImageLoader {
    /// Lader für die Crawl-Datei `path` mit den aus `plan` gebauten Abrufern. `plan` geht dabei auf.
    ///
    /// # Errors
    /// [`EngineError::PrivateTargetsRequired`], wenn der Crawl mit `private_targets = block` begonnen wurde und einer der
    /// Abrufer private Ziele nicht sperrt (OUT-275, Klärung 7); sonst Fehler der Crawl-Datei bzw. der Konfiguration.
    pub fn new(
        path: &Path,
        cfg: &CrawlConfig,
        plan: ImageFetchPlan,
        internal: Arc<dyn Fetch>,
        external: Arc<dyn Fetch>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, EngineError> {
        let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
        if file.started_protected()?
            && [&internal, &external].iter().any(|f| {
                !matches!(
                    f.target_protection(),
                    os_fetch::guard::TargetProtection::Guarded {
                        private_targets: PrivateTargets::Block,
                        ..
                    }
                )
            })
        {
            return Err(EngineError::PrivateTargetsRequired);
        }
        let mut stmt = file
            .conn()
            .prepare("SELECT DISTINCT url FROM urls WHERE is_internal = 1")
            .map_err(StoreError::from)?;
        let mut origins = BTreeSet::new();
        let mut rows = stmt.query([]).map_err(StoreError::from)?;
        while let Some(row) = rows.next().map_err(StoreError::from)? {
            let address: String = row.get(0).map_err(StoreError::from)?;
            if let Ok(url) = Url::parse(&address) {
                origins.insert(url.origin().ascii_serialization());
            }
        }
        let limiter = cfg
            .speed
            .max_urls_per_sec
            .map(|rate| RateLimiter::new(rate, clock.clone()))
            .transpose()
            .map_err(EngineError::Invalid)?;
        let threads = cfg.speed.threads.max(1);
        let pacer = HostPacer::new(Some(
            cfg.speed
                .max_per_host
                .filter(|n| *n > 0)
                .unwrap_or(threads)
                .min(threads)
                .min(MAX_PER_HOST),
        ));
        pacer.configure(cfg);
        Ok(Self {
            robots: RobotsGate::new(RobotsGateConfig::from_crawl_config(cfg)),
            pacer,
            slots: Semaphore::new(MAX_PARALLEL.min(threads as usize)),
            fetch: Paced {
                internal,
                external,
                origins,
                limiter,
            },
            access: plan.access,
            cfg: cfg.clone(),
            clock,
        })
    }

    /// Darf dieses Ziel (Bild oder Weiterleitungsziel) abgerufen werden? Zielschutz vor robots.txt, damit auch deren
    /// Abruf nie an eine gesperrte Adresse geht.
    /// `foreign`: Fremde Hosts sind für diesen Abruf erlaubt.
    /// `redirected`: Ziel einer Weiterleitung, nicht die Bildadresse selbst.
    async fn check(
        &self,
        url: &Url,
        foreign: bool,
        redirected: bool,
    ) -> Result<(), ImageLoadError> {
        if self.fetch.is_internal(url) {
            if self.access.lost(url, &*self.clock) {
                return Err(ImageLoadError::Auth);
            }
            // CRAWL-120: Eine Adresse, die die Sitzung beenden würde, wird nie abgerufen.
            if self
                .access
                .session_rules
                .as_ref()
                .is_some_and(|r| matches!(r.decide(url.as_str()), RuleDecision::Excluded(_)))
            {
                return Err(if redirected {
                    ImageLoadError::Redirects
                } else {
                    ImageLoadError::Auth
                });
            }
        } else if !(foreign && self.cfg.ai.images.include_external) {
            // Fremder Host ohne „Externe Bilder einbeziehen“ oder ohne Einwilligung: kein Abruf dort, auch keine robots.txt.
            return Err(ImageLoadError::Redirects);
        }
        if self.fetch.target_denial(url).await.is_some() {
            return Err(ImageLoadError::PrivateTarget);
        }
        match self.robots.check(&self.fetch, url).await.decision {
            RobotsDecision::Blocked { .. } => Err(ImageLoadError::Robots),
            RobotsDecision::Allowed | RobotsDecision::ReportOnly { .. } => Ok(()),
        }
    }

    /// Ein Ziel mit allen Wiederholungen (CRAWL-096, CRAWL-097). Läuft die Anmeldung während einer Wartezeit ab, geht
    /// kein weiterer Abruf hinaus.
    async fn fetch_target(&self, url: &Url) -> Result<FetchResult, ImageLoadError> {
        let delay = self.robots.crawl_delay(&url.origin().ascii_serialization());
        let cookies = if self.fetch.is_internal(url) {
            self.access.jar.clone()
        } else {
            None
        };
        let mut attempt = 0;
        loop {
            let result = {
                let _permit = self.pacer.acquire(url).await;
                self.pacer
                    .before_fetch(url, delay, &self.cfg, &*self.clock)
                    .await;
                if self.fetch.is_internal(url) && self.access.lost(url, &*self.clock) {
                    return Err(ImageLoadError::Auth);
                }
                let result = self
                    .fetch
                    .fetch(FetchRequest {
                        url: url.clone(),
                        purpose: FetchPurpose::Resource,
                        cookies: cookies.clone(),
                        max_body_bytes: IMAGE_MAX_BYTES,
                        attempt,
                        body_limit: BodyLimit {
                            max_decoded_bytes: IMAGE_MAX_BYTES,
                            abort_media_after: None,
                        },
                    })
                    .await;
                self.pacer.on_result(url, &result, &self.cfg, &*self.clock);
                result
            };
            match retry::decide(&result, attempt, &self.cfg) {
                RetryDecision::Done => return Ok(result),
                RetryDecision::RetryAfter(wait) => {
                    attempt += 1;
                    tokio::time::sleep(wait).await;
                }
            }
        }
    }

    async fn load_image(
        &self,
        address: &str,
        foreign_redirects: bool,
    ) -> Result<ImageBytes, ImageLoadError> {
        let _slot = self
            .slots
            .acquire()
            .await
            .map_err(|_| ImageLoadError::Connection)?;
        let mut url = Url::parse(address).map_err(|_| ImageLoadError::Connection)?;
        // Ein externes Bild ist schon als solches freigegeben; ein internes braucht dafür die Zusage des Aufrufers.
        let foreign = foreign_redirects || !self.fetch.is_internal(&url);
        let mut hops = 0;
        loop {
            self.check(&url, foreign, hops > 0).await?;
            let response = match self.fetch_target(&url).await?.outcome {
                FetchOutcome::Response(r) => r,
                FetchOutcome::NoResponse { reason, .. } => {
                    return Err(match reason {
                        NoResponseReason::BlockedPrivateTarget => ImageLoadError::PrivateTarget,
                        NoResponseReason::ConnectionTimeout | NoResponseReason::ResponseTimeout => {
                            ImageLoadError::Timeout
                        }
                        _ => ImageLoadError::Connection,
                    })
                }
            };
            if redirect::is_redirect_status(response.status) {
                let Some(target) = redirect::http_target(&url, &response.headers) else {
                    return Err(ImageLoadError::Http(response.status));
                };
                if hops >= self.cfg.limits.max_redirects {
                    return Err(ImageLoadError::Redirects);
                }
                hops += 1;
                url = Url::parse(&target.target.encoded).map_err(|_| ImageLoadError::Redirects)?;
                continue;
            }
            return match response.status {
                200..=299 if response.truncated => Err(ImageLoadError::TooLarge),
                200..=299 if response.decode_error.is_some() => Err(ImageLoadError::Connection),
                200..=299 => Ok(ImageBytes(response.body.to_vec())),
                401 | 407 => Err(ImageLoadError::Auth),
                status => Err(ImageLoadError::Http(status)),
            };
        }
    }
}

impl ImageLoader for CrawlImageLoader {
    fn load<'a>(&'a self, url: &'a str) -> ImageLoad<'a> {
        Box::pin(self.load_image(url, false))
    }

    fn load_following<'a>(&'a self, url: &'a str, foreign_redirects: bool) -> ImageLoad<'a> {
        Box::pin(self.load_image(url, foreign_redirects))
    }
}

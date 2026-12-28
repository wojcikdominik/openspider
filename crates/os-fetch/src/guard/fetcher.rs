//! Geschützter Abruf (OUT-275, AGENT-020): jede Anfrage – auch robots.txt, Sitemaps, Ressourcen und
//! Weiterleitungsziele – nutzt eine geprüfte Antwort der Namensauflösung und verbindet nur mit diesen Adressen.
//!
//! Sonst verhält sich der Abruf wie der normale ([`HttpFetcher`]): Der festgelegte Client je Ziel entsteht aus
//! dem übergeordneten Abrufer mit denselben Client- und Zertifikatsoptionen und teilt HSTS-Zustand,
//! Challenge-Anmeldung (Digest, NTLM), Cookies und Rate-Limit. Anders sind nur Proxy (keiner) und
//! Namensauflösung (nur die geprüften Adressen).

use std::collections::VecDeque;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::client::{ConnectHook, FetchConfig, HttpFetcher};
use crate::cookies::CookieJar;
use crate::error::FetchError;
use crate::http::{Fetch, FetchOutcome, FetchRequest, FetchResult, FetchUrl};

use super::{Denial, GuardRule, TargetGuard, TargetProtection, TestNetwork};

const CLIENT_CAPACITY: usize = 64;
type ClientKey = (String, u16, Vec<SocketAddr>);

/// Abrufer mit Zielschutz.
pub struct ProtectedFetcher {
    inner: HttpFetcher,
    guard: Arc<TargetGuard>,
    clients: Mutex<VecDeque<(ClientKey, Arc<HttpFetcher>)>>,
    clients_built: AtomicU64,
}

impl std::fmt::Debug for ProtectedFetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProtectedFetcher")
            .field("inner", &self.inner)
            .field("guard", &self.guard)
            .finish_non_exhaustive()
    }
}

impl ProtectedFetcher {
    /// Geschützter Abruf aus einer Abrufkonfiguration.
    ///
    /// # Errors
    /// Ungültige Konfiguration (wie [`HttpFetcher::new`]).
    pub fn new(cfg: FetchConfig, rule: GuardRule) -> Result<Self, FetchError> {
        Self::from_fetcher(HttpFetcher::new(cfg)?, rule)
    }

    /// Schützt einen fertig eingerichteten Abrufer (z. B. mit Challenge-Anmeldung aus einem Profil).
    ///
    /// # Errors
    /// Ungültige Host-Auflösung in der Konfiguration.
    pub fn from_fetcher(inner: HttpFetcher, rule: GuardRule) -> Result<Self, FetchError> {
        let cfg = inner.config();
        let guard = TargetGuard::new(
            rule,
            &cfg.resolve,
            inner.connect_timeout(),
            cfg.clock.clone(),
        )
        .map_err(FetchError::Config)?;
        Ok(Self::with_guard(inner, Arc::new(guard)))
    }

    /// Testschnittstelle (OUT-275 „Testfixture“): wie [`ProtectedFetcher::from_fetcher`], dazu das Testnetz
    /// (eingespeiste Namensauflösung, Zähler der Verbindungsversuche, „Loopback gilt als öffentlich“). Die
    /// Wiederverwendung geprüfter Antworten misst über `FetchConfig::clock` des Abrufers.
    ///
    /// # Errors
    /// Ungültige Host-Auflösung in der Konfiguration.
    pub fn with_test_network(
        inner: HttpFetcher,
        rule: GuardRule,
        test: TestNetwork,
    ) -> Result<Self, FetchError> {
        let cfg = inner.config();
        let guard = TargetGuard::new(
            rule,
            &cfg.resolve,
            inner.connect_timeout(),
            cfg.clock.clone(),
        )
        .map_err(FetchError::Config)?
        .with_test_network(test);
        Ok(Self::with_guard(inner, Arc::new(guard)))
    }

    /// Geschützter Abruf mit einem vorhandenen Schutz (z. B. gemeinsam mit dem Gateway).
    pub fn with_guard(inner: HttpFetcher, guard: Arc<TargetGuard>) -> Self {
        ProtectedFetcher {
            inner,
            guard,
            clients: Mutex::default(),
            clients_built: AtomicU64::new(0),
        }
    }

    /// Der Schutz (Regel, Testnetz).
    pub fn guard(&self) -> &Arc<TargetGuard> {
        &self.guard
    }

    /// Der übergeordnete Abrufer.
    pub fn inner(&self) -> &HttpFetcher {
        &self.inner
    }

    /// Wie viele festgelegte Clients dieser Abrufer bisher gebaut hat (Messhilfe: höchstens 64 werden vorgehalten,
    /// jeder weitere Aufbau verdrängt den am längsten unbenutzten).
    pub fn clients_built(&self) -> u64 {
        self.clients_built.load(Ordering::Relaxed)
    }

    /// Vorprüfung und geprüfte Adressen für `url` (dieselbe Prüfung wie vor jedem Abruf).
    ///
    /// # Errors
    /// [`Denial`]: Ziel abgelehnt oder Namensauflösung fehlgeschlagen.
    pub async fn approved_addresses(&self, url: &FetchUrl) -> Result<Vec<SocketAddr>, Denial> {
        self.guard.approve_url(url).await
    }

    fn client(
        &self,
        host: &str,
        port: u16,
        mut addrs: Vec<SocketAddr>,
    ) -> Result<Arc<HttpFetcher>, String> {
        addrs.sort_unstable();
        addrs.dedup();
        let key = (host.to_owned(), port, addrs);
        let mut cache = self.clients.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(index) = cache.iter().position(|(cached, _)| *cached == key) {
            let entry = cache.remove(index).expect("Index aus position");
            let client = entry.1.clone();
            cache.push_back(entry);
            return Ok(client);
        }
        let hook: Option<ConnectHook> = self.guard.test_network().map(|_| {
            let guard = self.guard.clone();
            Arc::new(move || guard.note_connection_attempt()) as ConnectHook
        });
        let client = Arc::new(
            self.inner
                .pinned_with(&key.0, &key.2, hook)
                .map_err(|e| e.to_string())?,
        );
        self.clients_built.fetch_add(1, Ordering::Relaxed);
        if cache.len() >= CLIENT_CAPACITY {
            cache.pop_front();
        }
        cache.push_back((key, client.clone()));
        Ok(client)
    }

    fn no_response(&self, req: FetchRequest, denial: Denial) -> FetchResult {
        FetchResult {
            url: req.url,
            started_at: self.inner.config().clock.now(),
            outcome: FetchOutcome::NoResponse {
                reason: denial.reason,
                detail: denial.detail,
                elapsed_ms: 0,
            },
        }
    }

    async fn fetch_guarded(&self, req: FetchRequest, foreign: bool) -> FetchResult {
        if let Err(denial) = self.guard.precheck(req.url.as_str()) {
            return self.no_response(req, denial);
        }
        let Some(host) = req
            .url
            .host_str()
            .filter(|_| matches!(req.url.scheme(), "http" | "https"))
            .map(str::to_owned)
        else {
            // Nicht abrufbare Adresse: der Abrufer antwortet ohne Verbindung („Malformed“).
            return self.inner.fetch_scoped(req, foreign).await;
        };
        let port = req.url.port_or_known_default().unwrap_or(80);
        let addresses = match self
            .guard
            .approve(&host, port, req.url.port().is_some())
            .await
        {
            Ok(addresses) => addresses,
            Err(denial) => return self.no_response(req, denial),
        };
        if self.inner.hsts_upgrade_pending(&req.url) {
            // Synthetische HSTS-Umleitung ohne Verbindung wie im normalen Abruf (CRAWL-018).
            return self.inner.fetch_scoped(req, foreign).await;
        }
        let client = match self.client(&host, port, addresses) {
            Ok(client) => client,
            Err(detail) => {
                return self.no_response(
                    req,
                    Denial {
                        reason: os_model::NoResponseReason::ConnectionError,
                        detail,
                    },
                )
            }
        };
        if host.trim_matches(['[', ']']).parse::<IpAddr>().is_ok() {
            // Eine IP-Adresse in der URL braucht keine Namensauflösung; der Client verbindet direkt.
            // Gezählt wird deshalb jeder Abruf, der verbinden darf (obere Schranke der Verbindungen).
            self.guard.note_connection_attempt();
        }
        self.inner
            .fetch_scoped_with_pinned(req, &client, foreign)
            .await
    }
}

impl Fetch for ProtectedFetcher {
    fn render_cookie_jar(&self, session: Option<Arc<CookieJar>>) -> Option<Arc<CookieJar>> {
        self.inner.render_cookie_jar(session)
    }

    fn render_config(&self) -> Option<FetchConfig> {
        self.inner.render_config()
    }

    fn network_settings(&self) -> Option<os_model::settings::NetworkSettings> {
        self.inner.network_settings()
    }

    fn start_delay(&self) -> std::time::Duration {
        self.inner.start_delay()
    }

    fn target_protection(&self) -> TargetProtection {
        self.guard.protection()
    }

    fn target_guard(&self) -> Option<Arc<TargetGuard>> {
        Some(Arc::clone(&self.guard))
    }

    fn target_denial<'a>(
        &'a self,
        url: &'a FetchUrl,
    ) -> Pin<Box<dyn Future<Output = Option<FetchResult>> + Send + 'a>> {
        Box::pin(async move {
            match self.guard.approve_url(url).await {
                Err(denial)
                    if denial.reason == os_model::NoResponseReason::BlockedPrivateTarget =>
                {
                    Some(FetchResult {
                        url: url.clone(),
                        started_at: self.inner.config().clock.now(),
                        outcome: FetchOutcome::NoResponse {
                            reason: denial.reason,
                            detail: denial.detail,
                            elapsed_ms: 0,
                        },
                    })
                }
                _ => None,
            }
        })
    }

    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(self.fetch_guarded(req, false))
    }

    fn fetch_foreign(
        &self,
        req: FetchRequest,
    ) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        Box::pin(self.fetch_guarded(req, true))
    }
}

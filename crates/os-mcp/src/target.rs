//! Connection-time MCP target protection (AGENT-020). Thin wrapper around the shared protection in
//! `os_fetch::guard` (OUT-275): every request (including robots/resources/redirects) uses a briefly cached,
//! validated DNS answer and connects to those same addresses. The MCP domain list (AGENT-003) is hooked in
//! as URL precheck; MCP has no allow list.
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use os_fetch::guard::{GuardRule, PrivateTargets, TargetProtection};
use os_fetch::http::{FetchRequest, FetchResult};
use os_fetch::{Fetch, FetchConfig};

use crate::permissions::DomainPolicy;

pub struct ProtectedFetcher {
    inner: os_fetch::guard::ProtectedFetcher,
}

/// Schutzregel für MCP-Crawls: Modus aus `allow_private_targets`, Domainliste als Vorprüfung.
pub(crate) fn guard_rule(policy: DomainPolicy, allow_private: bool) -> GuardRule {
    GuardRule::new(if allow_private {
        PrivateTargets::Allow
    } else {
        PrivateTargets::Block
    })
    .with_precheck(Arc::new(move |url: &str| policy.check_url(url)))
}

impl ProtectedFetcher {
    pub fn new(
        cfg: FetchConfig,
        policy: DomainPolicy,
        allow_private: bool,
    ) -> Result<Self, String> {
        Ok(Self {
            inner: os_fetch::guard::ProtectedFetcher::new(cfg, guard_rule(policy, allow_private))
                .map_err(|e| e.to_string())?,
        })
    }

    /// Testschnittstelle (06 OUT-275 „Testfixture“): wie [`ProtectedFetcher::new`], dazu das Testnetz des gemeinsamen
    /// Schutzes (eingespeiste Namensauflösung, Zähler der Verbindungsversuche, „Loopback gilt als öffentlich“). Nur
    /// über diesen Konstruktor aus Rust erreichbar; kein Schalter, keine Umgebungsvariable, kein Konfigurationsschlüssel.
    ///
    /// # Errors
    /// Ungültige Abruf- oder Host-Auflösungskonfiguration.
    pub fn with_test_network(
        cfg: FetchConfig,
        policy: DomainPolicy,
        allow_private: bool,
        test: os_fetch::guard::TestNetwork,
    ) -> Result<Self, String> {
        let inner = os_fetch::HttpFetcher::new(cfg).map_err(|e| e.to_string())?;
        Ok(Self {
            inner: os_fetch::guard::ProtectedFetcher::with_test_network(
                inner,
                guard_rule(policy, allow_private),
                test,
            )
            .map_err(|e| e.to_string())?,
        })
    }

    #[cfg(test)]
    async fn addresses(
        &self,
        req: &FetchRequest,
    ) -> Result<Vec<std::net::SocketAddr>, (os_model::NoResponseReason, String)> {
        self.inner
            .approved_addresses(&req.url)
            .await
            .map_err(|d| (d.reason, d.detail))
    }
}

impl Fetch for ProtectedFetcher {
    fn render_cookie_jar(
        &self,
        session: Option<std::sync::Arc<os_fetch::CookieJar>>,
    ) -> Option<std::sync::Arc<os_fetch::CookieJar>> {
        self.inner.render_cookie_jar(session)
    }

    fn render_config(&self) -> Option<os_fetch::FetchConfig> {
        self.inner.render_config()
    }

    fn network_settings(&self) -> Option<os_model::settings::NetworkSettings> {
        self.inner.network_settings()
    }

    fn start_delay(&self) -> std::time::Duration {
        self.inner.start_delay()
    }

    fn target_protection(&self) -> TargetProtection {
        self.inner.target_protection()
    }

    fn target_guard(&self) -> Option<Arc<os_fetch::guard::TargetGuard>> {
        self.inner.target_guard()
    }

    fn target_denial<'a>(
        &'a self,
        url: &'a os_fetch::http::FetchUrl,
    ) -> Pin<Box<dyn Future<Output = Option<FetchResult>> + Send + 'a>> {
        self.inner.target_denial(url)
    }

    fn fetch(&self, req: FetchRequest) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        self.inner.fetch(req)
    }

    fn fetch_foreign(
        &self,
        req: FetchRequest,
    ) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
        self.inner.fetch_foreign(req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_fetch::http::{BodyLimit, FetchOutcome, FetchPurpose};
    use os_fetch::secrets::MemorySecretStore;
    use os_fetch::HttpFetcher;
    use os_model::{CrawlConfig, NoResponseReason, SystemClock};
    use std::sync::Arc;
    fn request(url: &str, purpose: FetchPurpose) -> FetchRequest {
        FetchRequest {
            url: url.parse().unwrap(),
            purpose,
            cookies: None,
            max_body_bytes: 1024 * 1024,
            attempt: 1,
            body_limit: BodyLimit::default(),
        }
    }
    fn protected(cfg: &CrawlConfig, allow_private: bool) -> ProtectedFetcher {
        let config =
            FetchConfig::from_crawl_config(cfg, &MemorySecretStore::new(), Arc::new(SystemClock))
                .unwrap();
        ProtectedFetcher::new(config, DomainPolicy::new(&[], allow_private), allow_private).unwrap()
    }
    // spec: OUT-275
    // spec: AGENT-020
    // Testschnittstelle (S1e): Der MCP-Abrufer mit Testnetz meldet denselben Schutz wie ohne, löst über das Testnetz auf
    // und lässt nur die als öffentlich eingestufte Loopback-Adresse zu; `::1` bleibt privat.
    #[tokio::test]
    async fn the_test_network_constructor_uses_the_shared_guard() {
        let test = os_fetch::guard::TestNetwork::new();
        test.treat_as_public(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        test.answer("public.test", ["127.0.0.1".parse().unwrap()]);
        test.answer("intern.test", ["::1".parse().unwrap()]);
        let config = FetchConfig::from_crawl_config(
            &CrawlConfig::default(),
            &MemorySecretStore::new(),
            Arc::new(SystemClock),
        )
        .unwrap();
        let guard = ProtectedFetcher::with_test_network(
            config,
            DomainPolicy::default(),
            false,
            test.clone(),
        )
        .unwrap();
        assert!(guard.target_protection().blocks_private_targets());
        let public = guard
            .addresses(&request("http://public.test:8080/", FetchPurpose::Page))
            .await
            .unwrap();
        assert_eq!(public, vec!["127.0.0.1:8080".parse().unwrap()]);
        let (reason, _) = guard
            .addresses(&request("http://intern.test:8080/", FetchPurpose::Page))
            .await
            .unwrap_err();
        assert_eq!(reason, NoResponseReason::BlockedPrivateTarget);
        assert_eq!(test.lookups(), 2);
        assert_eq!(test.connection_attempts(), 0);
    }

    // spec: AGENT-020
    // spec: OUT-275
    // Der Zwischenspeicher der geprüften Antworten (Schlüssel Host und Port, höchstens 2 s nach der Uhr der
    // Abrufkonfiguration) ist in `os_fetch::guard` getestet; hier: der MCP-Pfad hält Verbindungen offen und löst
    // nach Ablauf der 2 s neu auf, ohne den Abruf zu stören.
    #[tokio::test]
    async fn approved_addresses_and_connections_are_reused_but_expire_and_change_safely() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let count = connections.clone();
        let server = tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                count.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut byte = [0];
                    loop {
                        let mut header = Vec::new();
                        while !header.ends_with(b"\r\n\r\n") {
                            if stream.read_exact(&mut byte).await.is_err() {
                                return;
                            }
                            header.push(byte[0]);
                        }
                        if stream
                            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                            .await
                            .is_err()
                        {
                            return;
                        }
                    }
                });
            }
        });
        let mut cfg = CrawlConfig::default();
        cfg.network.resolve = vec![format!("public.test={addr}")];
        let clock = Arc::new(os_model::ManualClock::new(os_model::Timestamp::UNIX_EPOCH));
        let config =
            FetchConfig::from_crawl_config(&cfg, &MemorySecretStore::new(), clock.clone()).unwrap();
        let guard = ProtectedFetcher::new(config, DomainPolicy::new(&[], true), true).unwrap();
        let req = request("http://public.test/", FetchPurpose::Page);
        assert!(guard.target_denial(&req.url).await.is_none());
        for _ in 0..3 {
            assert!(matches!(
                guard.fetch(req.clone()).await.outcome,
                FetchOutcome::Response(_)
            ));
        }
        assert_eq!(
            connections.load(Ordering::SeqCst),
            1,
            "keep-alive reuses the TCP connection"
        );
        clock.advance(std::time::Duration::from_secs(2));
        assert_eq!(guard.addresses(&req).await.unwrap(), vec![addr]);
        assert!(matches!(
            guard.fetch(req.clone()).await.outcome,
            FetchOutcome::Response(_)
        ));
        assert_eq!(
            connections.load(Ordering::SeqCst),
            1,
            "same approved addresses keep the pinned connection"
        );
        assert_eq!(
            guard.target_protection(),
            TargetProtection::Guarded {
                private_targets: PrivateTargets::Allow,
                exceptions: false
            }
        );
        server.abort();
    }

    // spec: AGENT-020
    #[tokio::test]
    async fn dns_overrides_and_every_fetch_purpose_are_guarded_before_any_request() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join("agent-m2-crawl");
        let site = os_testsite::TestSite::start_dir(path, 0).await.unwrap();
        let mut cfg = CrawlConfig::default();
        cfg.network.resolve = vec![format!("public.test={}", site.addr())];
        let guard = protected(&cfg, false);
        for purpose in [
            FetchPurpose::Page,
            FetchPurpose::External,
            FetchPurpose::Resource,
            FetchPurpose::RobotsTxt,
            FetchPurpose::Sitemap,
        ] {
            let result = guard.fetch(request("http://public.test/", purpose)).await;
            assert!(matches!(
                result.outcome,
                FetchOutcome::NoResponse {
                    reason: NoResponseReason::BlockedPrivateTarget,
                    ..
                }
            ));
        }
        assert!(site.requests().is_empty());
        for ip in [
            "127.0.0.1",
            "127.255.255.254",
            "10.1.2.3",
            "172.16.1.2",
            "172.31.255.1",
            "192.168.1.2",
            "169.254.169.254",
            "100.64.0.1",
            "100.127.255.254",
            "0.0.0.0",
            "[::]",
            "[::1]",
            "[fc00::1]",
            "[fdff::1]",
            "[fe80::1]",
            "[::ffff:127.0.0.1]",
        ] {
            let req = request(&format!("http://{ip}/"), FetchPurpose::Page);
            assert!(guard.addresses(&req).await.is_err(), "{ip}");
        }
        let allowed = protected(&cfg, true);
        let result = allowed
            .fetch(request("http://public.test/", FetchPurpose::Page))
            .await;
        assert!(matches!(result.outcome,FetchOutcome::Response(ref r) if r.status==200));
        assert_eq!(site.requests().last().unwrap().host, "public.test");
        let mut tls =
            FetchConfig::from_crawl_config(&cfg, &MemorySecretStore::new(), Arc::new(SystemClock))
                .unwrap();
        tls.extra_root_certs = vec![site.ca_cert_pem().into_bytes()];
        let tls = ProtectedFetcher::new(tls, DomainPolicy::new(&[], true), true).unwrap();
        let response = tls
            .fetch(request("https://public.test/", FetchPurpose::Page))
            .await;
        assert!(matches!(response.outcome,FetchOutcome::Response(ref r) if r.status==200));
        let last = site.requests().last().unwrap().clone();
        assert!(last.tls);
        assert_eq!(last.sni.as_deref(), Some("public.test"));
        // Reject a mixed public/private DNS answer as a whole, before opening any socket.
        cfg.network.resolve = vec![
            "public.test=93.184.216.34".into(),
            format!("public.test={}", site.addr()),
        ];
        assert!(protected(&cfg, false)
            .addresses(&request("http://public.test/", FetchPurpose::Page))
            .await
            .is_err());
    }

    // spec: AGENT-020
    #[tokio::test]
    async fn engine_redirect_to_metadata_is_blocked_and_persisted_with_no_request() {
        // A synthetic public response provides the redirect without needing an external network.
        // Every subsequent URL is passed to the production protected fetcher, including resources.
        struct PublicRedirect {
            fixture: HttpFetcher,
            guard: ProtectedFetcher,
        }
        impl Fetch for PublicRedirect {
            fn target_denial<'a>(
                &'a self,
                url: &'a os_fetch::http::FetchUrl,
            ) -> Pin<Box<dyn Future<Output = Option<FetchResult>> + Send + 'a>> {
                if url.host_str() == Some("public.test") {
                    Box::pin(async { None })
                } else {
                    self.guard.target_denial(url)
                }
            }
            fn fetch(
                &self,
                req: FetchRequest,
            ) -> Pin<Box<dyn Future<Output = FetchResult> + Send + '_>> {
                Box::pin(async move {
                    if req.url.host_str() == Some("public.test") {
                        self.fixture.fetch(req).await
                    } else {
                        self.guard.fetch(req).await
                    }
                })
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join("agent-m2-crawl");
        let site = os_testsite::TestSite::start_dir(path, 0).await.unwrap();
        let mut cfg = CrawlConfig::default();
        cfg.network.resolve = vec![format!("public.test={}", site.addr())];
        let guard = protected(&cfg, false);
        let deps = os_engine::testing::test_deps();
        let config =
            FetchConfig::from_crawl_config(&cfg, &*deps.secrets, deps.clock.clone()).unwrap();
        let fetcher = Arc::new(PublicRedirect {
            fixture: HttpFetcher::new(config).unwrap(),
            guard,
        });
        let file = dir.path().join("crawl.ospider");
        let req = os_engine::CrawlRequest {
            config: cfg,
            source: os_engine::CrawlSource::Spider {
                start_url: "http://public.test/redirect".into(),
            },
            file: file.clone(),
            project: String::new(),
            name: "redirect guard".into(),
        };
        os_engine::start_crawl(fetcher, req, deps)
            .await
            .unwrap()
            .wait()
            .await
            .unwrap();
        let crawl = os_store::CrawlFile::open(&file, os_store::OpenMode::ReadOnly).unwrap();
        let (reason, status): (String, String) = crawl
            .conn()
            .query_row(
                "SELECT no_response_reason, status FROM urls WHERE url LIKE '%169.254.169.254%'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(reason, "blocked_private_target");
        assert_eq!(status, "Blocked (private target)");
        assert!(site.requests().iter().all(|r| r.host == "public.test"));
    }

    // spec: CRAWL-115
    #[tokio::test]
    async fn foreign_hosts_get_no_own_headers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "x").unwrap();
        let site = os_testsite::TestSite::start_dir(dir.path(), 0)
            .await
            .unwrap();
        let test = os_fetch::guard::TestNetwork::new();
        test.treat_as_public(site.addr().ip());
        test.answer("extern.test", [site.addr().ip()]);
        let mut cfg = CrawlConfig::default();
        cfg.http.headers = vec![os_model::HeaderEntry {
            name: "X-Fixture".into(),
            value: "intern".into(),
            host: None,
        }];
        let config =
            FetchConfig::from_crawl_config(&cfg, &MemorySecretStore::new(), Arc::new(SystemClock))
                .unwrap();
        let guard =
            ProtectedFetcher::with_test_network(config, DomainPolicy::default(), false, test)
                .unwrap();
        for foreign in [false, true] {
            let url = format!("http://extern.test:{}/", site.port());
            let result = guard
                .fetch_scoped(request(&url, FetchPurpose::RobotsTxt), foreign)
                .await;
            assert!(matches!(result.outcome, FetchOutcome::Response(_)));
            let seen = site.requests().pop().unwrap();
            assert_eq!(seen.header("x-fixture").is_none(), foreign);
        }
    }
}

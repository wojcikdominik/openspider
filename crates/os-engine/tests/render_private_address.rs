//! CRAWL-078, addendum 14.12.2026 (fix package F2): crawls that mix a public page and a page on a
//! non-public address. Built scope: decision per page. The engine passes the address it reached the
//! page's host at; a page from a non-public address is loaded by the browser itself, every other
//! page keeps the replayed engine response and the browser's isolation.
//!
//! All fixture hosts point to loopback (no connection leaves the machine). A real public address is
//! impossible offline, so the test renderer below wraps the real Chromium renderer and reports the
//! pages under `/public/` with a documentation address (203.0.113.7) instead of the engine's answer.
//! This exists only in this test; the shipped program has no switch for it.
use os_engine::testing::{site_fetcher, test_deps};
use os_model::{CrawlConfig, RenderingMode};
use os_render::{RenderError, RenderOpts, RenderedPage};
use std::{
    future::Future,
    net::IpAddr,
    pin::Pin,
    sync::{Arc, Mutex},
};

static BROWSER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone)]
struct Seen {
    url: String,
    engine_address: Option<IpAddr>,
    dom_html: String,
}

struct PublicForTest {
    inner: os_render::Renderer,
    seen: Mutex<Vec<Seen>>,
}
impl os_engine::Renderer for PublicForTest {
    fn render<'a>(
        &'a self,
        url: &'a str,
        opts: &'a RenderOpts,
    ) -> Pin<Box<dyn Future<Output = Result<RenderedPage, RenderError>> + Send + 'a>> {
        Box::pin(async move {
            let mut opts = opts.clone();
            let engine_address = opts.main_response_address;
            if url.contains("/public/") {
                opts.main_response_address = Some("203.0.113.7".parse().unwrap());
            }
            let rendered = self.inner.render(url, &opts).await;
            self.seen.lock().unwrap().push(Seen {
                url: url.into(),
                engine_address,
                dom_html: rendered
                    .as_ref()
                    .map(|r| r.dom_html.clone())
                    .unwrap_or_default(),
            });
            rendered
        })
    }
}

fn cfg(site: &os_testsite::TestSite) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.rendering.mode = RenderingMode::JavaScript;
    c.rendering.ajax_timeout_s = 2.0;
    c.rendering.screenshots.enabled = false;
    c.limits.max_depth = Some(1);
    // The browser's fetch() goes to a second host name; without this, the engine's resource
    // policy would refuse it as external before Chromium could decide.
    c.spider.external.crawl = true;
    c.network.resolve.push(format!("*.test={}", site.addr()));
    c
}

async fn crawl(start: &str) -> (Vec<Seen>, Vec<os_testsite::RequestRecord>, u16) {
    let site = os_testsite::TestSite::start("render-private-address")
        .await
        .unwrap();
    let c = cfg(&site);
    let inner = os_render::Renderer::launch(os_render::LaunchOpts {
        host_resolver_rules: vec!["MAP *.test 127.0.0.1".into()],
        ..Default::default()
    })
    .await
    .expect("requires_chromium: install Chrome or set OPENSPIDER_CHROMIUM");
    let renderer = Arc::new(PublicForTest {
        inner,
        seen: Mutex::new(Vec::new()),
    });
    let mut deps = test_deps();
    deps.renderer = Some(renderer.clone());
    let fetcher = site_fetcher(&site, &c, &deps);
    let dir = tempfile::tempdir().unwrap();
    let summary = os_engine::start_crawl(
        fetcher,
        os_engine::CrawlRequest {
            config: c,
            source: os_engine::CrawlSource::Spider {
                start_url: format!("http://site.test:{}{start}", site.port()),
            },
            file: dir.path().join("f2.ospider"),
            project: "test".into(),
            name: "f2".into(),
        },
        deps,
    )
    .await
    .unwrap()
    .wait()
    .await
    .unwrap();
    renderer.inner.close().await;
    let seen = renderer.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{summary:?}: {seen:?}");
    (seen, site.requests(), site.port())
}

fn count(requests: &[os_testsite::RequestRecord], host: &str, path: &str) -> usize {
    requests
        .iter()
        .filter(|r| r.host == host && r.path_and_query.split('?').next() == Some(path))
        .count()
}

fn page<'a>(seen: &'a [Seen], path: &str) -> &'a Seen {
    seen.iter()
        .find(|s| s.url.ends_with(path))
        .unwrap_or_else(|| panic!("{path} not rendered: {seen:?}"))
}

// Criterion: a crawl with a public start URL and an internal page on a non-public address, and the
// reverse, behaves according to the built scope. Built scope: per page. In both crawls the page on
// the loopback address reaches a second loopback host through the browser, the public page reaches
// nothing on loopback (fetch() and an inserted <img>), and only the page on the loopback address is
// loaded a second time (by the browser); the public page keeps the replayed engine response.
// spec: CRAWL-078
#[tokio::test]
async fn requires_chromium_scope_per_page_in_mixed_crawls() {
    let _guard = BROWSER.lock().await;
    for start in ["/public/start.html", "/intra.html"] {
        let (seen, requests, _port) = crawl(start).await;
        // The engine supplies the address it reaches the host at (CRAWL-123 override: loopback).
        for s in &seen {
            assert_eq!(
                s.engine_address,
                Some("127.0.0.1".parse().unwrap()),
                "{start}: {s:?}"
            );
        }
        let intra = page(&seen, "/intra.html");
        assert!(
            intra
                .dom_html
                .contains("<p id=\"probe\">intra-probe fetch=200:ok</p>"),
            "{start}: {}",
            intra.dom_html
        );
        let public = page(&seen, "/public/start.html");
        assert!(
            public
                .dom_html
                .contains("<p id=\"probe\">public-probe fetch=blocked img=blocked</p>"),
            "{start}: {}",
            public.dom_html
        );
        assert_eq!(count(&requests, "other.test", "/probe-intra"), 1, "{start}");
        assert_eq!(
            count(&requests, "other.test", "/probe-public"),
            0,
            "{start}: {requests:?}"
        );
        assert_eq!(
            count(&requests, "site.test", "/public/start.html"),
            1,
            "{start}: public page reuses the engine response"
        );
        assert_eq!(
            count(&requests, "site.test", "/intra.html"),
            2,
            "{start}: engine fetch plus the browser's own load"
        );
    }
}

// --- Nacharbeit F2: the case from the integration probe with the target protection (S1c). --------

/// Wraps the real renderer; `pre_addendum` withholds the engine's address, which is exactly the
/// path before the addendum (replayed engine response) and serves as the comparison run.
struct Recording {
    inner: os_render::Renderer,
    pre_addendum: bool,
    seen: Mutex<Vec<(String, Result<String, String>)>>,
}
impl os_engine::Renderer for Recording {
    fn render<'a>(
        &'a self,
        url: &'a str,
        opts: &'a RenderOpts,
    ) -> Pin<Box<dyn Future<Output = Result<RenderedPage, RenderError>> + Send + 'a>> {
        Box::pin(async move {
            let mut opts = opts.clone();
            assert_eq!(
                opts.main_response_address,
                Some("127.0.0.1".parse().unwrap()),
                "{url}"
            );
            if self.pre_addendum {
                opts.main_response_address = None;
            }
            let rendered = self.inner.render(url, &opts).await;
            self.seen.lock().unwrap().push((
                url.into(),
                rendered
                    .as_ref()
                    .map(|r| r.dom_html.clone())
                    .map_err(ToString::to_string),
            ));
            rendered
        })
    }
}

/// Crawls the HTTPS page `/tls.html` with JavaScript rendering. The engine's fetch accepts the
/// certificate either through the test CA (`extra_root_certs`, as in the S1c probe) or through the
/// product setting "ignore certificate errors"; the browser trusts neither.
async fn crawl_tls(
    ignore_certificate_errors: bool,
    pre_addendum: bool,
) -> Vec<(String, Result<String, String>)> {
    let site = os_testsite::TestSite::start("render-private-address")
        .await
        .unwrap();
    let mut c = cfg(&site);
    c.limits.max_depth = Some(0);
    let inner = os_render::Renderer::launch(os_render::LaunchOpts {
        host_resolver_rules: vec!["MAP *.test 127.0.0.1".into()],
        ..Default::default()
    })
    .await
    .expect("requires_chromium: install Chrome or set OPENSPIDER_CHROMIUM");
    let renderer = Arc::new(Recording {
        inner,
        pre_addendum,
        seen: Mutex::new(Vec::new()),
    });
    let mut deps = test_deps();
    deps.renderer = Some(renderer.clone());
    let fetcher = if ignore_certificate_errors {
        c.http.ignore_certificate_errors = true;
        let fetch_cfg =
            os_fetch::FetchConfig::from_crawl_config(&c, &*deps.secrets, deps.clock.clone())
                .unwrap();
        assert!(fetch_cfg.extra_root_certs.is_empty());
        Arc::new(os_fetch::HttpFetcher::new(fetch_cfg).unwrap())
    } else {
        site_fetcher(&site, &c, &deps)
    };
    let dir = tempfile::tempdir().unwrap();
    os_engine::start_crawl(
        fetcher,
        os_engine::CrawlRequest {
            config: c,
            source: os_engine::CrawlSource::Spider {
                start_url: format!("https://site.test:{}/tls.html", site.port()),
            },
            file: dir.path().join("f2-tls.ospider"),
            project: "test".into(),
            name: "f2-tls".into(),
        },
        deps,
    )
    .await
    .unwrap()
    .wait()
    .await
    .unwrap();
    renderer.inner.close().await;
    let seen = renderer.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        count(&site.requests(), "site.test", "/tls.html"),
        1,
        "only the engine reaches the page"
    );
    seen
}

// Criterion (Nacharbeit): an HTTPS intranet page whose certificate only the engine's fetch accepts,
// crawled with JavaScript rendering. Before the addendum it was rendered from the replayed engine
// response. With the addendum alone, rendering failed with ERR_CERT_AUTHORITY_INVALID. Now the
// browser's failed load falls back to the engine response: the page renders, and the rendered
// document is the same as on the pre-addendum path.
// spec: CRAWL-078
#[tokio::test]
async fn requires_chromium_https_intranet_page_renders_as_before_the_addendum() {
    let _guard = BROWSER.lock().await;
    for ignore_certificate_errors in [false, true] {
        let before = crawl_tls(ignore_certificate_errors, true).await;
        let after = crawl_tls(ignore_certificate_errors, false).await;
        let before = before[0].1.as_ref().expect("pre-addendum path renders");
        let after = after[0].1.as_ref().unwrap_or_else(|e| {
            panic!("ignore_certificate_errors={ignore_certificate_errors}: {e}")
        });
        assert!(
            after.contains("<p id=\"probe\">tls-page script=ran</p>"),
            "{after}"
        );
        assert_eq!(
            before, after,
            "ignore_certificate_errors={ignore_certificate_errors}"
        );
    }
}

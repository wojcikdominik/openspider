//! CRAWL-078, addendum 14.12.2026: pages on non-public addresses (fix package F2).
//!
//! The engine replays its own response for the main document. Chromium then knows no peer address,
//! treats the page as public and refuses every request into a non-public address space. These tests
//! render with a real Chromium (missing Chromium is a failure, never a skip). All hosts point to
//! loopback; nothing leaves the machine. Every request in the fixture server's log after the reset
//! comes from the browser: the test supplies the engine response itself, and the fetch() targets
//! have no link on the page.
use os_render::api::{Cookie, MainResponse};
use os_render::{LaunchOpts, RenderOpts, RenderedPage, Renderer};
use os_testsite::{RequestRecord, TestSite};
use std::{collections::BTreeMap, net::IpAddr, sync::Arc};

/// Request identity as the engine supplies it (configured headers per URL, CRAWL-078).
#[derive(Debug)]
struct FixtureIdentity;
impl os_render::api::RequestIdentity for FixtureIdentity {
    fn headers(&self, _url: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("X-Fixture".to_string(), "f2".to_string())])
    }
}

static CHROMIUM: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn requires_chromium() -> Renderer {
    Renderer::launch(LaunchOpts {
        host_resolver_rules: vec![
            "MAP site.test 127.0.0.1".into(),
            "MAP other.test 127.0.0.1".into(),
        ],
        ..Default::default()
    })
    .await
    .expect("requires_chromium: install Chrome or set OPENSPIDER_CHROMIUM")
}

/// Renders `path` on `site.test` like the engine: with the engine's response for the main
/// document and the address it came from. Returns the result and the browser's requests.
async fn render(
    renderer: &Renderer,
    site: &TestSite,
    path: &str,
    address: Option<&str>,
) -> (RenderedPage, Vec<RequestRecord>) {
    let engine = os_testsite::client::get_once(site.addr(), path)
        .await
        .unwrap();
    assert_eq!(engine.status, 200);
    site.reset_request_log();
    let opts = RenderOpts {
        ajax_timeout_ms: 2_000,
        screenshots: false,
        user_agent: Some("OpenSpider-F2".into()),
        request_identity: Some(Arc::new(FixtureIdentity)),
        cookies: vec![Cookie {
            name: "session".into(),
            value: "f2".into(),
            path: Some("/".into()),
            ..Default::default()
        }],
        main_response: Some(MainResponse {
            status: engine.status,
            headers: engine.headers.clone(),
            body: engine.body.clone(),
        }),
        main_response_address: address.map(|a| a.parse::<IpAddr>().unwrap()),
        ..RenderOpts::default()
    };
    let url = format!("http://site.test:{}{path}", site.port());
    let rendered = renderer.render(&url, &opts).await.unwrap();
    (rendered, site.requests())
}

fn count(requests: &[RequestRecord], host: &str, path: &str) -> usize {
    requests
        .iter()
        .filter(|r| r.host == host && r.path_and_query.split('?').next() == Some(path))
        .count()
}

// Criterion: page on a host name pointing to loopback with external script, stylesheet and fetch(),
// once each from the same origin, another port of the same host name and a second host name on
// loopback. The browser makes each request, the scripts run and change the DOM, and the rendered
// result contains the change. Before the fix (replayed response, kept for public pages) the same
// page loads none of them – the fault this package fixes.
// spec: CRAWL-078
#[tokio::test]
async fn requires_chromium_page_on_loopback_host_loads_its_subresources() {
    let _lock = CHROMIUM.lock().await;
    let site = TestSite::start("render-private-address").await.unwrap();
    let renderer = requires_chromium().await;
    let subresources = [
        ("site.test", "/style-same.css"),
        ("site.test", "/style-port.css"),
        ("other.test", "/style-host.css"),
        ("site.test", "/ext-same.js"),
        ("site.test", "/ext-port.js"),
        ("other.test", "/ext-host.js"),
        ("site.test", "/fetch-same"),
        ("site.test", "/fetch-port"),
        ("other.test", "/fetch-host"),
    ];

    // Fault: the replayed page counts as public and stays without its subresources.
    let (before, requests) = render(&renderer, &site, "/page.html", None).await;
    assert!(
        before
            .dom_html
            .contains("fetch same=blocked port=blocked host=blocked scripts </p>"),
        "{}",
        before.dom_html
    );
    assert!(
        !before.dom_html.contains("data-ext-"),
        "{}",
        before.dom_html
    );
    assert!(requests.is_empty(), "{requests:?}");

    // Fix: the engine got the page from loopback, so the browser loads it itself.
    let (after, requests) = render(&renderer, &site, "/page.html", Some("127.0.0.1")).await;
    for marker in [
        "data-ext-same=\"ran\"",
        "data-ext-port=\"ran\"",
        "data-ext-host=\"ran\"",
        "fetch same=200:ok port=200:ok host=200:ok scripts ext-host,ext-port,ext-same",
        "<title>rendered</title>",
    ] {
        assert!(
            after.dom_html.contains(marker),
            "{marker}: {}",
            after.dom_html
        );
    }
    for (host, path) in subresources {
        assert_eq!(
            count(&requests, host, path),
            1,
            "{host}{path}: {requests:?}"
        );
    }
    // The second load of the main document (by the browser) carries the same identity as all
    // other browser requests: user agent, configured headers and cookies.
    assert_eq!(
        count(&requests, "site.test", "/page.html"),
        1,
        "{requests:?}"
    );
    let main = requests
        .iter()
        .find(|r| r.path_and_query == "/page.html")
        .unwrap();
    assert_eq!(main.header("user-agent"), Some("OpenSpider-F2"));
    assert_eq!(main.header("x-fixture"), Some("f2"));
    assert!(main
        .header("cookie")
        .is_some_and(|c| c.contains("session=f2")));
    assert_eq!(
        after.final_url,
        format!("http://site.test:{}/page.html", site.port())
    );
    assert!(
        !after
            .blocked
            .iter()
            .any(|b| b.url.contains("site.test") || b.url.contains("other.test")),
        "{:?}",
        after.blocked
    );
    renderer.close().await;
}

// Criterion: a page that counts as public for the test, with a script that addresses a loopback
// target via fetch() and an inserted <img>: 0 browser requests to that target, the page is still
// rendered. A page counts as public when the engine reports a public address or none; it then keeps
// the replayed response (no second load of the main document). The control run with a loopback
// address shows that the same page does reach the target, so the zero is not vacuous.
// spec: CRAWL-078
#[tokio::test]
async fn requires_chromium_public_page_cannot_reach_loopback_through_the_browser() {
    let _lock = CHROMIUM.lock().await;
    let site = TestSite::start("render-private-address").await.unwrap();
    let renderer = requires_chromium().await;
    for address in [None, Some("203.0.113.7"), Some("2001:db8::7")] {
        let (rendered, requests) = render(&renderer, &site, "/public.html", address).await;
        assert!(
            rendered
                .dom_html
                .contains("<p id=\"probe\">fetch=blocked img=blocked</p>"),
            "{address:?}: {}",
            rendered.dom_html
        );
        assert!(
            rendered.dom_html.contains("<title>rendered</title>"),
            "{address:?}"
        );
        assert_eq!(count(&requests, "other.test", "/public-target"), 0);
        // Response reuse for the main document of a public page is unchanged.
        assert!(requests.is_empty(), "{address:?}: {requests:?}");
    }
    let (control, requests) = render(&renderer, &site, "/public.html", Some("127.0.0.1")).await;
    assert!(
        control
            .dom_html
            .contains("<p id=\"probe\">fetch=sent img=loaded</p>"),
        "{}",
        control.dom_html
    );
    assert_eq!(
        count(&requests, "other.test", "/public-target"),
        2,
        "{requests:?}"
    );
    renderer.close().await;
}

// Protected browsers (MCP gateway, OUT-275 clarification 15) and manual proxies keep the replayed
// response even for a page from loopback: the browser does not load the main document again.
// spec: CRAWL-078
#[tokio::test]
async fn requires_chromium_manual_proxy_keeps_the_replayed_main_document() {
    let _lock = CHROMIUM.lock().await;
    let site = TestSite::start("render-private-address").await.unwrap();
    let proxy = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut launch = LaunchOpts {
        host_resolver_rules: vec!["MAP site.test 127.0.0.1".into()],
        ..Default::default()
    };
    launch.network.proxy.mode = os_model::ProxyMode::Manual;
    launch.network.proxy.host = "127.0.0.1".into();
    launch.network.proxy.port = proxy.local_addr().unwrap().port();
    let renderer = Renderer::launch(launch).await.expect("requires_chromium");
    // The proxy accepts but never answers: whatever the browser sends stays off the fixture server.
    let (rendered, requests) = render(&renderer, &site, "/public.html", Some("127.0.0.1")).await;
    assert!(
        rendered.dom_html.contains("<p id=\"probe\">"),
        "{}",
        rendered.dom_html
    );
    assert!(requests.is_empty(), "{requests:?}");
    renderer.close().await;
    drop(proxy);
}

// --- Nacharbeit F2: no page may render worse than before the addendum. ---------------------------
//
// The browser loads the main document itself only if it gets what the engine got. Otherwise the
// engine response is rendered exactly as before the addendum (replayed, the page counts as public):
// on a network or certificate error, a different status (redirect, authentication only the engine
// masters, server error) or no response within half the response timeout.

/// Renders `url` with the given engine response; the browser's requests are returned as well.
async fn render_engine_response(
    renderer: &Renderer,
    site: &TestSite,
    url: &str,
    engine: &MainResponse,
    address: Option<&str>,
    response_timeout_ms: u32,
) -> (
    Result<RenderedPage, os_render::RenderError>,
    Vec<RequestRecord>,
) {
    site.reset_request_log();
    let opts = RenderOpts {
        ajax_timeout_ms: 1_000,
        response_timeout_ms,
        screenshots: false,
        user_agent: Some("OpenSpider-F2".into()),
        request_identity: Some(Arc::new(FixtureIdentity)),
        main_response: Some(engine.clone()),
        main_response_address: address.map(|a| a.parse::<IpAddr>().unwrap()),
        ..RenderOpts::default()
    };
    let rendered = renderer.render(url, &opts).await;
    (rendered, site.requests())
}

async fn engine_response(site: &TestSite, path: &str) -> MainResponse {
    let engine = os_testsite::client::get_once(site.addr(), path)
        .await
        .unwrap();
    assert_eq!(engine.status, 200, "{path}");
    MainResponse {
        status: engine.status,
        headers: engine.headers,
        body: engine.body,
    }
}

fn main_document_status(rendered: &RenderedPage, url: &str) -> Option<u16> {
    rendered
        .network
        .iter()
        .find(|entry| entry.url == url)
        .map(|entry| entry.status)
}

// Case from the integration probe with the target protection (S1c): an HTTPS page on a host name
// pointing to loopback whose certificate only the engine's fetch accepts (test CA, or the setting
// "ignore certificate errors"). Before the addendum, the replayed engine response was rendered.
// The browser's own load fails with ERR_CERT_AUTHORITY_INVALID; the page is then rendered from the
// engine response, as before. The run without an address takes the pre-addendum path unchanged and
// gives the same document.
// spec: CRAWL-078
#[tokio::test]
async fn requires_chromium_https_page_with_certificate_only_the_engine_trusts_is_rendered() {
    let _lock = CHROMIUM.lock().await;
    let site = TestSite::start("render-private-address").await.unwrap();
    let renderer = requires_chromium().await;
    let engine = engine_response(&site, "/tls.html").await;
    let url = format!("https://site.test:{}/tls.html", site.port());
    let mut documents = Vec::new();
    for address in [None, Some("127.0.0.1")] {
        let (rendered, requests) =
            render_engine_response(&renderer, &site, &url, &engine, address, 10_000).await;
        let rendered = rendered.unwrap_or_else(|e| panic!("{address:?}: {e}"));
        assert!(
            rendered
                .dom_html
                .contains("<p id=\"probe\">tls-page script=ran</p>"),
            "{address:?}: {}",
            rendered.dom_html
        );
        assert!(rendered.dom_html.contains("<title>rendered</title>"));
        assert_eq!(rendered.final_url, url);
        assert!(!rendered.load_timed_out, "{address:?}");
        assert_eq!(main_document_status(&rendered, &url), Some(200));
        // The browser never completes a TLS handshake it does not trust: no request reaches the site.
        assert!(requests.is_empty(), "{address:?}: {requests:?}");
        documents.push(rendered.dom_html);
    }
    assert_eq!(documents[0], documents[1]);
    renderer.close().await;
}

// The browser reaches the page but gets another status than the engine did: a redirect the engine
// did not get, an authentication challenge (Digest) that only the engine's fetch answers, a server
// error. The page is rendered from the engine response (status 200, no redirect followed); the
// browser's request for the main document was made exactly once.
// spec: CRAWL-078
#[tokio::test]
async fn requires_chromium_other_status_for_the_browser_renders_the_engine_response() {
    let _lock = CHROMIUM.lock().await;
    let site = TestSite::start("render-private-address").await.unwrap();
    let renderer = requires_chromium().await;
    for path in ["/status-503.html", "/status-302.html", "/status-401.html"] {
        let engine = engine_response(&site, path).await;
        let url = format!("http://site.test:{}{path}", site.port());
        let (rendered, requests) =
            render_engine_response(&renderer, &site, &url, &engine, Some("127.0.0.1"), 10_000)
                .await;
        let rendered = rendered.unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(
            rendered
                .dom_html
                .contains("<p id=\"probe\">status-page</p>")
                && rendered.dom_html.contains("<title>rendered</title>"),
            "{path}: {}",
            rendered.dom_html
        );
        assert_eq!(rendered.final_url, url, "{path}");
        assert_eq!(main_document_status(&rendered, &url), Some(200), "{path}");
        assert!(
            !rendered.blocked.iter().any(|b| b.url == url),
            "{path}: {:?}",
            rendered.blocked
        );
        assert_eq!(
            count(&requests, "site.test", path),
            1,
            "{path}: {requests:?}"
        );
        assert_eq!(
            count(&requests, "site.test", "/elsewhere.html"),
            0,
            "{path}: {requests:?}"
        );
    }
    renderer.close().await;
}

// The browser's request for the main document gets no answer. Its share is half of the response
// timeout; then the page is navigated again with the replayed engine response, within the same
// response timeout (no second full timeout). The page renders from the engine response and the
// load completes; nothing of the abandoned navigation remains in the network capture.
// spec: CRAWL-078
#[tokio::test]
async fn requires_chromium_main_document_without_answer_falls_back_within_the_response_timeout() {
    let _lock = CHROMIUM.lock().await;
    let site = TestSite::start("render-private-address").await.unwrap();
    let renderer = requires_chromium().await;
    // The engine got the page; the server now leaves every further request unanswered.
    let engine = MainResponse {
        status: 200,
        headers: vec![("Content-Type".into(), "text/html".into())],
        body: b"<!doctype html><html><head><link rel=\"icon\" href=\"data:,\"><title>raw</title></head><body><p id=\"probe\">engine-copy</p><script>document.title = \"rendered\";</script></body></html>".to_vec(),
    };
    let url = format!("http://site.test:{}/hang.html", site.port());
    let (rendered, requests) =
        render_engine_response(&renderer, &site, &url, &engine, Some("127.0.0.1"), 4_000).await;
    let rendered = rendered.unwrap();
    assert!(
        rendered
            .dom_html
            .contains("<p id=\"probe\">engine-copy</p>")
            && rendered.dom_html.contains("<title>rendered</title>"),
        "{}",
        rendered.dom_html
    );
    assert!(!rendered.load_timed_out);
    assert_eq!(rendered.final_url, url);
    assert_eq!(
        rendered
            .network
            .iter()
            .filter(|entry| entry.url == url)
            .map(|entry| entry.status)
            .collect::<Vec<_>>(),
        vec![200]
    );
    assert!(rendered.blocked.is_empty(), "{:?}", rendered.blocked);
    assert_eq!(
        count(&requests, "site.test", "/hang.html"),
        1,
        "{requests:?}"
    );
    renderer.close().await;
}

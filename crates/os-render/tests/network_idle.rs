//! Warten auf Netzwerkruhe (CRAWL-150) mit echtem Chromium gegen die Seiten der Fixture `crawl-js` (paketeigen unter
//! render-r01). Gemessene Wartezeiten gegen eine feste Obergrenze stehen im Modul `zeitbudget`.
use os_render::{
    api::{IdleOpts, WaitResult},
    LaunchOpts, RenderOpts, RenderedPage, Renderer,
};
use os_testsite::TestSite;

static CHROMIUM: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const IDLE: IdleOpts = IdleOpts {
    window_ms: 500,
    max_ms: 10_000,
    ignore_open_ms: 2_000,
};

fn opts(idle: IdleOpts) -> RenderOpts {
    RenderOpts {
        // Bleibt ohne Wirkung, solange die Netzwerkruhe gewählt ist.
        ajax_timeout_ms: 60_000,
        page_timeout_ms: 60_000,
        idle: Some(idle),
        screenshots: false,
        ..RenderOpts::default()
    }
}

struct Fx {
    site: TestSite,
    renderer: Renderer,
    _lock: tokio::sync::MutexGuard<'static, ()>,
}
impl Fx {
    async fn new() -> Self {
        let lock = CHROMIUM.lock().await;
        Self {
            site: TestSite::start("render-r01").await.unwrap(),
            renderer: Renderer::launch(LaunchOpts::default())
                .await
                .expect("requires_chromium: install Chrome or set OPENSPIDER_CHROMIUM"),
            _lock: lock,
        }
    }
    async fn render(&self, path: &str, idle: IdleOpts) -> RenderedPage {
        self.renderer
            .render(&self.site.url(path), &opts(idle))
            .await
            .unwrap_or_else(|e| panic!("{path}: {e:?}"))
    }
}

// spec: CRAWL-150
#[tokio::test]
async fn requires_chromium_content_from_late_and_chained_requests_is_present() {
    let fx = Fx::new().await;
    let late = fx.render("/delayed.html?ms=2000", IDLE).await;
    assert_eq!(late.wait_result, WaitResult::Idle);
    assert!(late.dom_html.contains("id=\"status\">arrived"));
    assert!(late.timings.wait_ms >= 2_000, "{}", late.timings.wait_ms);

    let chain = fx.render("/chain3.html", IDLE).await;
    assert_eq!(chain.wait_result, WaitResult::Idle);
    for text in ["<li>eins</li>", "<li>zwei</li>", "<li>drei</li>"] {
        assert!(chain.dom_html.contains(text), "{text}: {}", chain.dom_html);
    }
    assert!(!chain.dom_html.contains("openspider"));
    fx.renderer.close().await;
}

// spec: CRAWL-150
#[tokio::test]
async fn requires_chromium_endless_activity_ends_at_the_upper_limit() {
    let fx = Fx::new().await;
    let limit = IdleOpts {
        max_ms: 3_000,
        ..IDLE
    };
    for path in ["/polling.html", "/busy.html"] {
        let page = fx.render(path, limit).await;
        assert_eq!(page.wait_result, WaitResult::MaxReached, "{path}");
        assert!(page.timings.wait_ms >= 3_000, "{path}");
        assert!(page.dom_html.contains("<h1>"), "{path}");
    }
    // Die Uhr läuft erst 3 s nach `load` an: Nur ein Ruhefenster über 3 s bemerkt sie.
    let clock = fx
        .render(
            "/clock.html",
            IdleOpts {
                window_ms: 5_000,
                max_ms: 4_000,
                ..IDLE
            },
        )
        .await;
    assert_eq!(clock.wait_result, WaitResult::MaxReached);
    assert!(clock.timings.wait_ms >= 4_000);
    assert!(!clock.dom_html.contains("id=\"clock\">0<"));
    let default_limit = fx
        .render(
            "/clock.html",
            IdleOpts {
                window_ms: 5_000,
                ..IDLE
            },
        )
        .await;
    assert_eq!(default_limit.wait_result, WaitResult::MaxReached);
    assert!(default_limit.timings.wait_ms >= 10_000);
    fx.renderer.close().await;
}

// spec: CRAWL-150
#[tokio::test]
async fn requires_chromium_permanent_connections_do_not_prevent_idle() {
    let fx = Fx::new().await;
    let socket = websocket_server().await;
    let page = fx
        .render(&format!("/websocket.html?ws=ws://{socket}/"), IDLE)
        .await;
    assert_eq!(page.wait_result, WaitResult::Idle);
    assert!(
        page.dom_html.contains("data-socket=\"open\""),
        "{}",
        page.dom_html
    );
    // Eine nie beantwortete Anfrage zählt nur `ignore_open` lang, ein EventSource gar nicht.
    let hanging = fx.render("/hanging.html", IDLE).await;
    assert_eq!(hanging.wait_result, WaitResult::Idle);
    assert!(hanging.timings.wait_ms >= 2_000);
    fx.renderer.close().await;
}

// spec: CRAWL-150, CRAWL-080
#[tokio::test]
async fn requires_chromium_a_page_without_load_ends_after_response_timeout_and_upper_limit() {
    let fx = Fx::new().await;
    let mut o = opts(IdleOpts {
        max_ms: 1_000,
        ..IDLE
    });
    o.response_timeout_ms = 3_000;
    let page = fx
        .renderer
        .render(&fx.site.url("/never-load.html"), &o)
        .await
        .unwrap();
    assert!(page.load_timed_out);
    assert_eq!(page.wait_result, WaitResult::MaxReached);
    assert!(page.dom_html.contains("partial DOM"));
    assert!(page.timings.total_ms >= 4_000);
    fx.renderer.close().await;
}

// spec: CRAWL-150, CRAWL-080
#[tokio::test]
async fn requires_chromium_the_fixed_wait_stays_as_it_was() {
    let fx = Fx::new().await;
    let fixed = RenderOpts {
        ajax_timeout_ms: 1_000,
        screenshots: false,
        ..RenderOpts::default()
    };
    let page = fx
        .renderer
        .render(&fx.site.url("/static.html"), &fixed)
        .await
        .unwrap();
    assert_eq!(page.wait_result, WaitResult::Fixed);
    assert_eq!(page.timings.wait_ms, 1_000);
    for idle in [
        IdleOpts {
            window_ms: 50,
            ..IDLE
        },
        IdleOpts {
            max_ms: 61_000,
            ..IDLE
        },
    ] {
        assert!(fx
            .renderer
            .render(&fx.site.url("/static.html"), &opts(idle))
            .await
            .is_err());
    }
    fx.renderer.close().await;
}

mod zeitbudget {
    use super::*;

    // spec: CRAWL-150
    #[tokio::test]
    async fn requires_chromium_idle_pages_are_taken_shortly_after_the_window() {
        let fx = Fx::new().await;
        let window = IDLE.window_ms;
        let page = fx.render("/static.html", IDLE).await;
        assert_eq!(page.wait_result, WaitResult::Idle);
        assert!(
            (window..=window + 300).contains(&page.timings.wait_ms),
            "{}",
            page.timings.wait_ms
        );
        let late = fx.render("/delayed.html?ms=2000", IDLE).await;
        assert!(
            (2_000..=2_000 + window + 300).contains(&late.timings.wait_ms),
            "{}",
            late.timings.wait_ms
        );
        fx.renderer.close().await;
    }

    // spec: CRAWL-150
    #[tokio::test]
    async fn requires_chromium_the_waits_sum_up_to_less_than_half_of_the_fixed_wait() {
        let fx = Fx::new().await;
        let pages = [
            "/static.html",
            "/csr.html",
            "/errors.html",
            "/viewport.html",
            "/chain3.html",
            "/delayed.html?ms=2000",
        ];
        let mut sum = 0;
        for path in pages {
            sum += fx.render(path, IDLE).await.timings.wait_ms;
        }
        let fixed = 5_000 * pages.len() as u32;
        assert!(sum * 2 < fixed, "{sum} ms von {fixed} ms");
        fx.renderer.close().await;
    }
}

/// Nimmt WebSocket-Verbindungen an und hält sie offen, ohne etwas zu senden.
async fn websocket_server() -> std::net::SocketAddr {
    use base64::{prelude::BASE64_STANDARD, Engine};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(stream.read_u8().await?);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let key = head
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .find(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-key"))
                    .map(|(_, v)| v.trim())
                    .unwrap_or_default();
                let accept = BASE64_STANDARD.encode(sha1(
                    format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
                ));
                stream
                    .write_all(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").as_bytes())
                    .await?;
                // Offen halten, bis der Browser schließt.
                while stream.read(&mut [0; 64]).await? > 0 {}
                std::io::Result::Ok(())
            });
        }
    });
    addr
}

/// SHA-1 nur für den WebSocket-Handshake des Testservers (keine Abhängigkeit dafür).
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend((data.len() as u64 * 8).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 80];
        for (i, word) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes(word.try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (state, value) in h.iter_mut().zip([a, b, c, d, e]) {
            *state = state.wrapping_add(value);
        }
    }
    let mut out = [0; 20];
    for (bytes, word) in out.chunks_mut(4).zip(h) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    out
}

// Infrastruktur des Testservers: Beispiel aus RFC 3174.
#[test]
fn sha1_matches_the_reference_value() {
    assert_eq!(sha1(b"abc")[..4], [0xA9, 0x99, 0x3E, 0x36]);
}

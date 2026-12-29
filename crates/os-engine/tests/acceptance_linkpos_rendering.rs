//! Unabhängige Abnahme INTEG-085, Teil 3: „Im Rendering-Modus gilt die Position im gerenderten DOM.“ Mit echtem Chromium.
// acceptance: independent

mod acceptance_linkpos_support;

use acceptance_linkpos_support::*;
use os_model::{CrawlConfig, RenderingMode};

const SITE: &str = "http://site.test/";

/// Im Quelltext steht /wird-fuss im Content und /wird-inhalt im Footer; das Skript tauscht beide und fügt je einen Link hinzu.
fn web() -> Web {
    let script = "<script>\
        const main = document.querySelector('main'), foot = document.querySelector('footer');\
        const a = main.querySelector('a'), b = foot.querySelector('a');\
        foot.appendChild(a); main.appendChild(b);\
        const add = (to, url) => { const l = document.createElement('a'); l.href = url; l.textContent = url; to.appendChild(l); };\
        add(foot, '/js-fuss'); add(main, '/js-inhalt');\
        </script>";
    let body = main_links(&["/wird-fuss"]) + &footer_links(&["/wird-inhalt"]) + script;
    let mut web = Web::default().page("/", "", &body);
    for p in ["/wird-fuss", "/wird-inhalt", "/js-fuss", "/js-inhalt"] {
        web = web.page(p, "", "<p>Ziel</p>");
    }
    web
}

fn rendering(store: bool) -> CrawlConfig {
    let mut cfg = config(vec![footer()]);
    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.ajax_timeout_s = 1.0;
    cfg.rendering.screenshots.enabled = false;
    cfg.link_positions.store = store;
    cfg
}

// spec: INTEG-085
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_position_in_the_rendered_dom_decides() {
    os_render::provision::resolve(None)
        .unwrap_or_else(|e| panic!("CHROMIUM FEHLT, der Test ist nicht gelaufen: {e}"));
    // Gegenprobe ohne Rendering: Es gilt der Quelltext.
    let site = web().start().await;
    site.spider(&config(vec![footer()]), SITE).await;
    assert_eq!(site.asked(), set(&["site.test/", "site.test/wird-fuss"]));

    for store in [true, false] {
        let site = web().start().await;
        let crawl = site.spider(&rendering(store), SITE).await;
        for (target, blocked) in [
            ("/wird-inhalt", false),
            ("/js-inhalt", false),
            ("/wird-fuss", true),
            ("/js-fuss", true),
        ] {
            // Im Rendering-Modus darf der Browser Seiten selbst laden, deshalb zählt hier nur, ob das Ziel angefragt wurde.
            assert_eq!(
                site.has(&format!("site.test{target}")),
                !blocked,
                "{target}, speichern: {store}"
            );
            let named = crawl
                .rows()
                .iter()
                .any(|r| r.target.ends_with(target) && r.rule.as_deref() == Some("Kein Footer"));
            assert_eq!(named, blocked, "{target}, speichern: {store}");
        }
    }
}

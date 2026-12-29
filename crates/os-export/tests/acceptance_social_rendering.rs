//! Unabhängige Abnahme im Rendering-Modus (startet Chromium): Social-Angaben (03 TECH-320) und leere Link-Elemente
//! (TECH-147) werden am gerenderten HTML bewertet. Erwartungen ausschließlich aus der Spec.
// acceptance: independent

#[path = "acceptance_social_support/mod.rs"]
mod support;

use os_model::{CrawlConfig, RenderingMode};
use support::*;

// spec: TECH-320
// spec: TECH-147
// acceptance: independent
#[tokio::test]
async fn rendered_html_decides_about_social_metadata_and_empty_links() {
    let mut s = Site::new();
    s.start(
        &og("title", "Quelltext"),
        r#"<a id="spaet" href="/a"></a><a href="/b"><span class="icon"></span></a>
<script>
document.querySelector('meta[property="og:title"]').content = "Gerendert";
const m = document.createElement("meta");
m.setAttribute("property", "og:type"); m.content = "website";
document.head.appendChild(m);
document.getElementById("spaet").textContent = "Warenkorb";
</script>"#,
    );
    let mut cfg = CrawlConfig::default();
    cfg.extraction.social_images = false;
    cfg.limits.max_depth = Some(0);
    let raw = s.crawl(&cfg).await;
    assert_eq!(raw.text("Social", "/", "OG Title"), "Quelltext");
    assert_eq!(raw.text("Social", "/", "OG Type"), "");
    assert_eq!(raw.text("Links", "/", "Empty Anchor Tags"), "2");

    cfg.rendering.mode = RenderingMode::JavaScript;
    cfg.rendering.screenshots.enabled = false;
    let rendered = s.crawl(&cfg).await;
    assert_eq!(rendered.text("Social", "/", "OG Title"), "Gerendert");
    assert_eq!(rendered.text("Social", "/", "OG Type"), "website");
    assert_eq!(rendered.text("Links", "/", "Empty Anchor Tags"), "1");
}

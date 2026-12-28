//! Druck eines Berichts als PDF (08 AI-107): Text bleibt Text, Hauptabschnitte sind Lesezeichen, nichts verlässt den Rechner.
use os_render::print::html_to_pdf;
use os_render::{LaunchOpts, RenderError};
use os_testsite::TestSite;

// Echte Browsertests sind Pflicht; ohne Chromium schlägt der Test fehl.
// spec: AI-107
#[tokio::test]
async fn requires_chromium_prints_without_scripts_and_without_requests() {
    let site = TestSite::start("render-r01").await.unwrap();
    let html = format!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Plan</title></head><body>\
         <h1>Bericht</h1><h2>Kurzfazit</h2><p id=\"p\">Alles gut</p><img src=\"{0}\"><h2>Anhang</h2>\
         <script>fetch('{0}')</script></body></html>",
        site.url("/")
    );
    let pdf = html_to_pdf(&html, LaunchOpts::default()).await.unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let contains = |needle: &[u8]| pdf.windows(needle.len()).any(|w| w == needle);
    // Gliederung und eingebettete Schrift statt eines Bildes der Seite.
    assert!(contains(b"/Outlines"));
    assert!(contains(b"/Font"));
    assert!(site.requests().is_empty(), "{:?}", site.requests());
}

// spec: AI-107
#[tokio::test]
async fn missing_chromium_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let opts = LaunchOpts {
        chromium_path: Some(dir.path().join("fehlt")),
        ..LaunchOpts::default()
    };
    let error = html_to_pdf("<p>x</p>", opts).await.unwrap_err();
    assert!(matches!(error, RenderError::ChromiumMissing { .. }));
}

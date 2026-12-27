//! Druck eines selbst erzeugten HTML-Dokuments als PDF (08 AI-107). Das Dokument kommt aus dem Speicher; die Seite ruft
//! nichts aus dem Netz ab und führt keine Skripte aus. Der Text bleibt Text (durchsuchbar), die Überschriften werden Lesezeichen.
use std::time::Duration;

use chromiumoxide::cdp::browser_protocol::emulation::SetScriptExecutionDisabledParams;
use chromiumoxide::cdp::browser_protocol::network::{
    BlockPattern, EnableParams, SetBlockedUrLsParams,
};
use chromiumoxide::cdp::browser_protocol::page::{PrintToPdfParams, SetDocumentContentParams};

use crate::api::{LaunchOpts, RenderError, Renderer};

/// Frist für Aufbau und Druck eines Dokuments.
const PRINT_TIMEOUT: Duration = Duration::from_secs(60);

fn protocol(e: impl std::fmt::Display) -> RenderError {
    RenderError::Protocol(e.to_string())
}

/// Druckt `html` mit einem eigenen, danach beendeten Chromium. Ohne Chromium: [`RenderError::ChromiumMissing`].
pub async fn html_to_pdf(html: &str, opts: LaunchOpts) -> Result<Vec<u8>, RenderError> {
    let renderer = Renderer::launch(opts).await?;
    let result = tokio::time::timeout(PRINT_TIMEOUT, print(&renderer, html))
        .await
        .unwrap_or_else(|_| Err(RenderError::Timeout("PDF".into())));
    renderer.close().await;
    result
}

async fn print(renderer: &Renderer, html: &str) -> Result<Vec<u8>, RenderError> {
    let (page, _) = renderer.open_login_page().await?;
    page.execute(SetScriptExecutionDisabledParams::new(true))
        .await
        .map_err(protocol)?;
    page.execute(EnableParams::default())
        .await
        .map_err(protocol)?;
    let blocked = SetBlockedUrLsParams::builder()
        .url_pattern(BlockPattern::new("http://*:*/*", true))
        .url_pattern(BlockPattern::new("https://*:*/*", true))
        .build();
    page.execute(blocked).await.map_err(protocol)?;
    let frame = page
        .mainframe()
        .await
        .map_err(protocol)?
        .ok_or_else(|| protocol("Seite ohne Hauptrahmen"))?;
    page.execute(SetDocumentContentParams::new(frame, html))
        .await
        .map_err(protocol)?;
    let params = PrintToPdfParams::builder()
        .print_background(true)
        .prefer_css_page_size(true)
        .paper_width(8.27)
        .paper_height(11.69)
        .generate_tagged_pdf(true)
        .generate_document_outline(true)
        .build();
    page.pdf(params).await.map_err(protocol)
}

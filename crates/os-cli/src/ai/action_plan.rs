//! Maßnahmenplan als Datei (08 AI-107, 06 OUT-194): derselbe Weg wie `ai.auditExport` der App, Inhalt aus
//! `os_export::ai_report`, PDF-Druck über `os_render::print`.
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use os_export::ai_report::{self, Style};
use os_model::ai::audit::ActionPlan;
use os_store::CrawlFile;

/// Hinweis zu Fehlern mit Chromium.
const INSTALL: &str = "Chromium installieren: openspider --install-browser";

/// Format des Maßnahmenplans; alle anderen Exporte kennen diese Formate nicht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlanFormat {
    #[default]
    Markdown,
    Html,
    Pdf,
    Docx,
}

impl PlanFormat {
    /// Gültige Werte von `--export-format`, wie sie in Meldungen stehen.
    pub const NAMES: &'static str = "md, html, pdf, docx";

    /// Wert von `--export-format` in Kleinbuchstaben.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "md" => Self::Markdown,
            "html" => Self::Html,
            "pdf" => Self::Pdf,
            "docx" => Self::Docx,
            _ => return None,
        })
    }

    /// Dateiendung, zugleich der Name des Formats.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Html => "html",
            Self::Pdf => "pdf",
            Self::Docx => "docx",
        }
    }
}

fn launch_opts(chromium_path: Option<&str>) -> os_render::LaunchOpts {
    os_render::LaunchOpts {
        chromium_path: chromium_path.map(Into::into),
        ..Default::default()
    }
}

/// Prüft vor einem KI-Lauf, ob sich dessen Plan drucken lässt.
pub fn check_pdf(chromium_path: Option<&str>) -> Result<(), String> {
    os_render::api::check_available(&launch_opts(chromium_path))
        .map_err(|e| format!("PDF des Maßnahmenplans: {e}; {INSTALL}"))
}

fn docx(plan: &ActionPlan) -> std::io::Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in ai_report::to_docx_parts(plan, &Style::default()) {
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        zip.write_all(&bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// Schreibt den Maßnahmenplan des letzten Laufs; `None`, wenn die Crawl-Datei keinen hat.
pub async fn export(
    file: &CrawlFile,
    out: &Path,
    format: PlanFormat,
    chromium_path: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    let Some(plan) = os_ai::tasks::audit::run::load_plan(file).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let html = || ai_report::to_html(&plan, &Style::default());
    let bytes = match format {
        PlanFormat::Markdown => ai_report::to_markdown(&plan).into_bytes(),
        PlanFormat::Html => html().into_bytes(),
        PlanFormat::Docx => docx(&plan).map_err(|e| format!("DOCX: {e}"))?,
        PlanFormat::Pdf => os_render::print::html_to_pdf(&html(), launch_opts(chromium_path))
            .await
            .map_err(|e| match e {
                os_render::RenderError::ChromiumMissing { .. } => format!("PDF: {e}; {INSTALL}"),
                _ => format!("PDF: {e}"),
            })?,
    };
    let path = out.join(ai_report::file_name(&plan, format.extension()));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(path))
}

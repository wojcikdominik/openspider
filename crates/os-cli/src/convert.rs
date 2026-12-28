//! `--convert-config <eingabe> <ausgabe>` (OUT-288): wandelt ein Konfigurationsprofil zwischen TOML und JSON um.
//! Lesen, Prüfen und Schreiben sind dieselben Wege wie bei `--config` und in der App.

use std::path::Path;

use os_model::config::{has_comments, ProfileFormat};
use os_model::CrawlConfig;

use crate::args::RunArgs;
use crate::exit::{CliError, Exit};

/// Führt die Umwandlung aus; Hinweise und Warnungen gehen nach stderr.
pub fn run(args: &RunArgs) -> Result<String, CliError> {
    let [input, output] = args.convert_config.as_deref().unwrap_or_default() else {
        return Err(CliError::usage(
            "--convert-config erwartet zwei Dateien: <eingabe> <ausgabe>",
        ));
    };
    let source = std::fs::read_to_string(input).map_err(|e| {
        CliError::usage(format!(
            "Konfigurationsdatei: {}: Datei nicht lesbar: {e}",
            input.display()
        ))
    })?;
    let loaded = CrawlConfig::load_str(&source).map_err(|mut e| {
        e.file = Some(input.clone());
        CliError::usage(format!("Konfigurationsdatei: {e}"))
    })?;
    let report = loaded.validate();
    if !report.errors.is_empty() {
        let lines: Vec<String> = report
            .errors
            .iter()
            .map(|e| format!("Konfiguration: {e}"))
            .collect();
        return Err(CliError::usage(lines.join("\n")));
    }
    if !args.quiet {
        for w in loaded.warnings.iter().chain(&report.warnings) {
            eprintln!("Warnung: Konfiguration: {w}");
        }
        if has_comments(&source) {
            eprintln!("Hinweis: Die Kommentare der Eingabe gehen bei der Umwandlung verloren");
        }
    }
    refuse_existing(output, args.overwrite)?;
    loaded.config.save_file(output).map_err(|e| CliError {
        exit: Exit::CrawlFailed,
        message: e.to_string(),
    })?;
    let format = match ProfileFormat::for_output(output) {
        ProfileFormat::Json => "JSON",
        ProfileFormat::Toml => "TOML",
    };
    Ok(format!(
        "Konfiguration als {format} geschrieben: {}",
        output.display()
    ))
}

/// Eine vorhandene Datei wird wie bei den Exporten nur mit `--overwrite` ersetzt.
fn refuse_existing(output: &Path, overwrite: bool) -> Result<(), CliError> {
    if output.symlink_metadata().is_ok() && !overwrite {
        return Err(CliError::usage(format!(
            "{} gibt es schon – mit --overwrite ersetzen",
            output.display()
        )));
    }
    Ok(())
}

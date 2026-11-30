//! M4-F02b (Klärung K4-89, Entscheidung des Orchestrators zu Meldung 2, 30.11.2026): Kein Produktivcode baut einen
//! MCP-Kontext oder -Server ohne Quelle des Schalters „KI (Vorschau)“. `ToolContext::new` und `cli::build_server`
//! zeigen alle Tabs und sind nur für Tests und Einbettungen ohne Schalter gedacht; Produktivcode nutzt
//! `ToolContext::for_server` bzw. `cli::build_server_with_switch` mit Pflichtargument für die Quelle.
//!
//! Fixture: die Rust-Quellen des Repositorys (`crates/*/src`, `apps/desktop/src-tauri/src`), ohne `#[cfg(test)]`-Blöcke
//! und ohne die Testordner.
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Quelltext ohne `#[cfg(test)]`-Elemente (Klammerzählung ab dem Attribut bis zum Ende des folgenden Blocks).
fn production_lines(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut skip = false;
    let mut depth: i64 = 0;
    let mut opened = false;
    for (i, line) in text.lines().enumerate() {
        if !skip && line.trim_start().starts_with("#[cfg(test)]") {
            skip = true;
            depth = 0;
            opened = false;
            continue;
        }
        if skip {
            for c in line.chars() {
                match c {
                    '{' => {
                        depth += 1;
                        opened = true;
                    }
                    '}' => depth -= 1,
                    _ => {}
                }
            }
            // Ein Element ohne Block (`#[cfg(test)] use …;`, `#[cfg(test)] mod x;`) endet am Semikolon.
            if (opened && depth <= 0) || (!opened && line.trim_end().ends_with(';')) {
                skip = false;
            }
            continue;
        }
        let code = line.split("//").next().unwrap_or_default();
        out.push((i + 1, code.to_string()));
    }
    out
}

// spec: UI-004 [M4]
// spec: AGENT-030
// Nachtrag 29.11.2026 (K4-89): Ohne bekannte Schalterstellung zeigt kein ausgelieferter Server KI-Tabs, weil jeder
// Produktiv-Aufrufer die Quelle des Schalters übergeben muss.
#[test]
fn no_production_code_builds_an_mcp_context_without_a_switch_source() {
    let root = root();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        rust_files(&entry.path().join("src"), &mut files);
    }
    rust_files(&root.join("apps/desktop/src-tauri/src"), &mut files);
    assert!(files.len() > 100, "{} Quelldateien", files.len());
    let mut found = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        for (line, code) in production_lines(&text) {
            let calls_new = code.contains("ToolContext::new(");
            let calls_build = code.contains("build_server(") && !code.contains("fn build_server(");
            if calls_new || calls_build {
                found.push(format!(
                    "{}:{line}: {}",
                    file.strip_prefix(&root).unwrap_or(file).display(),
                    code.trim()
                ));
            }
        }
    }
    // Die einzige erlaubte Stelle: `ToolContext::for_server` selbst baut über `new` und setzt die Quelle.
    found.retain(|f| !f.starts_with("crates/os-mcp/src/tool.rs:"));
    assert!(
        found.is_empty(),
        "Produktivcode ohne Schalterquelle (ToolContext::for_server bzw. build_server_with_switch verwenden):\n{}",
        found.join("\n")
    );
}

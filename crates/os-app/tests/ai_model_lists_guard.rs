//! Wächter zu 08 AI-011 (Klarstellung 27.12.2026): Jeder Weg zu einem KI-Anbieter lädt fehlende Modelllisten. Geprüft wird
//! der Quelltext, damit eine neue Aufgabe nicht wieder nur mit „Verbinden“ läuft.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
use std::path::{Path, PathBuf};

/// Funktionen, die `run_env` ohne `ai_models` nutzen dürfen: Sie senden nichts.
const SENDS_NOTHING: &[(&str, &str)] = &[
    // Nur, ob die Datei passende Seitenvektoren hat.
    ("ai_links.rs", "links_list"),
    // Rechnet nur mit einer schon geladenen Liste.
    ("ai_suggest.rs", "known_plans"),
    // Der Baustein selbst.
    ("ai_models.rs", "estimate_env"),
];

/// Dateien, die Adapter ohne die geladenen Listen bauen dürfen.
const RAW_ADAPTERS: &[&str] = &["os-ai/src/run/env.rs", "os-ai/src/run/lists.rs"];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn code_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| !l.trim_start().starts_with("//"))
}

/// Funktionen auf oberster Ebene einer Datei mit ihrem Text.
fn functions(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in code_lines(text) {
        let name = (!line.starts_with(char::is_whitespace))
            .then(|| line.split_once("fn "))
            .flatten()
            .map(|(_, rest)| {
                rest.chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect()
            });
        match (name, out.last_mut()) {
            (Some(name), _) => out.push((name, format!("{line}\n"))),
            (None, Some((_, body))) => {
                body.push_str(line);
                body.push('\n');
            }
            (None, None) => {}
        }
    }
    out
}

/// Ruft die Funktion `run_env` auf, ohne die Listen über `ai_models` zu laden oder anzunehmen?
fn unprepared(name: &str, body: &str) -> bool {
    let calls = body.contains("run_env(") && name != "run_env";
    let handled = ["ai_models::prepare(", "ai_models::loader("]
        .iter()
        .any(|m| body.contains(m));
    calls && !handled
}

// spec: AI-011 [M4]
#[test]
fn every_command_loads_missing_model_lists() {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut calls = 0;
    let mut bad = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let short = file.file_name().unwrap().to_str().unwrap().to_string();
        for (name, body) in functions(&text) {
            calls += usize::from(body.contains("run_env("));
            let allowed = SENDS_NOTHING.contains(&(short.as_str(), name.as_str()));
            if unprepared(&name, &body) && !allowed {
                bad.push(format!("{short}: {name}"));
            }
        }
    }
    assert!(calls > 10, "Suche findet die Aufrufe nicht mehr: {calls}");
    assert!(
        bad.is_empty(),
        "`run_env` ohne `ai_models::prepare` (Lauf) bzw. statt `ai_models::estimate_env` (Voranschlag): {bad:?}"
    );
}

// spec: AI-011 [M4]
// `RunEnv::adapters` gibt die geladenen Listen weiter, `ProviderSetup::adapters` nicht.
#[test]
fn runs_use_the_adapters_with_the_loaded_lists() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap() {
        sources(&entry.unwrap().path().join("src"), &mut files);
    }
    let mut seen = 0;
    let mut bad = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let code: String = code_lines(&text)
            .flat_map(|l| l.chars().filter(|c| !c.is_whitespace()))
            .collect();
        if code.contains("providers.adapters()") {
            let path = file.to_string_lossy().replace('\\', "/");
            match RAW_ADAPTERS.iter().any(|a| path.ends_with(a)) {
                true => seen += 1,
                false => bad.push(path),
            }
        }
    }
    assert_eq!(seen, RAW_ADAPTERS.len(), "Suche findet die Bausteine nicht");
    assert!(bad.is_empty(), "`env.adapters()` verwenden: {bad:?}");
}

#[test]
fn the_guard_finds_a_command_without_the_lists() {
    let text = "/// Text\nasync fn bad(app: &App) {\n    let env = run_env(app)?;\n}\n\npub fn good() {\n    // run_env\n    \
                let env = run_env(app)?;\n    super::ai_models::prepare(app, env);\n}\n";
    let found: Vec<String> = functions(text)
        .into_iter()
        .filter(|(n, b)| unprepared(n, b))
        .map(|(n, _)| n)
        .collect();
    assert_eq!(found, ["bad"]);
}

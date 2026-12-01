//! acceptance: independent – Schalter „KI“ ab 1.1 in der Kommandozeile (05 UI-004, Nachtrag 01.12.2026, K4-19: „CLI und
//! MCP ohne Oberfläche folgen derselben Einstellung und demselben Standard“; Nachtrag SCHALTER-N1/N2; Nachtrag 29.11.2026,
//! K4-89: aus = nichts von der KI auf allen Ausgabewegen).
//!
//! Das Programm `openspider` läuft mit eigenem Datenordner (`OPENSPIDER_HOME`), eigenem `HOME`, Geheimnissen nur im
//! Arbeitsspeicher und ohne KI-Schlüssel aus der Umgebung. Sichtbar wird der Schalter an zwei Ausgabewegen:
//! - Katalog: `--list-exports --json` (Namen für `--export-tabs`/`--bulk-export`), KI-Namen beginnen mit einem KI-Tab.
//! - Export: Report „Crawl Overview“ einer gespeicherten Crawl-Datei (Abschnitt je Tab, OUT-080).
//!
//! Zustände: leerer Datenordner (Standard), 1.0.x-Datei ohne Schlüssel, gespeichertes „aus“, unlesbare `settings.toml`,
//! nur `settings.toml.broken`, danach eine lesbare Datei, die den Wert nennt.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// 05 UI-004, Nachtrag K4-106: in 1.1 drei KI-Tabs (vorher vier mit dem Platzhalter „AI“).
const AI_TABS: [&str; 3] = ["AI Decisions", "AI Suggestions", "AI Search"];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/ai/k4-19-acceptance")
        .join(name)
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Run {
    fn dump(&self) -> String {
        format!(
            "exit {}\n--- stdout ---\n{}\n--- stderr ---\n{}",
            self.code, self.stdout, self.stderr
        )
    }
}

/// Isolierte Umgebung: Datenordner, Home und Arbeitsordner je Test.
struct Iso {
    root: tempfile::TempDir,
}

impl Iso {
    fn new() -> Iso {
        let iso = Iso {
            root: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir_all(iso.home()).unwrap();
        std::fs::create_dir_all(iso.user_home()).unwrap();
        std::fs::create_dir_all(iso.work()).unwrap();
        iso
    }
    fn home(&self) -> PathBuf {
        self.root.path().join("data")
    }
    fn user_home(&self) -> PathBuf {
        self.root.path().join("user")
    }
    fn work(&self) -> PathBuf {
        self.root.path().join("work")
    }
    fn out(&self) -> PathBuf {
        self.work().join("out")
    }
    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_openspider"));
        cmd.env("OPENSPIDER_HOME", self.home())
            .env("HOME", self.user_home())
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .env_remove("OPENSPIDER_LOG")
            .env_remove("RUST_LOG")
            .env_remove("OPENSPIDER_AI_KEY_ANTHROPIC")
            .env_remove("OPENSPIDER_AI_KEY_OPENAI")
            .env_remove("OPENSPIDER_AI_KEY_OPENROUTER")
            .current_dir(self.work())
            .stdin(Stdio::null());
        cmd
    }
    fn run(&self, args: &[String]) -> Run {
        let out = self
            .command()
            .args(args)
            .output()
            .expect("openspider startbar");
        Run {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }
    async fn run_async(&self, args: Vec<String>) -> Run {
        let mut cmd = self.command();
        cmd.args(&args);
        let out = tokio::task::spawn_blocking(move || cmd.output().expect("openspider startbar"))
            .await
            .unwrap();
        Run {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }
    fn settings(&self) -> PathBuf {
        self.home().join("settings.toml")
    }
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).collect()
}

fn is_ai_name(name: &str) -> bool {
    let tab = name.split_once(':').map_or(name, |(t, _)| t).trim();
    AI_TABS.contains(&tab)
}

/// KI-Namen in `--list-exports --json`.
fn listed_ai_names(iso: &Iso) -> Vec<String> {
    let run = iso.run(&strings(&["--list-exports", "--json"]));
    assert_eq!(run.code, 0, "{}", run.dump());
    let v: serde_json::Value =
        serde_json::from_str(&run.stdout).unwrap_or_else(|e| panic!("{e}: {}", run.dump()));
    let mut names = Vec::new();
    for key in ["export-tabs", "bulk-export"] {
        let list = v[key]
            .as_array()
            .unwrap_or_else(|| panic!("{key}: {}", run.dump()));
        assert!(!list.is_empty(), "{key} leer: {}", run.dump());
        names.extend(
            list.iter()
                .filter_map(|n| n.as_str())
                .filter(|n| is_ai_name(n))
                .map(str::to_string),
        );
    }
    names
}

const UNREADABLE: &str =
    "[general]\nlanguage = \"de\"\n[ai_app]\npreview_enabled = true\n[appearance\nzoom_pct = = 1\n";

// spec: UI-004 [M4]
// acceptance: independent
// Katalog der CLI: Standard (leerer Datenordner) und 1.0.x-Datei → KI-Namen vorhanden; gespeichertes „aus“ → keine.
#[test]
fn the_cli_catalog_follows_the_default_and_a_stored_off() {
    let empty = Iso::new();
    let on = listed_ai_names(&empty);
    assert!(!on.is_empty(), "Standard an: KI-Exporte im Katalog");
    for tab in ["AI Decisions", "AI Search"] {
        assert!(
            on.iter().any(|n| n.starts_with(&format!("{tab}:"))),
            "{tab} fehlt: {on:?}"
        );
    }

    let legacy = Iso::new();
    std::fs::copy(fixture("settings-1.0.4.toml"), legacy.settings()).unwrap();
    let before = std::fs::read(legacy.settings()).unwrap();
    assert_eq!(
        listed_ai_names(&legacy),
        on,
        "1.0.x-Datei ohne Schlüssel → an"
    );
    assert_eq!(
        std::fs::read(legacy.settings()).unwrap(),
        before,
        "die CLI schreibt die Einstellungsdatei beim Lesen nicht um"
    );

    let off = Iso::new();
    std::fs::write(off.settings(), "[ai_app]\npreview_enabled = false\n").unwrap();
    assert_eq!(
        listed_ai_names(&off),
        Vec::<String>::new(),
        "gespeichertes „aus“"
    );
}

// spec: UI-004 [M4]
// acceptance: independent
// SCHALTER-N1/N2 in der CLI: unlesbare `settings.toml` → aus (und die CLI läuft); nur `settings.toml.broken` → aus;
// daneben eine lesbare `settings.toml`, die „an“ nennt → an.
#[test]
fn the_cli_turns_the_switch_off_for_an_unreadable_or_broken_settings_file() {
    let unreadable = Iso::new();
    std::fs::write(unreadable.settings(), UNREADABLE).unwrap();
    assert_eq!(
        listed_ai_names(&unreadable),
        Vec::<String>::new(),
        "unlesbare Datei → aus"
    );

    let broken = Iso::new();
    std::fs::write(broken.home().join("settings.toml.broken"), UNREADABLE).unwrap();
    assert_eq!(
        listed_ai_names(&broken),
        Vec::<String>::new(),
        "nur settings.toml.broken → aus"
    );
    std::fs::write(broken.settings(), "[ai_app]\npreview_enabled = true\n").unwrap();
    assert!(
        !listed_ai_names(&broken).is_empty(),
        "lesbare Datei nennt „an“ → an"
    );
}

/// Abschnitte (erste Spalte) aller CSV-Dateien unter `dir`, die einen KI-Tab nennen.
fn ai_sections(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut csvs = 0;
    for entry in walk(dir) {
        if entry.extension().is_some_and(|e| e == "csv") {
            csvs += 1;
            let text = std::fs::read_to_string(&entry).unwrap();
            for line in text.lines() {
                let first = line
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim_matches('"')
                    .trim();
                let first = first.trim_start_matches('\u{feff}');
                if AI_TABS.contains(&first) && !found.contains(&first.to_string()) {
                    found.push(first.to_string());
                }
            }
        }
    }
    assert!(csvs > 0, "kein CSV unter {}", dir.display());
    found
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

fn crawl_files(dir: &Path) -> Vec<PathBuf> {
    walk(dir)
        .into_iter()
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".ospider") && !n.contains(".bak."))
        })
        .collect()
}

async fn overview(iso: &Iso, crawl: &Path) -> Vec<String> {
    let _ = std::fs::remove_dir_all(iso.out());
    let run = iso
        .run_async(vec![
            "--load-crawl".into(),
            crawl.to_string_lossy().into_owned(),
            "--save-report".into(),
            "Crawl Overview".into(),
            "--output-folder".into(),
            iso.out().to_string_lossy().into_owned(),
            "--overwrite".into(),
            "--export-format".into(),
            "csv".into(),
        ])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    ai_sections(&iso.out())
}

// spec: UI-004 [M4]
// acceptance: independent
// Export „Crawl Overview“ derselben Crawl-Datei (Fixture-Site, über die CLI gecrawlt): Standard (leerer Datenordner) →
// KI-Tabs als Abschnitte; gespeichertes „aus“ und unlesbare Datei → kein KI-Tab.
#[tokio::test]
async fn the_crawl_overview_export_follows_the_switch() {
    let site = os_testsite::TestSite::start_dir_with(
        os_testsite::fixtures_root().join("ai/site"),
        os_testsite::SiteOptions {
            port: 0,
            log_requests: false,
        },
    )
    .await
    .expect("Testsite startbar");
    let crawler = Iso::new();
    let run = crawler
        .run_async(strings(&[
            "--crawl",
            "http://ai.test/",
            "--resolve",
            &format!("*.test=127.0.0.1:{}", site.port()),
            "--set",
            "threads=1",
            "--set",
            "robots.retries=0",
            "--save-crawl",
        ]))
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let files = crawl_files(&crawler.home());
    assert_eq!(files.len(), 1, "{files:?}\n{}", run.dump());
    let crawl = files[0].clone();

    let on = overview(&crawler, &crawl).await;
    assert!(!on.is_empty(), "Standard an: KI-Tabs im Crawl Overview");

    let off = Iso::new();
    std::fs::write(off.settings(), "[ai_app]\npreview_enabled = false\n").unwrap();
    assert_eq!(overview(&off, &crawl).await, Vec::<String>::new(), "aus");

    let unreadable = Iso::new();
    std::fs::write(unreadable.settings(), UNREADABLE).unwrap();
    assert_eq!(
        overview(&unreadable, &crawl).await,
        Vec::<String>::new(),
        "unlesbare Datei → aus"
    );

    let legacy = Iso::new();
    std::fs::copy(fixture("settings-1.0.4.toml"), legacy.settings()).unwrap();
    assert_eq!(overview(&legacy, &crawl).await, on, "1.0.x-Datei → an");
}

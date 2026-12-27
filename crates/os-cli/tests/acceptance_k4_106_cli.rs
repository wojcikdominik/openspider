//! Unabhängige Abnahme K4-106 (Plan-ID M4-F02c), Ausgabeweg Kommandozeile `openspider`.
//!
//! Soll laut Spec (05 UI-004, Nachtrag 01.12.2026, Klärung K4-106):
//! * `openspider --help` enthält keine Überschrift „KI“ und keine interne Kennung; die KI-Optionen aus AI-022/AI-023
//!   stehen nicht in der Hilfe. „Interne Kennung“ nach 10 AGENT-042 (Nachtrag 01.12.2026): Spec-IDs, Meilensteine,
//!   Paketnamen (dazu Marken wie `STUB`).
//! * Eine ausgeblendete Kommandozeilenoption wird weiter erkannt und mit der bisherigen Meldung abgelehnt (nicht als
//!   unbekannte Option); `--ai-consent x` ebenso.
//! * `--help bulk-export`, `--list-reports` (und die übrigen Namenslisten) nennen keinen der ausgeblendeten Exporte,
//!   Berichte, Tabs und Filter; ein Export eines ausgeblendeten Namens schlägt fehl wie ein unbekannter Name und schreibt
//!   keine Datei.
//!
//! Isoliert: eigener Datenordner (`OPENSPIDER_HOME`), eigenes `HOME`, Schlüsselspeicher im Arbeitsspeicher, keine
//! KI-Schlüssel aus der Umgebung. Die Crawl-Datei entsteht über `os_engine::testing` aus `tests/fixtures/ai/site/`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Katalognamen der ausgeblendeten Bulk-Exporte und Berichte (Kennung im Katalog nachgeschlagen).
const HIDDEN_BULK: [&str; 2] = ["AI:All Generated Images", "AI:All Generated Audio"];
/// Seit 1.2 gebaut (INTEG-174, OUT-069): bei Schalter an gelistet, bei Schalter aus nicht.
const BUILT_SINCE_1_2: [&str; 3] = ["AI:Embeddings", "AI:All", "AI:Errors"];
const HIDDEN_REPORTS: [&str; 3] = [
    "AI:Action Plan",
    "AI:AI Crawler Accessibility",
    "AI:AI Search Readiness",
];
/// Die neun Filter von „AI Search“ ohne Auswertung in 1.1 (AI-122, AI-125, AI-126).
const HIDDEN_SEARCH_FILTERS: [&str; 9] = [
    "Blocked For AI Search Bots",
    "Blocked For AI User Fetchers",
    "Blocked For AI Training Only",
    "AI Search Blocked But Training Allowed",
    "Blocked For AI Crawlers By Server",
    "Low Content Without JavaScript",
    "Links Only Via JavaScript",
    "Headings Only Via JavaScript",
    "Structured Data Only Via JavaScript",
];
/// KI-Optionen der Kommandozeile (AI-022, AI-023; Namen und Werte aus der Spec bzw. der Implementierung).
const AI_OPTIONS: [(&str, Option<&str>); 11] = [
    ("--use-ai", None),
    ("--use-embeddings", None),
    ("--ai-tasks", Some("decisions,suggest-title")),
    ("--ai-questions", Some("page-type")),
    ("--ai-consent", None),
    ("--ai-sample", Some("25")),
    ("--api-budget", Some("1")),
    ("--ai-budget", Some("0.01")),
    ("--export-query", Some("Titles")),
    ("--ai-batch", Some("auto")),
    ("--ai-reuse-cache", Some("vorlauf.ospider")),
];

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

struct Iso {
    root: tempfile::TempDir,
}

impl Iso {
    fn new() -> Iso {
        let iso = Iso {
            root: tempfile::tempdir().unwrap(),
        };
        for d in [iso.home(), iso.user_home(), iso.out()] {
            std::fs::create_dir_all(d).unwrap();
        }
        iso
    }
    fn home(&self) -> PathBuf {
        self.root.path().join("data")
    }
    fn user_home(&self) -> PathBuf {
        self.root.path().join("user")
    }
    fn out(&self) -> PathBuf {
        self.root.path().join("out")
    }
    fn switch_off(&self) {
        std::fs::write(
            self.home().join("settings.toml"),
            "[ai_app]\npreview_enabled = false\n",
        )
        .unwrap();
    }
    fn run(&self, args: &[&str]) -> Run {
        let out = Command::new(env!("CARGO_BIN_EXE_openspider"))
            .args(args)
            .env("OPENSPIDER_HOME", self.home())
            .env("HOME", self.user_home())
            .env("OPENSPIDER_SECRET_STORE", "memory")
            .env_remove("OPENSPIDER_LOG")
            .env_remove("RUST_LOG")
            .env_remove("OPENSPIDER_AI_KEY_ANTHROPIC")
            .env_remove("OPENSPIDER_AI_KEY_OPENAI")
            .env_remove("OPENSPIDER_AI_KEY_OPENROUTER")
            .current_dir(self.root.path())
            .output()
            .expect("openspider startbar");
        Run {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }
}

/// Ein Name, der einen der fünf ausgeblendeten Exporte/Berichte meint – auch in anderer Schreibweise.
fn is_hidden_export(name: &str) -> bool {
    let n = name.to_lowercase();
    HIDDEN_BULK
        .iter()
        .chain(HIDDEN_REPORTS.iter())
        .any(|h| h.to_lowercase() == n)
        || [
            "generated image",
            "generated audio",
            "action plan",
            "crawler accessibility",
            "search readiness",
            "maßnahmenplan",
            "zugänglichkeit",
        ]
        .iter()
        .any(|k| n.contains(k))
}

/// Einer der neun ausgeblendeten Filter von „AI Search“.
fn is_hidden_tab_name(name: &str) -> bool {
    let n = name.trim();
    HIDDEN_SEARCH_FILTERS
        .iter()
        .any(|f| n.eq_ignore_ascii_case(&format!("AI Search:{f}")))
}

/// Interne Kennungen in einem Hilfetext: Spec-IDs (`OUT-240`), Meilenstein-/Paketkennungen (`M4-C01`, `K4-106`),
/// Marken `STUB`. Rückgabe: betroffene Zeilen.
fn internal_ids(text: &str) -> Vec<String> {
    const SPEC: [&str; 12] = [
        "CRAWL-", "ONPAGE-", "TECH-", "INTEG-", "UI-", "OUT-", "PERF-", "AI-", "D4S-", "AGENT-",
        "TEAM-", "PARITY-",
    ];
    let has_id = |line: &str| {
        let bytes = line.as_bytes();
        // `<Präfix>-<Ziffer>` mit Wortgrenze davor.
        let spec = SPEC.iter().any(|p| {
            line.match_indices(p).any(|(i, _)| {
                let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
                let after = bytes.get(i + p.len());
                before_ok && after.is_some_and(|b| b.is_ascii_digit())
            })
        });
        let milestone = line.match_indices('-').any(|(i, _)| {
            i >= 2
                && matches!(bytes[i - 2], b'M' | b'K' | b'W')
                && bytes[i - 1].is_ascii_digit()
                && (i < 3 || !bytes[i - 3].is_ascii_alphanumeric())
                && bytes.get(i + 1).is_some_and(|b| b.is_ascii_alphanumeric())
        });
        spec || milestone || line.contains("STUB")
    };
    text.lines()
        .filter(|l| has_id(l))
        .map(str::to_string)
        .collect()
}

/// Überschrift „KI“ bzw. „AI“ (clap: eigene Zeile `KI:`).
fn ai_headings(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| {
            let t = l.trim().trim_end_matches(':').trim();
            t.eq_ignore_ascii_case("KI") || t.eq_ignore_ascii_case("AI")
        })
        .map(str::to_string)
        .collect()
}

/// Crawl der KI-Fixture-Site als `.ospider` in `dir`.
async fn crawl_file(dir: &Path) -> PathBuf {
    let fx = os_engine::testing::crawl_fixture_with(
        "ai/site",
        "http://ai.test/",
        os_model::CrawlConfig::default(),
        os_engine::testing::test_deps(),
    )
    .await;
    fx.file.checkpoint_and_truncate().unwrap();
    drop(fx.file);
    let target = dir.join("k4106.ospider");
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &target).unwrap();
    target
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(files_in(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

// spec: UI-004 [M4]
// spec: AI-022 [M4]
// acceptance: independent
// Seit 1.2 (Nachtrag 02.12.2026) nennt die Hilfe mit Schalter an die KI-Optionen; die Prüfung gilt für den Schalter aus,
// die Marken für beide Stellungen.
// `openspider --help`: keine Überschrift „KI“/„AI“, keine KI-Option aus AI-022/AI-023, keine Marke `STUB` und keine
// Meilenstein- oder Paketkennung (`M4-…`, `M3-…`, `K4-…`).
#[test]
fn general_help_has_no_ai_heading_no_ai_option_and_no_stub_marks() {
    let iso = Iso::new();
    let on = iso.run(&["--help"]);
    iso.switch_off();
    let run = iso.run(&["--help"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    let text = &run.stdout;
    assert!(
        text.contains("--crawl"),
        "Hilfe unvollständig: {}",
        run.dump()
    );
    assert_eq!(ai_headings(text), Vec::<String>::new(), "Überschrift KI");
    for (opt, _) in AI_OPTIONS {
        assert!(
            !text.lines().any(|l| l
                .split(|c: char| c.is_whitespace() || c == ',' || c == '=' || c == '[')
                .any(|w| w == opt)),
            "{opt} steht in der Hilfe"
        );
    }
    let marks: Vec<String> = text
        .lines()
        .chain(on.stdout.lines())
        .filter(|l| {
            l.contains("STUB")
                || ["M1-", "M2-", "M3-", "M4-", "M5-", "K4-"]
                    .iter()
                    .any(|m| l.contains(m))
        })
        .map(str::to_string)
        .collect();
    assert_eq!(marks, Vec::<String>::new(), "STUB-/Meilensteinkennungen");
}

// spec: UI-004 [M4]
// spec: AGENT-042 [M4]
// acceptance: independent
// „keine interne Kennung“ in `openspider --help` und `openspider mcp --help`: auch keine Spec-IDs (Begriff nach AGENT-042,
// Nachtrag 01.12.2026: „Spec-IDs, Meilensteine, Paketnamen“).
#[test]
fn help_texts_name_no_internal_identifier() {
    let iso = Iso::new();
    let mut found = Vec::new();
    for args in [&["--help"][..], &["mcp", "--help"][..]] {
        let run = iso.run(args);
        assert_eq!(run.code, 0, "{args:?}: {}", run.dump());
        for line in internal_ids(&run.stdout) {
            found.push(format!("{args:?}: {}", line.trim()));
        }
    }
    assert!(
        found.is_empty(),
        "interne Kennungen in der Hilfe:\n{}",
        found.join("\n")
    );
}

// spec: UI-004 [M4]
// spec: AI-022 [M4]
// spec: OUT-203
// acceptance: independent
// Seit 1.2 (Nachtrag 02.12.2026) sind die Optionen gebaut; ausgeblendet und abgelehnt sind sie nur mit Schalter aus, mit
// einem Hinweis auf den Schalter statt „noch nicht unterstützt“.
// Jede ausgeblendete KI-Option wird weiter erkannt (keine „unbekannte Option“, kein Vorschlag) und mit der bisherigen
// Meldung „… wird in dieser Version noch nicht unterstützt“ abgelehnt (Exit 2, vor jedem Netzzugriff); ebenso
// `--ai-consent x` (Kriterium 2): erkannt, abgelehnt, nicht als unbekannte Option.
#[test]
fn hidden_ai_options_are_recognised_and_rejected_with_the_previous_message() {
    let iso = Iso::new();
    iso.switch_off();
    for (opt, value) in AI_OPTIONS {
        let mut args = vec!["--crawl", "http://k4106.invalid/", "--headless", opt];
        args.extend(value);
        let run = iso.run(&args);
        assert_eq!(run.code, 2, "{opt}: {}", run.dump());
        assert!(
            run.stderr.contains(opt) && run.stderr.contains("ausgeschaltet"),
            "{opt}: Meldung {}",
            run.dump()
        );
        assert!(
            !run.stderr.contains("unbekannte Option"),
            "{opt}: als unbekannt gemeldet: {}",
            run.dump()
        );
    }
    let run = iso.run(&["--ai-consent", "x"]);
    assert_ne!(run.code, 0, "--ai-consent x angenommen: {}", run.dump());
    assert!(
        !run.stderr.contains("unbekannte Option '--ai-consent'")
            && !run.stderr.contains("meinten Sie"),
        "--ai-consent x: als unbekannte Option gemeldet: {}",
        run.dump()
    );
    let run = iso.run(&[
        "--crawl",
        "http://k4106.invalid/",
        "--headless",
        "--ai-consent",
        "x",
    ]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(
        !run.stderr.contains("unbekannte Option"),
        "--ai-consent x: {}",
        run.dump()
    );
}

// spec: UI-004 [M4]
// spec: OUT-203
// acceptance: independent
// Namenslisten der Kommandozeile mit Schalter an (Standard) und aus: `--help bulk-export`, `--help save-report`,
// `--help export-tabs`, `--help export-custom-summary`, `--list-reports`, `--list-exports` nennen keinen der fünf
// Exporte/Berichte und keinen der neun Filter von „AI Search“; mit Schalter an nennen sie die Namen des Tabs „AI“ und
// „AI:Embeddings“ (seit 1.2) und `--list-reports` weiter „AI Crawler Access“, mit Schalter aus nicht.
#[test]
fn name_lists_name_no_hidden_entry() {
    for off in [false, true] {
        let iso = Iso::new();
        if off {
            iso.switch_off();
        }
        let mut leaked = Vec::new();
        let mut reports = String::new();
        let mut names = Vec::new();
        for args in [
            &["--help", "bulk-export"][..],
            &["--help", "save-report"][..],
            &["--help", "export-tabs"][..],
            &["--help", "export-custom-summary"][..],
            &["--list-reports"][..],
            &["--list-exports"][..],
        ] {
            let run = iso.run(args);
            assert_eq!(run.code, 0, "{args:?}: {}", run.dump());
            assert!(!run.stdout.trim().is_empty(), "{args:?} leer");
            if args == ["--list-reports"] {
                reports = run.stdout.clone();
            }
            for line in run.stdout.lines() {
                names.push(line.trim().to_string());
                if is_hidden_export(line) || is_hidden_tab_name(line) {
                    leaked.push(format!("{args:?}: {line}"));
                }
            }
        }
        assert!(
            leaked.is_empty(),
            "Schalter {}: ausgeblendete Namen gelistet:\n{}",
            if off { "aus" } else { "an" },
            leaked.join("\n")
        );
        for name in BUILT_SINCE_1_2 {
            assert_eq!(names.iter().any(|n| n == name), !off, "{name}, aus = {off}");
        }
        if !off {
            assert!(
                reports
                    .lines()
                    .any(|l| l.trim().ends_with("AI Crawler Access")),
                "„AI Crawler Access“ fehlt in --list-reports:\n{reports}"
            );
        }
    }
}

// spec: UI-004 [M4]
// spec: OUT-203
// acceptance: independent
// Export eines ausgeblendeten Namens aus einer Crawl-Datei (Schalter an): schlägt fehl wie ein unbekannter Name
// (gleicher Exit-Code, gleiche Meldungsform) und schreibt keine Datei in den Ausgabeordner.
#[tokio::test]
async fn exporting_a_hidden_name_fails_like_an_unknown_name_and_writes_no_file() {
    let iso = Iso::new();
    let crawl = crawl_file(iso.root.path()).await;
    let crawl = crawl.to_string_lossy().into_owned();
    let out = iso.out().to_string_lossy().into_owned();
    let export = |option: &str, name: &str| {
        iso.run(&[
            "--load-crawl",
            &crawl,
            option,
            name,
            "--output-folder",
            &out,
            "--overwrite",
            "--export-format",
            "csv",
        ])
    };
    let cases: Vec<(&str, Vec<&str>, &str)> = vec![
        (
            "--bulk-export",
            HIDDEN_BULK.to_vec(),
            "AI:K4106 Unknown Export",
        ),
        (
            "--save-report",
            HIDDEN_REPORTS.to_vec(),
            "AI:K4106 Unknown Report",
        ),
        (
            "--export-tabs",
            vec![
                "AI Search:Blocked For AI Search Bots",
                "AI Search:Low Content Without JavaScript",
                "AI Search:Blocked For AI Crawlers By Server",
            ],
            "AI Search:K4106 Unknown Filter",
        ),
    ];
    for (option, hidden, unknown) in cases {
        let reference = export(option, unknown);
        assert_ne!(
            reference.code,
            0,
            "{option} {unknown}: {}",
            reference.dump()
        );
        let line = reference
            .stderr
            .lines()
            .find(|l| l.contains(unknown))
            .unwrap_or_else(|| {
                panic!(
                    "{option} {unknown}: Meldung nennt den Namen nicht: {}",
                    reference.dump()
                )
            });
        let prefix = &line[..line.find(unknown).unwrap()];
        for name in hidden {
            let run = export(option, name);
            assert_eq!(run.code, reference.code, "{option} {name}: {}", run.dump());
            assert!(
                run.stderr.contains(&format!("{prefix}{name}")),
                "{option} {name}: Meldung anders als für einen unbekannten Namen ({prefix:?}): {}",
                run.dump()
            );
        }
    }
    assert_eq!(
        files_in(&iso.out()),
        Vec::<PathBuf>::new(),
        "Dateien im Ausgabeordner"
    );
}

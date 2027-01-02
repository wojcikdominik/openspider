//! K4-106 (05 UI-004, Nachtrag 01.12.2026): In Release 1.1 keine Platzhalter – Kommandozeile mit Schalter „KI“ an.
mod common;

use common::Env;

/// Die nicht angebotenen KI-Platzhalter (Exporte, Berichte, Filter).
const HIDDEN: [&str; 13] = [
    "AI:All Generated Images",
    "AI:All Generated Audio",
    "AI:AI Crawler Accessibility",
    "AI:AI Search Readiness",
    "AI Search:Blocked For AI Search Bots",
    "AI Search:Blocked For AI User Fetchers",
    "AI Search:Blocked For AI Training Only",
    "AI Search:AI Search Blocked But Training Allowed",
    "AI Search:Blocked For AI Crawlers By Server",
    "AI Search:Low Content Without JavaScript",
    "AI Search:Links Only Via JavaScript",
    "AI Search:Headings Only Via JavaScript",
    "AI Search:Structured Data Only Via JavaScript",
];

/// Datenordner mit Schalter „KI“ an (Standard ab 1.1), Sprache Englisch.
fn env_on() -> Env {
    let env = Env::new();
    let mut settings = os_model::settings::AppSettings::default();
    settings.general.language = os_model::UiLanguage::En;
    settings.ai_app.preview_enabled = true;
    settings.save(env.home.path()).unwrap();
    env
}

fn listed(text: &str) -> Vec<String> {
    text.lines().map(|l| l.trim().to_string()).collect()
}

// spec: UI-004 [M4]
// spec: OUT-203
// spec: AI-125
// Nachtrag K4-106, erstes Kriterium (CLI): mit Schalter an nennen `--help bulk-export`, `--help save-report`,
// `--help export-tabs`, `--list-reports` und `--list-exports` keinen der ausgeblendeten Exporte, Berichte, Tabs und Filter;
// die gebauten KI-Einträge bleiben (Gegenprobe: „AI Decisions:All Answers“, „AI:AI Crawler Access“, „AI Search:Missing
// llms.txt“).
#[test]
fn the_cli_lists_no_ai_placeholder_with_the_switch_on() {
    let env = env_on();
    let mut all = Vec::new();
    for args in [
        vec!["--help", "bulk-export"],
        vec!["--help", "save-report"],
        vec!["--help", "export-tabs"],
        vec!["--list-reports"],
        vec!["--list-exports"],
    ] {
        let run = env.run(&args);
        assert_eq!(run.code, 0, "{args:?}: {}", run.dump());
        all.extend(listed(&run.stdout));
    }
    for name in HIDDEN {
        assert!(
            !all.iter().any(|l| l == name),
            "ausgeblendeter Platzhalter gelistet: {name}"
        );
    }
    for name in [
        "AI Decisions:All Answers",
        "AI:AI Crawler Access",
        "AI Search:Missing llms.txt",
        // Seit 1.2 gebaut (INTEG-174, OUT-069, AI-073, AI-074).
        "AI:All",
        "AI:Errors",
        "AI:Embeddings",
        "AI:Action Plan",
        "AI Suggestions:H1",
        "AI Suggestions:Alt Text",
    ] {
        assert!(all.iter().any(|l| l == name), "{name} fehlt");
    }
}

// spec: UI-004 [M4]
// spec: AI-022
// spec: AI-023
// Nachtrag K4-106, zweites Kriterium, seit 1.2 (Nachtrag 02.12.2026, AI-022): Mit Schalter an nennt `openspider --help` die
// KI-Optionen unter „KI“, weiter ohne interne Kennung; mit Schalter aus fehlen sie und werden mit Hinweis abgelehnt.
#[test]
fn the_help_lists_the_ai_options_only_with_the_switch_on() {
    let env = env_on();
    let run = env.run(&["--help"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(
        run.stdout.lines().any(|l| l.trim_end() == "KI:"),
        "{}",
        run.stdout
    );
    for id in ["STUB", "M4-C01", "M3-U01"] {
        assert!(
            !run.stdout.contains(id),
            "interne Kennung {id}:\n{}",
            run.stdout
        );
    }
    for flag in ["--use-ai", "--ai-consent", "--ai-budget", "--export-query"] {
        assert!(run.stdout.contains(flag), "{flag} fehlt in --help");
    }
    let off = Env::new();
    let run = off.run(&["--crawl", "http://site.test/", "--ai-consent"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(
        run.stderr.contains("--ai-consent: ") && run.stderr.contains("ausgeschaltet"),
        "{}",
        run.dump()
    );
    // `--ai-consent` ist ein Schalter ohne Wert: ein angehängter Wert ist ein Aufruffehler wie bisher (kein unbekannter
    // Optionsname).
    let run = env.run(&["--crawl", "http://site.test/", "--ai-consent", "x"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(
        !run.stderr.contains("unexpected argument '--ai-consent'"),
        "{}",
        run.dump()
    );
}

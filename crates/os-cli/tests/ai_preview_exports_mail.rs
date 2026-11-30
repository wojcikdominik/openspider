//! M4-F02b (Klärung K4-89): Benachrichtigung einer geplanten Aufgabe (Abschlussmail mit Änderungstabelle, OUT-152,
//! OUT-281/282) und Schalter „KI (Vorschau)“ der App-Einstellungen (05 UI-004, Nachtrag 29.11.2026). Den Inhalt baut
//! `os_analyze::compare::change::notification::content`, den der Mail-Hook von `openspider --run-task` aufruft; er liest
//! den Schalter aus dem Datenordner (`OPENSPIDER_HOME`). Dieses Testziel enthält deshalb genau einen Test, der die
//! Umgebungsvariable setzt.
//!
//! Fixture: zwei Projektcrawls von `out-basic-site` (lokale Testsite) über das Binary, der zweite mit
//! `--compare-with-previous` (gespeicherter Auto-Vergleich); danach trägt der zweite die Marke `Invalid llms.txt`.
#[path = "ai_preview_exports_support.rs"]
mod support;

use os_ai::PreviewSwitch;
use os_analyze::compare::change::notification;
use os_cli::run_task::completion_for;
use os_store::{CrawlFile, OpenMode};
use support::common::Env;
use support::{crawl, mark_invalid_llms, set_switch, site};

// spec: UI-004 [M4]
// spec: OUT-152
// spec: OUT-282
// Nachtrag 29.11.2026 (K4-89): Geplante Aufgabe, Benachrichtigung. Schalter aus → weder Issue-Tabelle noch
// Änderungstabelle der Abschlussmail nennen einen KI-Tab oder ein KI-Issue; Schalter an → Zeile
// `AI Search / Invalid llms.txt`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_completion_mail_names_no_ai_tab_while_the_switch_is_off() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let project = ["--project-name", "f02b"];
    let first = crawl(&env, &site, &project).await;
    let second = crawl(
        &env,
        &site,
        &["--project-name", "f02b", "--compare-with-previous"],
    )
    .await;
    mark_invalid_llms(&second);
    let file = CrawlFile::open(&second, OpenMode::ReadOnly).unwrap();
    assert!(file.get_meta("compare.latest").unwrap().is_some());
    // Einziger Test dieses Ziels: der Mail-Hook liest den Schalter aus dem Datenordner wie `openspider --run-task`.
    std::env::set_var("OPENSPIDER_HOME", env.home.path());

    let off = notification::content(&file, "F02b", true, false).unwrap();
    for body in [&off.text, &off.html] {
        assert!(body.contains("Internal"), "{body}");
        for needle in ["AI Search", "AI Suggestions", "AI Decisions", "llms.txt"] {
            assert!(!body.contains(needle), "{needle:?} in der Mail:\n{body}");
        }
    }

    set_switch(&env, true);
    let on = notification::content(&file, "F02b", true, false).unwrap();
    assert!(
        on.text.contains("AI Search / Invalid llms.txt\t"),
        "{}",
        on.text
    );

    // Zweiter Mailweg des Aufgabenlaufs (Abschlussmail über `os_sched::mail`, Daten aus `os_analyze::mail_completion`,
    // OUT-282): ungefiltert enthält er die Zeile; `completion_for` ohne Schalter nicht mehr, mit Schalter unverändert.
    let raw = os_analyze::mail_completion(&second, Some(&first), true, false).unwrap();
    assert!(
        raw.to_string().contains("AI Search / Invalid llms.txt"),
        "{raw}"
    );
    let filtered = completion_for(PreviewSwitch::OFF, raw.clone()).to_string();
    assert!(filtered.contains("Internal"), "{filtered}");
    for needle in ["AI Search", "AI Suggestions", "AI Decisions", "llms.txt"] {
        assert!(!filtered.contains(needle), "{needle:?}: {filtered}");
    }
    assert_eq!(completion_for(PreviewSwitch::ON, raw.clone()), raw);
}

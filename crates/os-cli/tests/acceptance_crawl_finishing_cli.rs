//! Unabhängige Abnahme zu CRAWL-130, Nachtrag 28.12.2026 „Crawl wird abgeschlossen“, für den CLI-Fortschritt:
//! `--json-progress` nennt `finishing`, die Textausgabe zeigt „Crawl wird abgeschlossen“.
//!
//! Fortschrittszeilen erscheinen nur nach Wanduhr (höchstens eine je Sekunde), und das Binary hat keinen Haltepunkt am
//! letzten Schreibaufruf. Der Test ruft deshalb die Ausgabe (`Reporter::progress`) selbst auf. Sie schreibt auf das
//! stderr des Prozesses; das Testprogramm startet sich dafür als Kindprozess und liest dessen stderr.

use std::process::{Command, Stdio};
use std::time::Duration;

use os_cli::reporter::Reporter;
use os_engine::progress::ProgressTracker;
use os_model::{CrawlState, Progress, Timestamp};

const CHILD: &str = "OPENSPIDER_ACCEPTANCE_FINISHING";

fn progress(finishing: bool) -> Progress {
    let start = Timestamp::from_db("2026-12-28T08:00:00.000Z").unwrap();
    let mut tracker = ProgressTracker::new(start, Duration::ZERO, None);
    tracker.record_completion(Duration::from_secs(1), Some(120));
    Progress {
        finishing,
        ..tracker.snapshot(Duration::from_secs(2), 0, 1, 0)
    }
}

/// Kindprozess: schreibt eine Fortschrittszeile (`<json|text>-<true|false>`). Ohne Umgebungsvariable ohne Wirkung.
#[test]
fn child_writes_one_progress_line() {
    let Ok(mode) = std::env::var(CHILD) else {
        return;
    };
    let (format, finishing) = mode.split_once('-').unwrap();
    Reporter::new(format == "json").progress("crawl", &progress(finishing == "true"), Some(0));
}

fn stderr_of(mode: &str) -> String {
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_writes_one_progress_line", "--nocapture"])
        .env(CHILD, mode)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{stderr}");
    stderr
}

// spec: CRAWL-130
// acceptance: independent
#[test]
fn json_progress_names_finishing_and_keeps_the_state_running() {
    for finishing in [false, true] {
        let stderr = stderr_of(&format!("json-{finishing}"));
        let lines: Vec<serde_json::Value> = stderr
            .lines()
            .filter(|l| l.starts_with('{'))
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 1, "{stderr}");
        assert_eq!(lines[0]["finishing"], finishing, "{stderr}");
        assert_eq!(lines[0]["phase"], "crawl", "{stderr}");
        assert_eq!(lines[0]["state"], CrawlState::Running.as_str(), "{stderr}");
        assert_eq!(lines[0]["crawled"], 1, "{stderr}");
    }
}

// spec: CRAWL-130
// acceptance: independent
#[test]
fn text_progress_says_that_the_crawl_is_being_finished() {
    const TEXT: &str = "Crawl wird abgeschlossen";
    let ending = stderr_of("text-true");
    assert!(ending.contains(TEXT), "{ending}");
    let running = stderr_of("text-false");
    assert!(running.contains("Crawl"), "{running}");
    assert!(!running.contains(TEXT), "{running}");
}

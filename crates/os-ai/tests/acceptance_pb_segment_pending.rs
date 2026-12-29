//! Unabhängige Abnahme „Segment je Prompt“, wenn die Zuordnung noch nicht feststeht (04 INTEG-165 mit 01 CRAWL-134 und der Regel aus
//! 08 AI-020, Nachtrag 28.11.2026, N01 E19: `Skipped (segment)` wäre dann eine falsche Aussage). Eigenes Programm: Der Leser der
//! ausstehenden Segmente gilt für den ganzen Prozess.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "acceptance_pb_support/mod.rs"]
mod support;

use std::sync::Arc;

use os_ai::decisions::exec::Selection;
use os_ai::run::job::{set_segment_gate, SegmentGateFn};
use os_ai::run::JobConfirmation;
use os_ai::tasks::prompts::run::run_prompts;
use serde_json::json;
use support::*;

// spec: INTEG-165
// spec: AI-020
// acceptance: independent
// Segment ausstehend, Analyse nicht fertig: Der Prompt mit diesem Segment sendet nichts und behauptet für keine URL
// `Skipped (segment)`; ein Prompt ohne Segment läuft. Nach der Analyse laufen genau die passenden URLs.
#[tokio::test]
async fn a_prompt_waits_until_its_segment_is_known() {
    let gate: SegmentGateFn = Arc::new(|file, _| {
        let state = file.get_meta("analysis_state").map_err(|e| e.to_string())?;
        Ok(match state.as_deref() {
            Some("completed") => Vec::new(),
            _ => vec!["Ohne Alt-Text".to_string()],
        })
    });
    set_segment_gate(Some(gate));
    let mock = Mock::start().await;
    let env = env4(&mock, &[]);
    let dir = tmp("pb-pending");
    let ps = pages(3);
    let path = crawl(&dir.0, &ps);
    assign(&path, &[("Ohne Alt-Text", &[])], "stale");
    let cfg = with_segments(
        config(&[
            chat("s", PROVIDERS[0], json!({"segment": "Ohne Alt-Text"})),
            chat("alle", PROVIDERS[0], json!({"prompt": "Vergleich"})),
        ]),
        &["Ohne Alt-Text"],
    );
    let mut job = job(&path, &cfg, &ps, Selection::Open);
    job.confirmation = JobConfirmation::Confirmed;
    let out = run_prompts(&env, &job).await.unwrap();
    assert_eq!(statuses(&path, &cfg, "alle"), [SUCCESS; 3]);
    assert_eq!(posts(&mock).len(), 3, "nur der Prompt ohne Segment");
    assert!(
        !statuses(&path, &cfg, "s").iter().any(|s| s == SEGMENT),
        "falsche Aussage: {:?}",
        statuses(&path, &cfg, "s")
    );
    assert!(
        out.notices.iter().any(|n| n.id == "s"),
        "der Lauf meldet den Prompt: {:?}",
        out.notices
    );

    assign(&path, &[("Ohne Alt-Text", &[1, 3])], "completed");
    run_prompts(&env, &job).await.unwrap();
    assert_eq!(posts(&mock).len(), 5);
    assert_eq!(statuses(&path, &cfg, "s"), [SUCCESS, SEGMENT, SUCCESS]);
    set_segment_gate(None);
}

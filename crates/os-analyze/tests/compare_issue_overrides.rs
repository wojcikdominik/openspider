//! Angepasste Issues im Vergleich (UI-151, OUT-143). Fixture: `out-m2-compare/v1` und `out-m2-compare/v2`.
#[path = "compare_common.rs"]
mod common;

use common::*;
use os_model::{CancelToken, IssueOverride, IssuePriority, IssueType};

// spec: UI-151, OUT-143
// Eine Änderung in der Crawl-Datei wirkt im offenen Vergleich, ohne die Zähler zu ändern.
#[tokio::test(flavor = "multi_thread")]
async fn overrides_written_later_apply_to_an_open_comparison() {
    let (old, new) = (v1().await, v2().await);
    let mut cmp = compare(&old, &new, &[]);
    let before = cmp.issues(&CancelToken::new()).unwrap();
    assert!(before.len() >= 2);
    let off = before[0].id.clone();
    let moved = before.last().unwrap().clone();

    let mut cfg = new.file.config().unwrap();
    cfg.issues.overrides = vec![
        IssueOverride {
            id: off.clone(),
            enabled: Some(false),
            ..IssueOverride::default()
        },
        IssueOverride {
            id: moved.id.clone(),
            issue_type: Some(IssueType::Issue),
            priority: Some(IssuePriority::High),
            ..IssueOverride::default()
        },
    ];
    new.file.set_config(&cfg).unwrap();
    cmp.refresh_issue_overrides().unwrap();

    let after = cmp.issues(&CancelToken::new()).unwrap();
    assert_eq!(after.len(), before.len() - 1);
    assert!(after.iter().all(|i| i.id != off));
    let row = after.iter().find(|i| i.id == moved.id).unwrap();
    assert_eq!(row.issue_type, IssueType::Issue);
    assert_eq!(row.priority, IssuePriority::High);
    assert_eq!(row.filter, moved.filter);
}

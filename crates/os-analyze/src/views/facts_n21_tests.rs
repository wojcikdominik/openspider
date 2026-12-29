use super::*;
use os_model::{CrawlMode, Timestamp};
use os_store::{CrawlInit, OpenMode, StorageProfile};

fn fixture() -> (tempfile::TempDir, CrawlConfig, CrawlFile) {
    let dir = tempfile::tempdir().unwrap();
    let cfg = CrawlConfig::default();
    let file = CrawlFile::create(
        &dir.path().join("n21-facts.ospider"),
        &CrawlInit {
            crawl_id: "00000000-0000-0000-0000-000000000211".parse().unwrap(),
            mode: CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: "n21".into(),
            name: "n21".into(),
            config: cfg.clone(),
            created_at: Timestamp::UNIX_EPOCH,
        },
        StorageProfile::Balanced,
    )
    .unwrap();
    file.conn()
        .execute_batch(include_str!(
            "../../../../apps/desktop/src/ipc/__fixtures__/k06/fx-ui-basic/scenario.sql"
        ))
        .unwrap();
    file.set_meta("state", "Completed").unwrap();
    (dir, cfg, file)
}

// spec: UI-145
// spec: UI-147
#[test]
fn overview_facts_are_persisted_per_data_version_and_reused_after_reopen() {
    let (_dir, cfg, file) = fixture();
    let (facts, pending) = overview_facts(&file, &cfg, &os_model::CancelToken::new()).unwrap();
    assert!(pending, "a computed result awaits the writer");
    assert_eq!(
        facts.summary,
        os_store::queries::app_support::overview_summary(file.conn()).unwrap()
    );
    assert_eq!(
        facts.counts,
        super::super::filter_counts(&file, &cfg).unwrap()
    );
    assert!(facts.counts.iter().any(|c| c.count.unwrap_or(0) > 0));
    // Same data version: memory hit, still pending.
    assert_eq!(
        overview_facts(&file, &cfg, &os_model::CancelToken::new())
            .unwrap()
            .0,
        facts
    );

    assert!(persist(&file).unwrap());
    assert!(!persist(&file).unwrap(), "persisted once");
    forget(&file);
    let path = file.path().to_path_buf();
    drop(file);

    // Reopened read-only: answered from view_cache without recomputation.
    let reopened = CrawlFile::open(&path, OpenMode::ReadOnly).unwrap();
    let (stored, pending) = overview_facts(&reopened, &cfg, &os_model::CancelToken::new()).unwrap();
    assert!(!pending);
    assert_eq!(*stored, *facts);
    assert!(
        !persist(&reopened).unwrap(),
        "read-only files store nothing"
    );
    drop(reopened);

    // A new data version must not reuse the stored counts.
    let file = CrawlFile::open(&path, OpenMode::ReadWrite).unwrap();
    forget(&file);
    file.conn()
        .execute_batch("UPDATE urls SET status_code=404 WHERE id=1")
        .unwrap();
    let seq = os_store::queries::change_seq(file.conn()).unwrap() + 1;
    file.set_meta("change_seq", &seq.to_string()).unwrap();
    let (fresh, pending) = overview_facts(&file, &cfg, &os_model::CancelToken::new()).unwrap();
    assert!(pending);
    assert_eq!(
        fresh.counts,
        super::super::filter_counts(&file, &cfg).unwrap()
    );
    assert_ne!(fresh.counts, facts.counts);

    // An analysis/reset stamp change at the same sequence invalidates as well.
    assert!(persist(&file).unwrap());
    forget(&file);
    file.set_meta("reset_seq", &seq.to_string()).unwrap();
    assert!(
        overview_facts(&file, &cfg, &os_model::CancelToken::new())
            .unwrap()
            .1
    );
}

// spec: UI-145
#[test]
fn running_crawls_keep_overview_facts_in_memory_only() {
    let (_dir, cfg, file) = fixture();
    file.set_meta("state", "Running").unwrap();
    let (_, pending) = overview_facts(&file, &cfg, &os_model::CancelToken::new()).unwrap();
    assert!(pending);
    assert!(!persist(&file).unwrap());
    let stored: i64 = file
        .conn()
        .query_row("SELECT COUNT(*) FROM view_cache", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stored, 0);
}

// spec: UI-145
#[test]
fn split_counting_equals_the_serial_counts() {
    let (_dir, cfg, file) = fixture();
    let before = crate::views::PARALLEL_PASSES.with(|n| n.get());
    crate::views::FORCE_PARALLEL.with(|f| f.set(true));
    let result = overview_facts(&file, &cfg, &os_model::CancelToken::new());
    crate::views::FORCE_PARALLEL.with(|f| f.set(false));
    let (facts, _) = result.unwrap();
    assert!(crate::views::PARALLEL_PASSES.with(|n| n.get()) > before);
    assert_eq!(
        facts.counts,
        super::super::filter_counts(&file, &cfg).unwrap()
    );
}

// spec: UI-145
// spec: UI-147
#[test]
fn interrupted_counting_resumes_from_stored_tabs() {
    let (_dir, cfg, file) = fixture();
    let cancel = os_model::CancelToken::new();
    let tabs = crate::tabs::configured_for_file(&cfg, &file).len();
    assert!(!overview_progress(&file, &cfg, &cancel, 1)
        .unwrap()
        .complete());
    assert!(persist(&file).unwrap());
    // Closing the crawl loses memory, not the stored pieces.
    forget(&file);
    let stored = |file: &CrawlFile| -> i64 {
        file.conn()
            .query_row(
                "SELECT COUNT(*) FROM view_cache WHERE key LIKE 'n21:counts:%'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(stored(&file), 1);
    // Loading only: the stored tab counts as progress without new counting.
    let progress = overview_progress(&file, &cfg, &cancel, 0).unwrap();
    assert_eq!((progress.done, progress.total), (1, tabs));
    assert!(!overview_progress(&file, &cfg, &cancel, 1)
        .unwrap()
        .complete());
    assert!(persist(&file).unwrap());
    assert_eq!(stored(&file), 2);
    let (facts, pending) = overview_facts(&file, &cfg, &cancel).unwrap();
    assert!(pending);
    assert!(persist(&file).unwrap());
    assert_eq!(stored(&file) as usize, tabs);
    assert_eq!(
        facts.counts,
        super::super::filter_counts(&file, &cfg).unwrap()
    );
}

// spec: UI-145
#[test]
fn per_row_memberships_reproduce_the_filter_counts() {
    let (_dir, cfg, file) = fixture();
    let tabs = crate::tabs::configured_for_file(&cfg, &file);
    let ids: Vec<i64> = file
        .conn()
        .prepare("SELECT id FROM urls")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let members = super::super::filter_members_in(&tabs, &file, &cfg, &ids).unwrap();
    let counts = super::super::filter_counts_in(&tabs, &file, &cfg).unwrap();
    for c in counts.iter().filter(|c| c.count.is_some()) {
        let m = members
            .iter()
            .find(|m| m.tab == c.tab && m.filter == c.filter)
            .unwrap_or_else(|| panic!("{}/{}", c.tab, c.filter));
        assert_eq!(
            m.ids.len() as u64,
            c.count.unwrap(),
            "{}/{}",
            c.tab,
            c.filter
        );
    }
    // A subset only evaluates the requested rows.
    let some = super::super::filter_members_in(&tabs, &file, &cfg, &ids[..2]).unwrap();
    assert!(some
        .iter()
        .all(|m| m.ids.iter().all(|id| ids[..2].contains(id))));
}

// spec: AI-100
#[test]
fn issue_hits_skip_a_stored_zero_only_while_it_is_valid() {
    let (_dir, cfg, file) = fixture();
    let hits = || {
        let hits = crate::issues::hits(&file, false, &os_model::CancelToken::new()).unwrap();
        let hits: Vec<_> = hits
            .into_iter()
            .map(|h| (h.issue_name, h.url_ids))
            .collect();
        hits
    };
    let all = hits();
    let (tab, _) = all[0].0.split_once(": ").unwrap();
    let rest: Vec<_> = all
        .iter()
        .filter(|(name, _)| !name.starts_with(&format!("{tab}: ")))
        .cloned()
        .collect();
    assert!(!rest.is_empty() && rest.len() < all.len());

    // Stored counts do not change the result.
    overview_facts(&file, &cfg, &os_model::CancelToken::new()).unwrap();
    assert!(persist(&file).unwrap());
    assert_eq!(hits(), all);

    // A planted zero shows whether the stored counts are used: Only then the issues of the tab are missing.
    let plant = || {
        let tabs = crate::tabs::configured_for_file(&cfg, &file);
        let def = tabs.iter().find(|t| t.id == tab).unwrap();
        let mut counts = super::super::filter_counts(&file, &cfg).unwrap();
        counts.retain(|c| c.tab == tab);
        for count in &mut counts {
            count.count = count.count.map(|_| 0);
        }
        let v = version(&file).unwrap();
        let entry = view_cache::Entry {
            step_stamp: v.stamp,
            built_seq: v.seq,
            data: serde_json::to_vec(&counts).unwrap(),
        };
        let signature = tab_signature(def, &signature_config(&cfg));
        assert!(view_cache::save(&file, &format!("{TAB_KEY}{tab}"), &signature, &entry).unwrap());
    };
    plant();
    assert_eq!(hits(), rest);

    // Running and paused crawls are always evaluated.
    for state in ["Running", "Paused"] {
        file.set_meta("state", state).unwrap();
        assert_eq!(hits(), all, "{state}");
    }
    file.set_meta("state", "Completed").unwrap();
    assert_eq!(hits(), rest);

    // New data (URLs crawled again), removed URLs, and no stored counts at all.
    let seq = os_store::queries::change_seq(file.conn()).unwrap() + 1;
    file.set_meta("change_seq", &seq.to_string()).unwrap();
    assert_eq!(hits(), all);
    plant();
    assert_eq!(hits(), rest);
    file.set_meta("reset_seq", &seq.to_string()).unwrap();
    assert_eq!(hits(), all);
    plant();
    assert_eq!(hits(), rest);
    assert!(view_cache::clear(&file).unwrap());
    assert_eq!(hits(), all);
}

// spec: AI-100
#[test]
fn issue_hits_on_several_connections_equal_the_filters_of_the_tabs() {
    let (_dir, cfg, file) = fixture();
    let tabs = crate::tabs::configured_for_file(&cfg, &file);
    let ids: Vec<i64> = file
        .conn()
        .prepare("SELECT id FROM urls WHERE in_tables = 1")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let expected = super::super::filter_members_in(&tabs, &file, &cfg, &ids).unwrap();
    let cancel = os_model::CancelToken::new();
    let all = || super::super::filter_members_all(&tabs, &file, &cfg, &cancel);
    assert_eq!(all().unwrap(), expected);
    let before = crate::views::PARALLEL_PASSES.with(|n| n.get());
    crate::views::FORCE_PARALLEL.with(|f| f.set(true));
    let split = all();
    cancel.cancel();
    let cancelled = all();
    crate::views::FORCE_PARALLEL.with(|f| f.set(false));
    assert_eq!(split.unwrap(), expected);
    assert_eq!(
        crate::views::PARALLEL_PASSES.with(|n| n.get()),
        before + 1,
        "without a silent fallback"
    );
    assert!(cancelled.is_err());
}

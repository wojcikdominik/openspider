//! Erhebung des Maßnahmenplans (08 AI-106) aus einem Crawl der Fixture `out-issues`: Zahlen, Reihenfolge, Umfang, Segment,
//! Klicks und Beispieladressen. Erwartete Zahlen kommen aus den Zählern der Ansichten bzw. direkt aus der Datenbank.
use std::collections::BTreeMap;

use os_analyze::issues::issues_from_counts;
use os_analyze::segments::refresh_current;
use os_analyze::views::filter_counts_in;
use os_engine::testing::{crawl_fixture, FixtureCrawl};
use os_export::ai_report::{collect, pending_segments};
use os_model::ai::audit::{AuditInput, AuditLanguage, AuditOptions, AuditScope};
use os_model::{
    CancelToken, CrawlConfig, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp,
};

fn segment(name: &str, value: &str) -> SegmentConfig {
    SegmentConfig {
        name: name.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: value.into(),
            }],
        }],
    }
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.segments.list = vec![segment("Doppelt", "/dup-"), segment("Ohne", "/no-")];
    cfg
}

/// Crawl der Fixture mit berechneter Segmentzuordnung (in der App erledigt das `ai_audit::collect` vor der Erhebung).
async fn crawl(cfg: &CrawlConfig) -> FixtureCrawl {
    let fx = crawl_fixture("out-issues", cfg.clone()).await;
    refresh_current(&fx.file, &CancelToken::new()).unwrap();
    fx
}

fn facts(fx: &FixtureCrawl, cfg: &CrawlConfig, options: AuditOptions) -> AuditInput {
    collect(&fx.file, cfg, &options, &|tabs| tabs, &CancelToken::new()).unwrap()
}

fn all() -> AuditOptions {
    AuditOptions {
        scope: AuditScope::All,
        ..AuditOptions::default()
    }
}

fn rank(priority: &str) -> usize {
    ["High", "Medium", "Low"]
        .iter()
        .position(|p| *p == priority)
        .unwrap()
}

/// Prüft Priorität → Wirkungswert → Issue-ID.
fn assert_order(input: &AuditInput) {
    let key = |i: usize| {
        let issue = &input.issues[i];
        let fact = &input.facts.issues[&issue.id];
        (
            rank(&issue.priority),
            fact.indexable_count,
            issue.id.clone(),
        )
    };
    for i in 1..input.issues.len() {
        let (a, b) = (key(i - 1), key(i));
        let sorted = a.0 < b.0 || (a.0 == b.0 && (a.1 > b.1 || (a.1 == b.1 && a.2 < b.2)));
        assert!(sorted, "{a:?} vor {b:?}");
    }
}

// spec: AI-106
#[tokio::test]
async fn counts_match_the_issues_tab_and_the_order_is_fixed() {
    let cfg = config();
    let fx = crawl(&cfg).await;
    let input = facts(&fx, &cfg, all());
    let tabs = os_analyze::tabs::configured_for_file(&cfg, &fx.file);
    let rows = issues_from_counts(&filter_counts_in(&tabs, &fx.file, &cfg).unwrap());
    assert!(rows.len() > 5);
    let expected: BTreeMap<_, _> = rows
        .iter()
        .map(|r| (r.id.clone(), (r.count, r.pct)))
        .collect();
    let actual: BTreeMap<_, _> = input
        .facts
        .issues
        .iter()
        .map(|(id, f)| (id.clone(), (f.count, f.pct)))
        .collect();
    assert_eq!(actual, expected);
    assert_eq!(
        (input.issues.len(), input.total_issues),
        (rows.len(), rows.len())
    );
    assert_order(&input);
    assert!(input.facts.issues.values().all(|f| f.clicks.is_none()));
    for issue in &input.issues {
        let fact = &input.facts.issues[&issue.id];
        assert!(fact.indexable_count <= fact.count);
        assert!(
            !issue.examples.is_empty() && issue.examples.len() <= 5,
            "{issue:?}"
        );
        assert!(
            !issue.how_to_fix.is_empty() && !issue.description.is_empty(),
            "{issue:?}"
        );
    }
    assert!(input.facts.overview.iter().any(|r| r.section == "Summary"));
    let names: Vec<_> = input
        .facts
        .segments
        .iter()
        .map(|s| (&*s.name, s.urls))
        .collect();
    assert_eq!(names, [("Doppelt", 2), ("Ohne", 2)]);

    let de = facts(
        &fx,
        &cfg,
        AuditOptions {
            language: AuditLanguage::De,
            scope: AuditScope::Top10,
            ..all()
        },
    );
    let ids = |i: &AuditInput| i.issues.iter().map(|x| x.id.clone()).collect::<Vec<_>>();
    let limit = rows.len().min(10);
    assert_eq!(ids(&de), ids(&input)[..limit]);
    assert_eq!(de.total_issues, rows.len());
    assert_ne!(de.issues[0].how_to_fix, input.issues[0].how_to_fix);
}

// spec: AI-106
#[tokio::test]
async fn clicks_weigh_within_a_priority_and_choose_the_examples() {
    let cfg = config();
    let fx = crawl(&cfg).await;
    let before = facts(&fx, &cfg, all());
    // Klicks auf eine Seite des letzten Issues mit indexierbaren Treffern: Es steht danach vorn in seiner Priorität.
    let target = before
        .issues
        .iter()
        .rev()
        .find(|i| before.facts.issues[&i.id].indexable_count > 0)
        .unwrap();
    let address = &target.examples[0];
    fx.file
        .conn()
        .execute(
            "INSERT INTO api_values(url_id, source, metric, level, v_real, fetched_at) \
             SELECT id, 'gsc', 'clicks', 'url', 500.0, '2026-12-20T00:00:00.000Z' FROM urls WHERE address = ?1",
            [address],
        )
        .unwrap();
    let after = facts(&fx, &cfg, all());
    let first = after
        .issues
        .iter()
        .find(|i| i.priority == target.priority)
        .unwrap();
    assert_eq!(first.examples[0], *address);
    assert_eq!(after.facts.issues[&target.id].clicks, Some(500));
    assert!(after.facts.issues.values().all(|f| f.clicks.is_some()));
    let priorities = |i: &AuditInput| {
        i.issues
            .iter()
            .map(|x| rank(&x.priority))
            .collect::<Vec<_>>()
    };
    assert_eq!(priorities(&after), priorities(&before));
}

// spec: AI-106
#[tokio::test]
async fn a_segment_limits_every_number() {
    let cfg = config();
    let fx = crawl(&cfg).await;
    let options = AuditOptions {
        segment: Some("Doppelt".into()),
        ..all()
    };
    let input = facts(&fx, &cfg, options);
    assert!(!input.issues.is_empty());
    for issue in &input.issues {
        assert!(input.facts.issues[&issue.id].count <= 2, "{issue:?}");
        assert!(
            issue.examples.iter().all(|u| u.contains("/dup-")),
            "{issue:?}"
        );
    }
    // Zahlen des ganzen Crawls stünden sonst als belegt im Bericht.
    let whole = ["Summary", "Crawl Depth"];
    assert!(input
        .facts
        .overview
        .iter()
        .all(|r| !whole.contains(&&*r.section)));
    assert_eq!(input.facts.segments.len(), 1);

    let unknown = AuditOptions {
        segment: Some("Gibt es nicht".into()),
        ..all()
    };
    assert!(collect(&fx.file, &cfg, &unknown, &|t| t, &CancelToken::new()).is_err());
}

// spec: AI-106, CRAWL-134
// Ohne gültige Zuordnung gibt es einen Fehler oder das Segment fehlt, nie eine 0.
#[tokio::test]
async fn stale_and_pending_segments_are_never_counted_as_zero() {
    let mut cfg = config();
    let fx = crawl_fixture("out-issues", cfg.clone()).await;
    let collect = |cfg: &CrawlConfig, segment: Option<&str>| {
        let options = AuditOptions {
            segment: segment.map(Into::into),
            ..all()
        };
        collect(&fx.file, cfg, &options, &|t| t, &CancelToken::new())
    };
    for segment in [None, Some("Doppelt")] {
        let error = collect(&cfg, segment).unwrap_err().to_string();
        assert!(error.contains("veraltet"), "{error}");
    }

    // Segment 2 hängt am Link Score der noch offenen Crawl-Analyse; Segment 3 könnte dessen URLs enthalten.
    let mut waiting = segment("Wartet", "0");
    waiting.groups[0].conditions[0] = SegmentCondition {
        field: "Link Score".into(),
        op: SegmentOp::GreaterThan,
        value: "0".into(),
    };
    cfg.segments.list.insert(1, waiting);
    fx.file.set_config(&cfg).unwrap();
    fx.file
        .conn()
        .execute("DELETE FROM analysis_steps", [])
        .unwrap();
    refresh_current(&fx.file, &CancelToken::new()).unwrap();
    assert_eq!(
        pending_segments(&fx.file, &cfg).unwrap(),
        ["Wartet", "Ohne"]
    );
    let input = collect(&cfg, None).unwrap();
    let names: Vec<_> = input
        .facts
        .segments
        .iter()
        .map(|s| (&*s.name, s.urls))
        .collect();
    assert_eq!(names, [("Doppelt", 2)]);
    assert!(collect(&cfg, Some("Doppelt")).is_ok());
    for name in ["Wartet", "Ohne"] {
        let error = collect(&cfg, Some(name)).unwrap_err().to_string();
        assert!(error.contains("ausstehend"), "{error}");
    }
}

// spec: UI-151, AI-106
// Der Plan übernimmt Einstufung und Abschalten aus dem Profil; ohne Einträge bleibt er unverändert.
#[tokio::test]
async fn the_plan_follows_the_issue_overrides_of_the_profile() {
    let cfg = config();
    let fx = crawl(&cfg).await;
    let before = facts(&fx, &cfg, all());
    let mut changed = cfg.clone();
    changed.issues.overrides = vec![
        os_model::IssueOverride {
            id: "page-titles-duplicate".into(),
            enabled: Some(false),
            ..Default::default()
        },
        os_model::IssueOverride {
            id: "page-titles-over-max-chars".into(),
            issue_type: Some(os_model::IssueType::Issue),
            priority: Some(os_model::IssuePriority::High),
            ..Default::default()
        },
    ];
    let after = facts(&fx, &changed, all());
    assert!(before
        .issues
        .iter()
        .any(|i| i.id == "page-titles-duplicate"));
    assert!(!after.issues.iter().any(|i| i.id == "page-titles-duplicate"));
    assert_eq!(after.total_issues, before.total_issues - 1);
    let moved = after
        .issues
        .iter()
        .find(|i| i.id == "page-titles-over-max-chars")
        .unwrap();
    assert_eq!(moved.priority, "High");
    assert_order(&after);
}

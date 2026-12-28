//! Unabhängige Abnahme UI-151 (Kern): Zeilen, Zähler und Reihenfolge der Issue-Liste mit Anpassungen im Profil.
//!
//! Erwartungen aus 05 UI-151 (samt Klarstellung vom 29.12.2026), UI-062, UI-063 und 02 ONPAGE-182. Fixtures: `ui/fx-ui-basic`,
//! `ui/fx-issues-acceptance` (Befunde siehe dort) und für eigene KI-Fragen `ai/d04-acceptance`.
// acceptance: independent

#[path = "../../../tests/fixtures/ai/d04-acceptance/answers.rs"]
mod answers;

use std::collections::BTreeSet;

use os_analyze::analysis::{run_after_crawl, CancelToken};
use os_analyze::issues::{self, override_warnings, IssueRow, IssueShow, Issues};
use os_analyze::segments;
use os_analyze::views::{filter_counts, query_view, ColumnSelection, FilterCount, ViewQuery};
use os_engine::testing::{crawl_fixture, FixtureCrawl};
use os_model::{
    ConfigIssueKind, CrawlConfig, FilterState, IssueOverride, IssuePriority, IssueType,
    SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp, Value,
};
use os_store::CrawlFile;

const TWINS: &str = "page-titles-duplicate";
const ALT: &str = "images-missing-alt-text";
const IMAGE_TITLE: &str = "images-missing-title-attribute";
const NO_TITLE: &str = "page-titles-missing";

fn base() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.http.retries_network = 0;
    cfg
}

fn off(id: &str) -> IssueOverride {
    IssueOverride {
        id: id.into(),
        enabled: Some(false),
        ..IssueOverride::default()
    }
}

fn on(id: &str) -> IssueOverride {
    IssueOverride {
        id: id.into(),
        enabled: Some(true),
        ..IssueOverride::default()
    }
}

fn rated(id: &str, issue_type: IssueType, priority: IssuePriority) -> IssueOverride {
    IssueOverride {
        id: id.into(),
        issue_type: Some(issue_type),
        priority: Some(priority),
        ..IssueOverride::default()
    }
}

fn with(cfg: &CrawlConfig, overrides: Vec<IssueOverride>) -> CrawlConfig {
    let mut cfg = cfg.clone();
    cfg.issues.overrides = overrides;
    cfg
}

async fn analysed(scenario: &str) -> FixtureCrawl {
    let fx = crawl_fixture(scenario, base()).await;
    run_after_crawl(fx.file.path(), &CancelToken::new()).unwrap();
    fx
}

fn show(file: &CrawlFile, cfg: &CrawlConfig, show: IssueShow) -> Vec<IssueRow> {
    Issues::new(cfg).rows(&filter_counts(file, cfg).unwrap(), show)
}

fn find<'a>(rows: &'a [IssueRow], id: &str) -> Option<&'a IssueRow> {
    let hits: Vec<_> = rows.iter().filter(|r| r.id == id).collect();
    assert!(hits.len() <= 1, "{id} steht mehrfach in der Liste");
    hits.first().copied()
}

fn urls(file: &CrawlFile, cfg: &CrawlConfig, tab: &str, filter: &str) -> Vec<String> {
    let mut q = ViewQuery::new(tab, filter);
    q.columns = ColumnSelection::Named(vec!["Address".into()]);
    q.limit = 500;
    let mut out: Vec<String> = query_view(file, cfg, &q)
        .unwrap()
        .rows
        .iter()
        .map(|r| match &r[0] {
            Value::Text(s) => s.clone(),
            other => panic!("Address: {other:?}"),
        })
        .collect();
    out.sort();
    out
}

/// Standardsortierung nach UI-062; der Name entscheidet nur bei Namen ohne Platzhalter.
fn assert_sorted(rows: &[IssueRow]) {
    let rank = |r: &IssueRow| {
        let t = match r.issue_type {
            IssueType::Issue => 0,
            IssueType::Warning => 1,
            IssueType::Opportunity => 2,
        };
        let p = match r.priority {
            IssuePriority::High => 0,
            IssuePriority::Medium => 1,
            IssuePriority::Low => 2,
        };
        (t, p, std::cmp::Reverse(r.count))
    };
    for pair in rows.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        assert!(rank(a) <= rank(b), "Reihenfolge: {a:?} vor {b:?}");
        if rank(a) == rank(b)
            && a.tab == b.tab
            && !a.filter.contains('{')
            && !b.filter.contains('{')
        {
            assert!(a.filter <= b.filter, "Name: {a:?} vor {b:?}");
        }
    }
}

// spec: UI-151
// spec: UI-062
// acceptance: independent
// Kriterium 1 an `fx-ui-basic`: Abschalten nimmt „Page Titles: Duplicate“ aus „Im Crawl gefunden“, „Abgeschaltet“ nennt es mit
// derselben Anzahl, der Filter liefert dieselben URLs, und alle anderen Zeilen bleiben, wie sie waren.
#[tokio::test]
async fn a_disabled_issue_moves_to_disabled_and_its_filter_keeps_its_urls() {
    let fx = analysed("ui/fx-ui-basic").await;
    let plain = base();
    let before = show(&fx.file, &plain, IssueShow::Found);
    let row = find(&before, TWINS).expect("doppelte Titel in fx-ui-basic");
    let pages = urls(&fx.file, &plain, "Page Titles", "Duplicate");
    assert_eq!(row.count, 2);
    assert_eq!(
        pages,
        [fx.site.url("/page-1.html"), fx.site.url("/page-2.html")]
    );

    let cfg = with(&plain, vec![off(TWINS)]);
    let found = show(&fx.file, &cfg, IssueShow::Found);
    assert!(find(&found, TWINS).is_none());
    let rest: Vec<_> = before.iter().filter(|r| r.id != TWINS).cloned().collect();
    assert_eq!(found, rest, "andere Zeilen unverändert");
    let disabled = show(&fx.file, &cfg, IssueShow::Disabled);
    assert_eq!(find(&disabled, TWINS), Some(row));
    let all = show(&fx.file, &cfg, IssueShow::All);
    assert_eq!(find(&all, TWINS).map(|r| r.count), Some(2));
    assert_eq!(urls(&fx.file, &cfg, "Page Titles", "Duplicate"), pages);
    assert_eq!(
        filter_counts(&fx.file, &cfg).unwrap(),
        filter_counts(&fx.file, &plain).unwrap(),
        "Filterzähler hängen nicht an der Einstufung"
    );
}

// spec: UI-151
// spec: UI-062
// acceptance: independent
// Kriterium 2 („Images: Missing Alt Text“ auf Issue/High): neue Einstufung und Sortierung bei gleicher Anzahl und gleichen URLs. Nur
// Typ oder nur Priorität zu ändern, lässt den anderen Wert beim Katalog.
#[tokio::test]
async fn a_new_rating_sorts_the_row_and_leaves_its_urls_alone() {
    let fx = analysed("ui/fx-issues-acceptance").await;
    let plain = base();
    let before = show(&fx.file, &plain, IssueShow::Found);
    assert_sorted(&before);
    let row = find(&before, ALT).expect("Bild mit leerem alt").clone();
    assert_eq!(
        (row.issue_type, row.priority, row.count),
        (IssueType::Issue, IssuePriority::Low, 1)
    );

    let cfg = with(
        &plain,
        vec![rated(ALT, IssueType::Issue, IssuePriority::High)],
    );
    let after = show(&fx.file, &cfg, IssueShow::Found);
    assert_sorted(&after);
    assert_eq!(after.len(), before.len());
    let new = find(&after, ALT).unwrap();
    assert_eq!(
        (new.issue_type, new.priority, new.count, new.pct),
        (IssueType::Issue, IssuePriority::High, row.count, row.pct)
    );
    let place = |rows: &[IssueRow]| rows.iter().position(|r| r.id == ALT).unwrap();
    let highs = before
        .iter()
        .filter(|r| r.issue_type == IssueType::Issue && r.priority == IssuePriority::High)
        .count();
    assert!(place(&before) >= highs, "vorher unter den hohen Issues");
    assert!(place(&after) <= highs, "jetzt unter den hohen Issues");
    assert_eq!(
        urls(&fx.file, &cfg, "Images", "Missing Alt Text"),
        [fx.site.url("/logo.png")]
    );

    for (change, want) in [
        (
            IssueOverride {
                id: ALT.into(),
                issue_type: Some(IssueType::Warning),
                ..IssueOverride::default()
            },
            (IssueType::Warning, IssuePriority::Low),
        ),
        (
            IssueOverride {
                id: ALT.into(),
                priority: Some(IssuePriority::Medium),
                ..IssueOverride::default()
            },
            (IssueType::Issue, IssuePriority::Medium),
        ),
    ] {
        let cfg = with(&plain, vec![change]);
        let rows = show(&fx.file, &cfg, IssueShow::Found);
        assert_sorted(&rows);
        let r = find(&rows, ALT).unwrap();
        assert_eq!((r.issue_type, r.priority), want);
        assert!(Issues::new(&cfg).is_customised(ALT));
    }
}

/// Zähler, deren Voraussetzung fehlt (Crawl-Analyse, Einstellung, Rendering).
fn missing_requirement(c: &FilterCount) -> bool {
    matches!(
        c.state,
        FilterState::NeedsCrawlAnalysis | FilterState::NeedsConfig(_) | FilterState::NeedsRendering
    )
}

// spec: UI-151
// acceptance: independent
// Kriterium 3: „Alle“ nennt jedes Issue mit erfüllter Voraussetzung genau einmal, auch mit 0 URLs; Issues mit fehlender
// Voraussetzung fehlen (hier: vor der Crawl-Analyse und bei abgeschalteter Funktion).
#[tokio::test]
async fn all_lists_empty_issues_but_none_with_a_missing_requirement() {
    let fx = crawl_fixture("ui/fx-issues-acceptance", base()).await;
    let cfg = base();
    let counts = filter_counts(&fx.file, &cfg).unwrap();
    let catalog = Issues::new(&cfg);
    let id = |c: &FilterCount| {
        catalog
            .iter()
            .find(|e| e.tab == c.tab && (e.filter == c.filter || e.filter == c.label))
            .map(|e| e.id.clone())
    };
    let ready: BTreeSet<String> = counts
        .iter()
        .filter(|c| c.state == FilterState::Ready)
        .filter_map(id)
        .collect();
    let missing: BTreeSet<String> = counts
        .iter()
        .filter(|c| missing_requirement(c))
        .filter_map(id)
        .collect();
    assert!(!missing.is_empty(), "die Fixture prüft sonst nichts");

    let all = show(&fx.file, &cfg, IssueShow::All);
    assert_sorted(&all);
    let listed: BTreeSet<String> = all.iter().map(|r| r.id.clone()).collect();
    assert_eq!(listed.len(), all.len(), "jedes Issue einmal");
    assert!(ready.is_subset(&listed), "{:?}", ready.difference(&listed));
    assert!(
        missing.is_disjoint(&listed),
        "{:?}",
        missing.intersection(&listed)
    );
    assert_eq!(find(&all, NO_TITLE).map(|r| r.count), Some(0));
    // Der Standard bleibt bei Zeilen ab einer URL.
    let found = show(&fx.file, &cfg, IssueShow::Found);
    assert!(found.iter().all(|r| r.count > 0));
    assert_eq!(IssueShow::default(), IssueShow::Found);
}

// spec: UI-151
// acceptance: independent
// Klarstellung: „Abgeschaltet“ zeigt auch abgeschaltete Issues mit 0 URLs, und nur abgeschaltete.
#[tokio::test]
async fn disabled_lists_exactly_the_disabled_issues_even_without_urls() {
    let fx = analysed("ui/fx-issues-acceptance").await;
    let cfg = with(&base(), vec![off(NO_TITLE), off(TWINS)]);
    let rows = show(&fx.file, &cfg, IssueShow::Disabled);
    let got: BTreeSet<(&str, u64)> = rows.iter().map(|r| (r.id.as_str(), r.count)).collect();
    // `images-missing-title-attribute` ist ab Werk aus (ONPAGE-182): `/logo.png` hat keinen `title`.
    assert_eq!(
        got,
        BTreeSet::from([(NO_TITLE, 0), (TWINS, 2), (IMAGE_TITLE, 1)])
    );
}

// spec: UI-151
// spec: ONPAGE-182
// acceptance: independent
// Kriterium 6: ab Werk nur unter „Alle“/„Abgeschaltet“, nach dem Einschalten unter „Im Crawl gefunden“ als Opportunity/Low. Genau
// dieses eine Issue ist laut Spec ab Werk aus.
#[tokio::test]
async fn an_issue_that_is_off_by_default_can_be_turned_on() {
    let fx = analysed("ui/fx-issues-acceptance").await;
    let plain = base();
    let off_by_default: Vec<&str> = issues::catalog()
        .iter()
        .filter(|e| !e.default_enabled)
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(off_by_default, [IMAGE_TITLE]);
    assert!(find(&show(&fx.file, &plain, IssueShow::Found), IMAGE_TITLE).is_none());
    for which in [IssueShow::All, IssueShow::Disabled] {
        let rows = show(&fx.file, &plain, which);
        assert_eq!(find(&rows, IMAGE_TITLE).map(|r| r.count), Some(1));
    }
    assert!(!Issues::new(&plain).is_customised(IMAGE_TITLE));

    let cfg = with(&plain, vec![on(IMAGE_TITLE)]);
    let found = show(&fx.file, &cfg, IssueShow::Found);
    assert_sorted(&found);
    let row = find(&found, IMAGE_TITLE).unwrap();
    assert_eq!(
        (row.issue_type, row.priority, row.count),
        (IssueType::Opportunity, IssuePriority::Low, 1)
    );
    assert!(find(&show(&fx.file, &cfg, IssueShow::Disabled), IMAGE_TITLE).is_none());
    // Klarstellung: Ein eingeschaltetes Issue, das ab Werk aus ist, gilt als angepasst.
    assert!(Issues::new(&cfg).is_customised(IMAGE_TITLE));
}

// spec: UI-151
// acceptance: independent
// Kriterium 5: Unbekannte Kennungen geben je eine Warnung mit Feldpfad und ändern sonst nichts; bekannte Einträge daneben wirken.
#[tokio::test]
async fn unknown_ids_warn_with_their_path_and_change_nothing() {
    let fx = analysed("ui/fx-issues-acceptance").await;
    let plain = base();
    let cfg = with(&plain, vec![off("from-a-newer-version")]);
    assert_eq!(
        show(&fx.file, &cfg, IssueShow::All),
        show(&fx.file, &plain, IssueShow::All)
    );
    let mixed = with(
        &plain,
        vec![off("from-a-newer-version"), off(TWINS), on("also-unknown")],
    );
    let warnings = override_warnings(&mixed);
    let paths: Vec<&str> = warnings.iter().map(|w| w.path.as_str()).collect();
    assert_eq!(paths.len(), 2, "{warnings:?}");
    assert!(paths[0].starts_with("issues.overrides[0]"), "{paths:?}");
    assert!(paths[1].starts_with("issues.overrides[2]"), "{paths:?}");
    assert!(warnings.iter().all(|w| w.kind == ConfigIssueKind::Warning));
    assert!(warnings[0].message.contains("from-a-newer-version"));
    assert!(find(&show(&fx.file, &mixed, IssueShow::Found), TWINS).is_none());
    assert!(override_warnings(&plain).is_empty());
}

// spec: UI-151
// acceptance: independent
// Klarstellung: Die Segment-Bedingung „hat Issue“ prüft den Befund selbst und findet auch abgeschaltete Issues.
#[tokio::test]
async fn the_segment_condition_still_finds_a_disabled_issue() {
    let fx = analysed("ui/fx-issues-acceptance").await;
    let mut plain = base();
    plain.segments.list = vec![SegmentConfig {
        name: "Twins".into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Issues".into(),
                op: SegmentOp::HasIssue,
                value: TWINS.into(),
            }],
        }],
    }];
    let members = |cfg: &CrawlConfig| -> Vec<u32> {
        let a = segments::preview(&fx.file, cfg, &Default::default()).unwrap();
        a.segments[0].iter().collect()
    };
    let before = members(&plain);
    assert_eq!(before.len(), 2);
    assert_eq!(members(&with(&plain, vec![off(TWINS)])), before);
    let rated = rated(TWINS, IssueType::Issue, IssuePriority::High);
    assert_eq!(members(&with(&plain, vec![rated])), before);
}

// spec: UI-151
// spec: AI-041 [M4]
// acceptance: independent
// Klarstellung: Issues aus eigenen KI-Fragen lassen sich wie Katalogeinträge umstufen und abschalten.
#[test]
fn issues_of_own_questions_can_be_customised_too() {
    let plain = answers::config(&[answers::OWN]);
    let dir = tempfile::tempdir().unwrap();
    let file = answers::create(dir.path(), "own.ospider", plain.clone(), true);
    let before = show(&file, &plain, IssueShow::Found);
    let own = before
        .iter()
        .find(|r| r.filter.contains(answers::OWN_NAME))
        .expect("Issue der eigenen Frage");
    assert_eq!(
        (own.issue_type, own.priority, own.count),
        (IssueType::Warning, IssuePriority::Low, 2)
    );

    let cfg = with(
        &plain,
        vec![rated(&own.id, IssueType::Issue, IssuePriority::High)],
    );
    assert!(override_warnings(&cfg).is_empty());
    let rows = show(&file, &cfg, IssueShow::Found);
    let new = find(&rows, &own.id).unwrap();
    assert_eq!(
        (new.issue_type, new.priority, new.count),
        (IssueType::Issue, IssuePriority::High, 2)
    );

    let cfg = with(&plain, vec![off(&own.id)]);
    assert!(override_warnings(&cfg).is_empty());
    assert!(find(&show(&file, &cfg, IssueShow::Found), &own.id).is_none());
    let disabled = show(&file, &cfg, IssueShow::Disabled);
    assert_eq!(find(&disabled, &own.id).map(|r| r.count), Some(2));
}

// spec: UI-151
// acceptance: independent
// „Wirksam ist überall dieselbe Einstufung“: auch die Befundsicht für „Frag den Crawl“ (AI-100) nennt die neue Einstufung und lässt
// abgeschaltete Issues weg.
#[tokio::test]
async fn the_issue_view_for_questions_uses_the_same_rating() {
    let fx = analysed("ui/fx-issues-acceptance").await;
    let cfg = with(
        &base(),
        vec![
            off(TWINS),
            rated(ALT, IssueType::Warning, IssuePriority::High),
        ],
    );
    fx.file.set_config(&cfg).unwrap();
    let hits = issues::hits(&fx.file, false, &os_model::CancelToken::new()).unwrap();
    assert!(!hits.iter().any(|h| h.issue_id == TWINS));
    let mut got: Vec<_> = hits
        .iter()
        .map(|h| {
            (
                h.issue_id.clone(),
                h.issue_type.clone(),
                h.issue_priority.clone(),
                h.url_ids.len() as u64,
            )
        })
        .collect();
    let mut want: Vec<_> = show(&fx.file, &cfg, IssueShow::Found)
        .into_iter()
        .map(|r| {
            (
                r.id,
                r.issue_type.to_string(),
                r.priority.to_string(),
                r.count,
            )
        })
        .collect();
    got.sort();
    want.sort();
    assert_eq!(got, want);
}

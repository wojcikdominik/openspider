//! Auswahl für „Fehler erneut prüfen“ (CRAWL-131, Nachtrag 27.12.2026) auf einer von Hand gefüllten Crawl-Datei: mit und
//! ohne den Index `links_target` (K-74: ein pausierter Crawl hat ihn nicht).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use os_model::{CrawlConfig, CrawlMode, IdSource, RandomIds, Timestamp, UrlId};
use os_store::queries::error_recheck::{
    counts, outcome, plan, ErrorCounts, ErrorGroups, ErrorPage, RecheckOutcome,
};
use os_store::{link_index, CrawlFile, CrawlInit, StorageProfile};

const ALL: ErrorGroups = ErrorGroups {
    client: true,
    server: true,
    no_response: true,
};

fn file(dir: &std::path::Path) -> CrawlFile {
    let at = Timestamp::from_unix_millis(1_800_000_000_000);
    CrawlFile::create(
        &dir.join("c.ospider"),
        &CrawlInit {
            crawl_id: RandomIds.new_crawl_id(at),
            mode: CrawlMode::Spider,
            start_url: Some("https://www.example.com/".into()),
            list_source: None,
            project: String::new(),
            name: "fehler".into(),
            config: CrawlConfig::default(),
            created_at: at,
        },
        StorageProfile::Balanced,
    )
    .unwrap()
}

struct Row<'a> {
    id: i64,
    status: Option<i64>,
    reason: Option<&'a str>,
    internal: bool,
    shown: bool,
}

fn url(f: &CrawlFile, r: Row<'_>) {
    f.conn()
        .execute(
            "INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,url_length,\
                              status_code,no_response_reason,robots_blocked) \
             VALUES (?1,?2,?2,'https://www.example.com',?3,?4,?5,'link',0,30,?6,?7,?8)",
            rusqlite::params![
                r.id,
                format!("https://www.example.com/{}", r.id),
                r.internal,
                r.shown,
                if r.status.is_some() { "done" } else { "queued" },
                r.status,
                r.reason,
                r.reason.is_some_and(|x| x.starts_with("blocked_by_robots")),
            ],
        )
        .unwrap();
}

fn page(f: &CrawlFile, id: i64, status: i64) {
    url(
        f,
        Row {
            id,
            status: Some(status),
            reason: None,
            internal: true,
            shown: true,
        },
    );
}

fn link(f: &CrawlFile, from: i64, to: i64) {
    f.conn()
        .execute(
            "INSERT INTO links(source_id,target_id,target_raw,link_type,position,follow) VALUES (?1,?2,'x','Hyperlink',0,1)",
            [from, to],
        )
        .unwrap();
    f.conn()
        .execute(
            "UPDATE url_counters SET inlinks_all = inlinks_all + 1 WHERE url_id = ?1",
            [to],
        )
        .unwrap();
}

fn ids(v: &[UrlId]) -> Vec<i64> {
    v.iter().map(|u| u.0).collect()
}

// spec: CRAWL-131
#[test]
fn only_failed_requests_are_error_pages() {
    let dir = tempfile::tempdir().unwrap();
    let f = file(dir.path());
    let mut id = 0;
    let mut add = |status, reason, internal, shown| {
        id += 1;
        url(
            &f,
            Row {
                id,
                status,
                reason,
                internal,
                shown,
            },
        );
    };
    add(Some(404), None, true, true); // 1
    add(Some(410), None, false, true); // 2: extern
    add(Some(503), None, true, true); // 3
    add(Some(0), Some("connection_refused"), true, true); // 4
    add(Some(0), Some("response_timeout"), false, true); // 5
                                                         // keine Fehlerseiten:
    add(Some(200), None, true, true);
    add(Some(301), None, true, true);
    add(None, None, true, true); // noch nicht abgerufen
    add(Some(0), Some("blocked_by_robots"), true, true);
    add(Some(0), Some("blocked_by_robots_unreachable"), true, true);
    add(Some(0), Some("blocked_private_target"), true, true);
    add(Some(0), Some("too_many_redirects"), true, true);
    add(Some(404), None, true, false); // Hilfsabruf (robots.txt), nicht angezeigt
    assert_eq!(
        counts(f.conn()).unwrap(),
        ErrorCounts {
            client: 2,
            server: 1,
            no_response: 2
        }
    );
    let chosen = |groups| {
        let p = plan(f.conn(), groups, Some(10)).unwrap();
        p.errors.iter().map(|e| e.id.0).collect::<Vec<_>>()
    };
    assert_eq!(chosen(ALL), [1, 2, 3, 4, 5]);
    assert_eq!(
        chosen(ErrorGroups {
            client: false,
            ..ALL
        }),
        [3, 4, 5]
    );
}

// spec: CRAWL-131
#[test]
fn linking_pages_are_limited_per_error_ordered_and_unique_with_and_without_the_index() {
    let dir = tempfile::tempdir().unwrap();
    let f = file(dir.path());
    // Seiten 1–25 verlinken auf 101; 24 und 25 zusätzlich auf 102; 101 verlinkt auf 102. 103 verlinkt niemand.
    // Die Links stehen in umgekehrter Reihenfolge und doppelt in der Datei.
    for id in 1..=25 {
        page(&f, id, 200);
    }
    for id in 101..=103 {
        page(&f, id, 404);
    }
    url(
        &f,
        Row {
            id: 200,
            status: Some(200),
            reason: None,
            internal: false,
            shown: true,
        },
    );
    link(&f, 200, 102); // externe Quelle: keine verlinkende Seite
    link(&f, 1, 103);
    f.conn()
        .execute(
            "UPDATE links SET link_type = 'HTTP Redirect' WHERE target_id = 103",
            [],
        )
        .unwrap(); // eine Weiterleitung allein verlinkt nicht
    for id in (1..=25).rev() {
        link(&f, id, 101);
        link(&f, id, 101);
    }
    for (from, to) in [(101, 102), (25, 102), (24, 102)] {
        link(&f, from, to);
    }
    let error = |id, linked, incomplete| ErrorPage {
        id: UrlId(id),
        linked,
        incomplete,
    };
    for index in [true, false] {
        if index {
            link_index::ensure(f.conn()).unwrap();
        } else {
            link_index::drop_index(f.conn()).unwrap();
        }
        let ten = plan(f.conn(), ALL, Some(10)).unwrap();
        assert_eq!(
            ids(&ten.linking),
            (1..=10).chain([24, 25]).collect::<Vec<_>>(),
            "Index {index}"
        );
        assert_eq!(
            ten.errors,
            [
                error(101, true, true),
                error(102, true, false),
                error(103, false, false)
            ],
            "Index {index}"
        );
        assert_eq!(ten.urls(), 15);
        let all = plan(f.conn(), ALL, None).unwrap();
        assert_eq!(ids(&all.linking), (1..=25).collect::<Vec<_>>());
        assert!(all.errors.iter().all(|e| !e.incomplete));
        let none = plan(f.conn(), ALL, Some(0)).unwrap();
        assert!(none.linking.is_empty());
        assert_eq!(
            none.errors,
            [
                error(101, true, false),
                error(102, true, false),
                error(103, false, false)
            ]
        );
    }
}

// spec: CRAWL-131
#[test]
fn a_page_linking_only_to_itself_is_not_linked() {
    let dir = tempfile::tempdir().unwrap();
    let f = file(dir.path());
    page(&f, 1, 200);
    page(&f, 2, 404); // nur Links auf sich selbst
    page(&f, 3, 404); // auf sich selbst und von Seite 1
    for (from, to) in [(2, 2), (2, 2), (3, 3), (1, 3)] {
        link(&f, from, to);
    }
    let error = |id, linked, incomplete| ErrorPage {
        id: UrlId(id),
        linked,
        incomplete,
    };
    let none = plan(f.conn(), ALL, Some(0)).unwrap();
    assert_eq!(none.errors, [error(2, false, false), error(3, true, false)]);
    // Der Link auf sich selbst belegt keinen Platz der Höchstzahl.
    let one = plan(f.conn(), ALL, Some(1)).unwrap();
    assert_eq!(ids(&one.linking), [1]);
    assert_eq!(one.errors, [error(2, false, false), error(3, true, false)]);
    // Seite 1 verlinkt nicht mehr auf 3: Der Link auf sich selbst hält sie nicht „verlinkt“.
    f.conn()
        .execute_batch(
            "DELETE FROM links WHERE source_id = 1; \
             UPDATE url_counters SET inlinks_all = inlinks_all - 1 WHERE url_id = 3;",
        )
        .unwrap();
    assert_eq!(
        outcome(f.conn(), &one.errors).unwrap(),
        RecheckOutcome {
            fixed: 0,
            unlinked: 1,
            failing: 1
        }
    );
}

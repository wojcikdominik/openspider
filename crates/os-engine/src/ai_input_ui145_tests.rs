//! 05 UI-145, Nachtrag 11.12.2026 mit Ergänzung: Die Eingabe der KI-Warteschlange (Grundmenge G, [`url_rows`]) liefert
//! mit und ohne `links_target` dieselben Seiten wie bisher; ohne Index höchstens ein Durchlauf über `links` und kein
//! Tabellendurchlauf in einer korrelierten Unterabfrage, mit Index die Suche je URL über `links_target`.
//! Included by `ai_input.rs`.
use super::*;
use os_model::{CrawlMode, Timestamp};
use os_store::{CrawlInit, StorageProfile};
use std::collections::BTreeSet;

/// Abfrage von `url_rows` vor dem Nachtrag (Wortlaut auf main `533e280f`).
const OLD_URL_ROWS: &str = "SELECT u.id FROM urls u WHERE u.is_internal = 1 AND u.status_code IS NOT NULL \
     AND u.discovered_via <> 'robots_txt' \
     AND NOT (EXISTS (SELECT 1 FROM links l WHERE l.target_id = u.id AND l.link_type IN ('Image','CSS','JavaScript','Media')) \
          AND NOT EXISTS (SELECT 1 FROM links l WHERE l.target_id = u.id \
                          AND l.link_type NOT IN ('Image','CSS','JavaScript','Media'))) \
     AND NOT EXISTS (SELECT 1 FROM image_instances i WHERE i.image_id = u.id) \
     ORDER BY u.id";

/// Zusätzlich zu `fx-ui-basic`: CSS, JavaScript, Medien, ein Bild nur als Bildinstanz, eine HTML-URL nur mit
/// Ressourcenverweisen, eine Seite mit Ressourcen- und Hyperlink-Verweis, eine nur mit Canonical-Verweis, eine ohne
/// Verweis, die `robots.txt` und eine URL ohne Antwort.
const RESOURCES: &str = "
INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,url_length,content_class,status_code,status,indexability,title_1) VALUES
(20,'https://site.test/style.css','https://site.test/style.css','https://site.test',1,1,'done','link',0,27,'CSS',200,'OK','Indexable',NULL),
(21,'https://site.test/app.js','https://site.test/app.js','https://site.test',1,1,'done','link',0,24,'JavaScript',200,'OK','Indexable',NULL),
(22,'https://site.test/clip.mp4','https://site.test/clip.mp4','https://site.test',1,1,'done','link',0,26,'Media',200,'OK','Indexable',NULL),
(23,'https://site.test/photo.jpg','https://site.test/photo.jpg','https://site.test',1,1,'done','link',0,27,'Images',200,'OK','Indexable',NULL),
(24,'https://site.test/embedded','https://site.test/embedded','https://site.test',1,1,'done','link',0,26,'HTML',200,'OK','Indexable','Embedded'),
(25,'https://site.test/both','https://site.test/both','https://site.test',1,1,'done','link',0,22,'HTML',200,'OK','Indexable','Both'),
(26,'https://site.test/canonical','https://site.test/canonical','https://site.test',1,1,'done','link',0,27,'HTML',200,'OK','Indexable','Canonical'),
(27,'https://site.test/orphan','https://site.test/orphan','https://site.test',1,1,'done','sitemap',0,24,'HTML',200,'OK','Indexable','Orphan'),
(28,'https://site.test/robots.txt','https://site.test/robots.txt','https://site.test',1,1,'done','robots_txt',0,28,'Other',200,'OK',NULL,NULL),
(29,'https://site.test/timeout','https://site.test/timeout','https://site.test',1,1,'done','link',0,25,'Unknown',NULL,NULL,NULL,NULL);
INSERT INTO links(id,source_id,target_id,target_raw,link_type,position,anchor,follow,link_origin) VALUES
(20,1,20,'/style.css','CSS',10,NULL,1,'HTML'),
(21,2,20,'/style.css','CSS',10,NULL,1,'HTML'),
(22,1,21,'/app.js','JavaScript',11,NULL,1,'HTML'),
(23,1,22,'/clip.mp4','Media',12,NULL,1,'HTML'),
(24,1,24,'/embedded','JavaScript',13,NULL,1,'HTML'),
(25,2,24,'/embedded','Image',11,NULL,1,'HTML'),
(26,1,25,'/both','CSS',14,NULL,1,'HTML'),
(27,2,25,'/both','Hyperlink',12,'Both',1,'HTML'),
(28,2,26,'/canonical','Canonical',13,NULL,1,'HTML'),
(29,1,29,'/timeout','Hyperlink',15,'Timeout',1,'HTML');
INSERT INTO image_instances(page_id,image_id,src_raw,source,alt_present,position) VALUES(2,23,'/photo.jpg','img',1,1);
";

/// Seiten von G in der Fixture.
const EXPECTED: [&str; 8] = [
    "https://site.test/",
    "https://site.test/blog/a",
    "https://site.test/old",
    "https://site.test/missing",
    "https://site.test/noindex",
    "https://site.test/both",
    "https://site.test/canonical",
    "https://site.test/orphan",
];

fn fixture() -> (tempfile::TempDir, CrawlFile) {
    let dir = tempfile::tempdir().unwrap();
    let file = CrawlFile::create(
        &dir.path().join("ui145-ai-input.ospider"),
        &CrawlInit {
            crawl_id: "00000000-0000-0000-0000-000000001146".parse().unwrap(),
            mode: CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: "ui145".into(),
            name: "ui145-ai-input".into(),
            config: CrawlConfig::default(),
            created_at: Timestamp::UNIX_EPOCH,
        },
        StorageProfile::Balanced,
    )
    .unwrap();
    file.conn()
        .execute_batch(include_str!(
            "../../../apps/desktop/src/ipc/__fixtures__/k06/fx-ui-basic/scenario.sql"
        ))
        .unwrap();
    file.conn().execute_batch(RESOURCES).unwrap();
    (dir, file)
}

/// (id, parent, detail) von `EXPLAIN QUERY PLAN`.
fn explain(file: &CrawlFile, sql: &str) -> Vec<(i64, i64, String)> {
    let mut stmt = file
        .conn()
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(3)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn render(plan: &[(i64, i64, String)]) -> String {
    plan.iter()
        .map(|(id, parent, d)| format!("{id}<{parent} {d}"))
        .collect::<Vec<_>>()
        .join(" ; ")
}

/// Ein Durchlauf von `links` (Alias `l`), als Tabelle oder über einen Index.
fn passes_links(detail: &str) -> bool {
    detail == "SCAN l" || detail.starts_with("SCAN l ")
}

/// Ein Durchlauf von `links` unterhalb einer korrelierten Unterabfrage (je Zeile der äußeren Menge).
fn correlated_pass(plan: &[(i64, i64, String)]) -> Option<String> {
    let parent_of = |id: i64| plan.iter().find(|(i, _, _)| *i == id).map(|(_, p, _)| *p);
    plan.iter()
        .filter(|(_, _, d)| d.starts_with("SCAN ") && !d.contains("VIRTUAL TABLE"))
        .find(|(id, _, _)| {
            let mut id = *id;
            while let Some(parent) = parent_of(id).filter(|p| *p != 0) {
                if plan
                    .iter()
                    .any(|(i, _, d)| *i == parent && d.starts_with("CORRELATED"))
                {
                    return true;
                }
                id = parent;
            }
            false
        })
        .map(|(_, _, d)| d.clone())
}

fn addresses(rows: &[UrlRow]) -> BTreeSet<String> {
    rows.iter().map(|r| r.address.clone()).collect()
}

fn ids(file: &CrawlFile, sql: &str) -> Vec<i64> {
    let mut stmt = file.conn().prepare(sql).unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, i64>(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

// spec: UI-145
// spec: AI-032
#[test]
fn queue_input_is_the_same_with_and_without_the_link_index_and_never_passes_links_per_url() {
    let (_dir, file) = fixture();
    let expected: BTreeSet<String> = EXPECTED.iter().map(|s| s.to_string()).collect();

    // Mit `links_target` (fertiger Crawl): Suche je URL über den Index, kein Durchlauf von `links` oder des Index.
    assert!(os_store::link_index::present(file.conn()).unwrap());
    let sql = url_rows_sql(&file);
    let plan = explain(&file, &sql);
    assert!(
        !plan.iter().any(|(_, _, d)| passes_links(d)),
        "mit Index: {}",
        render(&plan)
    );
    assert!(
        plan.iter()
            .any(|(_, _, d)| d.starts_with("SEARCH l") && d.contains("INDEX links_target")),
        "mit Index: {}",
        render(&plan)
    );
    let with_index = url_rows(&file).unwrap();
    assert_eq!(addresses(&with_index), expected);
    let old_ids = ids(&file, OLD_URL_ROWS);
    assert_eq!(
        with_index.iter().map(|r| r.id).collect::<Vec<_>>(),
        old_ids,
        "dieselben Seiten in derselben Reihenfolge wie vorher"
    );

    // Ohne `links_target` (pausierter Crawl, K-74): höchstens ein Durchlauf über `links`, keiner je URL.
    os_store::link_index::drop_index(file.conn()).unwrap();
    let sql = url_rows_sql(&file);
    let plan = explain(&file, &sql);
    assert_eq!(
        correlated_pass(&plan),
        None,
        "ohne Index: {}",
        render(&plan)
    );
    assert!(
        plan.iter().filter(|(_, _, d)| passes_links(d)).count() <= 1,
        "ohne Index: {}",
        render(&plan)
    );
    let without_index = url_rows(&file).unwrap();
    assert_eq!(
        without_index.iter().map(|r| r.id).collect::<Vec<_>>(),
        old_ids
    );
    assert_eq!(ids(&file, OLD_URL_ROWS), old_ids);
    // Gegenprobe: Die alte Abfrage lief ohne Index je URL über `links`.
    assert_eq!(
        correlated_pass(&explain(&file, OLD_URL_ROWS)).as_deref(),
        Some("SCAN l")
    );
}

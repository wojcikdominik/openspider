//! 05 UI-145, Nachtrag 11.12.2026 (Fix-Paket 1.1.1) – Zählung ohne Link-Index. Included by `views/counts.rs`.
//!
//! * Abfrageplan: Für jeden Tab der Registry und jeden seiner Filter zeigt `EXPLAIN QUERY PLAN` der Zählabfrage (und
//!   ihres Gegenstücks je URL, UI-145 inkrementell) auf einer Crawl-Datei ohne `links_target` keinen vollständigen
//!   Tabellendurchlauf innerhalb einer korrelierten Unterabfrage (und keinen je Zeile wiederholten Lauf eines Joins).
//! * Gleichheit: Die Zahlen aller Tabs und Filter sind ohne `links_target` dieselben wie mit; „AI Decisions“ listet
//!   dieselben URLs wie die Grundmenge vor der Änderung.
use super::*;
use crate::tabs;
use os_model::{CrawlMode, Timestamp, Value};
use os_store::{CrawlInit, StorageProfile};
use std::collections::BTreeSet;

/// Grundmenge des Tabs „AI Decisions“ vor dem Nachtrag (Wortlaut aus `tabs/ai_decisions.rs` auf main `533e280f`):
/// zwei korrelierte `EXISTS` über `links.target_id`.
const OLD_AI_DECISIONS_POPULATION: &str = "u.is_internal = 1 AND u.status_code IS NOT NULL \
     AND u.discovered_via <> 'robots_txt' \
     AND NOT (EXISTS (SELECT 1 FROM links l WHERE l.target_id = u.id AND l.link_type IN ('Image','CSS','JavaScript','Media')) \
          AND NOT EXISTS (SELECT 1 FROM links l WHERE l.target_id = u.id \
                          AND l.link_type NOT IN ('Image','CSS','JavaScript','Media'))) \
     AND NOT EXISTS (SELECT 1 FROM image_instances i WHERE i.image_id = u.id)";

/// Zusätzlich zu `fx-ui-basic`: Ressourcen (CSS, JavaScript, Medien, Bild nur als Bildinstanz), eine HTML-URL, auf die
/// nur Ressourcenverweise zeigen, eine Seite mit Ressourcen- und Hyperlink-Verweis, eine Seite nur mit Canonical-Verweis,
/// eine Seite ohne Verweis, die `robots.txt` und eine URL ohne Antwort.
const RESOURCES: &str = "
INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,url_length,content_class,status_code,status,indexability,indexability_status,crawl_depth,title_1,title_1_len,title_count,meta_desc_count,word_count) VALUES
(20,'https://site.test/style.css','https://site.test/style.css','https://site.test',1,1,'done','link',0,27,'CSS',200,'OK','Indexable',NULL,1,NULL,NULL,NULL,NULL,NULL),
(21,'https://site.test/app.js','https://site.test/app.js','https://site.test',1,1,'done','link',0,24,'JavaScript',200,'OK','Indexable',NULL,1,NULL,NULL,NULL,NULL,NULL),
(22,'https://site.test/clip.mp4','https://site.test/clip.mp4','https://site.test',1,1,'done','link',0,26,'Media',200,'OK','Indexable',NULL,1,NULL,NULL,NULL,NULL,NULL),
(23,'https://site.test/photo.jpg','https://site.test/photo.jpg','https://site.test',1,1,'done','link',0,27,'Images',200,'OK','Indexable',NULL,1,NULL,NULL,NULL,NULL,NULL),
(24,'https://site.test/embedded','https://site.test/embedded','https://site.test',1,1,'done','link',0,26,'HTML',200,'OK','Indexable',NULL,1,'Embedded',8,1,0,20),
(25,'https://site.test/both','https://site.test/both','https://site.test',1,1,'done','link',0,22,'HTML',200,'OK','Indexable',NULL,1,'Both',4,1,0,30),
(26,'https://site.test/canonical','https://site.test/canonical','https://site.test',1,1,'done','link',0,27,'HTML',200,'OK','Indexable',NULL,1,'Canonical',9,1,0,40),
(27,'https://site.test/orphan','https://site.test/orphan','https://site.test',1,1,'done','sitemap',0,24,'HTML',200,'OK','Indexable',NULL,1,'Orphan',6,1,0,50),
(28,'https://site.test/robots.txt','https://site.test/robots.txt','https://site.test',1,1,'done','robots_txt',0,28,'Other',200,'OK',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL),
(29,'https://site.test/timeout','https://site.test/timeout','https://site.test',1,1,'done','link',0,25,'Unknown',NULL,NULL,NULL,NULL,1,NULL,NULL,NULL,NULL,NULL);
INSERT INTO links(id,source_id,target_id,target_raw,link_type,position,anchor,follow,rel,target_attr,path_type,link_path,link_position,link_origin,crawlable,uncrawlable_reason) VALUES
(20,1,20,'/style.css','CSS',10,NULL,1,NULL,NULL,'Root-Relative',NULL,'Head','HTML',1,NULL),
(21,2,20,'/style.css','CSS',10,NULL,1,NULL,NULL,'Root-Relative',NULL,'Head','HTML',1,NULL),
(22,1,21,'/app.js','JavaScript',11,NULL,1,NULL,NULL,'Root-Relative',NULL,'Head','HTML',1,NULL),
(23,1,22,'/clip.mp4','Media',12,NULL,1,NULL,NULL,'Root-Relative',NULL,'Content','HTML',1,NULL),
(24,1,24,'/embedded','JavaScript',13,NULL,1,NULL,NULL,'Root-Relative',NULL,'Content','HTML',1,NULL),
(25,2,24,'/embedded','Image',11,NULL,1,NULL,NULL,'Root-Relative',NULL,'Content','HTML',1,NULL),
(26,1,25,'/both','CSS',14,NULL,1,NULL,NULL,'Root-Relative',NULL,'Head','HTML',1,NULL),
(27,2,25,'/both','Hyperlink',12,'Both',1,NULL,NULL,'Root-Relative','/html[1]/body[1]/a[2]','Content','HTML',1,NULL),
(28,2,26,'/canonical','Canonical',13,NULL,1,NULL,NULL,'Root-Relative',NULL,'Head','HTML',1,NULL),
(29,1,29,'/timeout','Hyperlink',15,'Timeout',1,NULL,NULL,'Root-Relative','/html[1]/body[1]/a[3]','Content','HTML',1,NULL);
INSERT INTO image_instances(page_id,image_id,src_raw,source,alt_present,alt,alt_len,position) VALUES(2,23,'/photo.jpg','img',1,'Foto',4,1);
INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,url_length,content_class,status_code,status,robots_blocked) VALUES
(30,'https://site.test/sitemap.xml','https://site.test/sitemap.xml','https://site.test',1,0,'done','robots_txt',0,29,'XML',200,'OK',0),
(31,'https://site.test/blocked','https://site.test/blocked','https://site.test',1,1,'done','link',0,25,'Unknown',0,'Blocked by robots.txt',1),
(32,'https://site.test/blocked.js','https://site.test/blocked.js','https://site.test',1,1,'done','link',0,28,'Unknown',0,'Blocked by robots.txt',1);
INSERT INTO sitemaps(id,url,url_id,parent_id,kind,entries,size_bytes,status_code,depth,found_via) VALUES
(1,'https://site.test/sitemap.xml',30,NULL,'urlset',60000,60000000,200,0,'robots'),
(2,'https://site.test/sitemap-index.xml',NULL,NULL,'index',60000,60000000,200,0,'robots');
INSERT INTO sitemap_entries(sitemap_id,url_id,loc_raw) VALUES(1,27,'https://site.test/orphan'),(1,2,'https://site.test/blog/a');
INSERT INTO render_blocked(url_id,position,url,reason,status) VALUES(1,0,'https://site.test/blocked.js','robots',NULL);
INSERT INTO api_errors(id,source,url,code,message,at) VALUES
(1,'psi','https://site.test/blog/a','500','Fehler','2026-12-11T08:00:00Z'),
(2,'psi',NULL,'429','Quote','2026-12-11T08:00:01Z');
";

/// Grundmenge G seitenbezogener KI-Aufgaben (08 Konventionen) in der Fixture: interne Seiten-URLs mit Antwort, ohne
/// `robots.txt`, ohne Bilder (Bildinstanz `image.png`, `photo.jpg`) und ohne URLs, auf die nur Ressourcenverweise zeigen
/// (`style.css`, `app.js`, `clip.mp4`, `embedded`); die per robots.txt gesperrten URLs haben den Status 0 (Antwort ohne
/// verwertbaren Inhalt) und gehören dazu.
const EXPECTED_AI_DECISIONS: [&str; 9] = [
    "https://site.test/",
    "https://site.test/blog/a",
    "https://site.test/old",
    "https://site.test/missing",
    "https://site.test/noindex",
    "https://site.test/both",
    "https://site.test/canonical",
    "https://site.test/blocked",
    "https://site.test/blocked.js",
];
/// Ebenfalls in G (Seite ohne Verweis aus der Sitemap).
const EXPECTED_ORPHAN: &str = "https://site.test/orphan";

/// Profil mit allen fünf Systemfragen aktiv, einem Custom-Search-Filter, einem Extraktor, einem JavaScript-Snippet und
/// einem Segment, damit möglichst viele konfigurierte Filter in der Registry stehen.
fn config(parity: bool) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ui.parity_filters = parity;
    cfg.ai.enabled = true;
    cfg.ai.active_questions = [
        "page-type",
        "search-intent",
        "soft-404",
        "title-matches-content",
        "meta-description-matches-content",
    ]
    .map(String::from)
    .to_vec();
    cfg.custom_search.filters.push(os_model::SearchFilter {
        name: "Has Main".into(),
        expression: "<main>".into(),
        ..Default::default()
    });
    cfg.custom_extraction.extractors.push(os_model::Extractor {
        name: "Heading".into(),
        expression: "//h1".into(),
        ..Default::default()
    });
    cfg.custom_js.snippets.push(os_model::JsSnippet {
        name: "Snippet".into(),
        ..Default::default()
    });
    cfg.segments.list = vec![os_model::SegmentConfig {
        name: "Blog".into(),
        color: "#336699".into(),
        groups: vec![os_model::SegmentGroup {
            conditions: vec![os_model::SegmentCondition {
                field: "Address".into(),
                op: os_model::SegmentOp::Contains,
                value: "/blog/".into(),
            }],
        }],
    }];
    cfg
}

fn fixture(cfg: &CrawlConfig) -> (tempfile::TempDir, CrawlFile) {
    let dir = tempfile::tempdir().unwrap();
    let file = CrawlFile::create(
        &dir.path().join("ui145-nachtrag.ospider"),
        &CrawlInit {
            crawl_id: "00000000-0000-0000-0000-000000001145".parse().unwrap(),
            mode: CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: "ui145".into(),
            name: "ui145-nachtrag".into(),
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
    file.conn().execute_batch(RESOURCES).unwrap();
    file.set_meta("state", "Completed").unwrap();
    (dir, file)
}

/// Die Datei wie während eines laufenden oder pausierten Crawls: ohne `links_target` (K-74).
fn without_link_index(file: &CrawlFile) {
    os_store::link_index::drop_index(file.conn()).unwrap();
    assert!(!os_store::link_index::present(file.conn()).unwrap());
}

/// Zeilen von `EXPLAIN QUERY PLAN`: (id, parent, detail).
fn explain(
    conn: &rusqlite::Connection,
    sql: &str,
    params: &[(String, Value)],
) -> Vec<(i64, i64, String)> {
    let mut stmt = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap_or_else(|e| panic!("{e}: {sql}"));
    bind_named(
        &mut stmt,
        params,
        &[(
            ":os_member_ids".into(),
            rusqlite::types::Value::Text("[1]".into()),
        )],
    )
    .unwrap();
    let mut rows = stmt.raw_query();
    let mut out = Vec::new();
    while let Some(r) = rows.next().unwrap() {
        out.push((
            r.get::<_, i64>(0).unwrap(),
            r.get::<_, i64>(1).unwrap(),
            r.get::<_, String>(3).unwrap(),
        ));
    }
    out
}

/// Name des durchlaufenen Objekts eines `SCAN`-Schritts (`SCAN l USING COVERING INDEX x` → `l`).
fn scanned(detail: &str) -> Option<&str> {
    let rest = detail.strip_prefix("SCAN ")?;
    if rest.starts_with('(') {
        return rest.split(')').next().map(|s| &rest[..s.len() + 1]);
    }
    rest.split_whitespace().next()
}

/// Welche Namen eines Plans Tabellen der Datei sind: Tabellennamen und die Aliasse, die die Abfrage ihnen gibt
/// (`FROM links l`, `JOIN urls t`). Aliasse von `WITH`-Ausdrücken (`JOIN walk w`), Unterabfragen (`(subquery-1)`),
/// virtuelle Tabellen (`json_each` eines Parameters) und konstante Zeilen sind keine Tabellen der Datei.
struct FileTables {
    tables: BTreeSet<String>,
    aliases: Vec<(String, String)>,
}
impl FileTables {
    fn new(conn: &rusqlite::Connection, sql: &str) -> Self {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
            .unwrap();
        let tables: BTreeSet<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let tokens: Vec<&str> = sql
            .split(|c: char| c.is_whitespace() || c == ',' || c == '(' || c == ')')
            .filter(|t| !t.is_empty())
            .collect();
        let aliases = tokens
            .windows(3)
            .filter(|w| w[0].eq_ignore_ascii_case("FROM") || w[0].eq_ignore_ascii_case("JOIN"))
            .map(|w| (w[2].to_string(), w[1].to_string()))
            .collect();
        Self { tables, aliases }
    }
    fn is_table(&self, name: &str) -> bool {
        self.tables.contains(name)
            || self
                .aliases
                .iter()
                .any(|(alias, table)| alias == name && self.tables.contains(table))
    }
    /// Ein vollständiger Durchlauf einer Tabelle oder eines Index der Datei (`SCAN x`, auch `USING COVERING INDEX`).
    fn full_scan(&self, detail: &str) -> bool {
        !detail.contains("VIRTUAL TABLE")
            && !detail.contains("CONSTANT ROW")
            && scanned(detail).is_some_and(|name| self.is_table(name))
    }
}

/// Der erste vollständige Durchlauf, der je Zeile einer äußeren Menge wiederholt wird: unterhalb einer korrelierten
/// Unterabfrage, oder als innere Schleife eines Joins hinter einem vollständigen Durchlauf derselben Ebene.
fn repeated_full_scan(plan: &[(i64, i64, String)], tables: &FileTables) -> Option<String> {
    let parent_of = |id: i64| plan.iter().find(|(i, _, _)| *i == id).map(|(_, p, _)| *p);
    let under_correlated = |id: i64| -> bool {
        let mut id = id;
        while let Some(parent) = parent_of(id) {
            if parent == 0 {
                return false;
            }
            // Ein unkorrelierter `WITH … AS MATERIALIZED` wird einmal je Abfrage gefüllt (SQLite: `Once`), auch unterhalb
            // einer korrelierten Unterabfrage; je Zeile folgt nur die Suche im Ergebnis. Für die PSI-Fehlerspalte zeigt
            // `psi_error_column_*` das zusätzlich an der Zahl der Durchlaufschritte.
            if plan
                .iter()
                .any(|(i, _, d)| *i == parent && d.starts_with("MATERIALIZE "))
            {
                return false;
            }
            if plan
                .iter()
                .any(|(i, _, d)| *i == parent && d.starts_with("CORRELATED"))
            {
                return true;
            }
            id = parent;
        }
        false
    };
    plan.iter().enumerate().find_map(|(at, (id, parent, d))| {
        if !tables.full_scan(d) {
            return None;
        }
        let nested_loop = plan[..at]
            .iter()
            .any(|(_, p, earlier)| p == parent && tables.full_scan(earlier));
        (under_correlated(*id) || nested_loop).then(|| d.clone())
    })
}

fn render(plan: &[(i64, i64, String)]) -> String {
    plan.iter()
        .map(|(id, parent, d)| format!("{id}<{parent} {d}"))
        .collect::<Vec<_>>()
        .join(" ; ")
}

/// Alle Zählabfragen der Registry: je Tab die Summen über alle Filter und je Filter die Summe allein, jeweils mit dem
/// Gegenstück je URL (UI-145 inkrementell). Der Filterzustand spielt keine Rolle: auch Filter, die erst nach einer
/// Analyse zählen, werden geprüft.
fn count_queries(registry: &[TabDef], cfg: &CrawlConfig) -> Vec<(String, SumQuery)> {
    let mut out = Vec::new();
    for tab in registry {
        let mut predicates = Vec::new();
        let mut population = None;
        let mut params = Vec::new();
        for filter in &tab.filters {
            let built = build(registry, &ViewQuery::new(tab.id, filter.id), cfg)
                .unwrap_or_else(|e| panic!("{}:{}: {e:?}", tab.id, filter.id));
            population.get_or_insert_with(|| built.plan.population_sql.clone());
            if params.is_empty() {
                params = built.plan.params.clone();
            }
            out.push((
                format!("{}:{}", tab.id, filter.id),
                sum_query(
                    &built.plan.population_sql,
                    std::slice::from_ref(&built.plan.filter_sql),
                    built.plan.params.clone(),
                ),
            ));
            predicates.push(built.plan.filter_sql);
        }
        if let Some(population) = population {
            out.push((
                format!("{} (alle Filter)", tab.id),
                sum_query(&population, &predicates, params),
            ));
        }
    }
    out
}

// spec: UI-145
// spec: UI-018
#[test]
fn no_count_query_of_any_tab_or_filter_scans_a_table_per_row_without_the_link_index() {
    let mut checked = 0;
    for parity in [true, false] {
        let cfg = config(parity);
        let (_dir, file) = fixture(&cfg);
        without_link_index(&file);
        let registry = tabs::configured_for_file(&cfg, &file);
        assert!(registry.iter().any(|t| t.id == tabs::ai_decisions::ID));
        let mut failures = Vec::new();
        for (name, query) in count_queries(&registry, &cfg) {
            for (kind, sql) in [("Summe", &query.sql), ("je URL", &query.members)] {
                let plan = explain(file.conn(), sql, &query.params);
                let tables = FileTables::new(file.conn(), sql);
                if let Some(scan) = repeated_full_scan(&plan, &tables) {
                    failures.push(format!("{name} [{kind}]: {scan} | {}", render(&plan)));
                }
                checked += 1;
            }
        }
        assert!(
            failures.is_empty(),
            "Tabellendurchlauf je Zeile ohne links_target (parity_filters = {parity}):\n{}",
            failures.join("\n")
        );
    }
    assert!(checked > 400, "alle Filter aller Tabs geprüft: {checked}");
}

// spec: UI-145
#[test]
fn the_plan_check_catches_the_old_ai_decisions_population() {
    // Gegenprobe: Die Grundmenge vor dem Nachtrag läuft ohne `links_target` je URL über `links`.
    let cfg = config(true);
    let (_dir, file) = fixture(&cfg);
    without_link_index(&file);
    let old_sql = format!("SELECT COUNT(*) FROM urls u WHERE {OLD_AI_DECISIONS_POPULATION}");
    let old = explain(file.conn(), &old_sql, &[]);
    assert_eq!(
        repeated_full_scan(&old, &FileTables::new(file.conn(), &old_sql)).as_deref(),
        Some("SCAN l"),
        "{}",
        render(&old)
    );
    let new_sql = format!(
        "SELECT COUNT(*) FROM urls u WHERE {}",
        tabs::ai_decisions::POPULATION_WITHOUT_LINK_INDEX
    );
    let new = explain(file.conn(), &new_sql, &[]);
    assert_eq!(
        repeated_full_scan(&new, &FileTables::new(file.conn(), &new_sql)),
        None,
        "{}",
        render(&new)
    );
    // Höchstens ein Durchlauf über `links` je Abfrage: die unkorrelierte Gruppierung.
    let links_scans = new
        .iter()
        .filter(|(_, _, d)| d.starts_with("SCAN l"))
        .count();
    assert_eq!(links_scans, 1, "{}", render(&new));
    assert!(
        new.iter()
            .any(|(_, _, d)| d.starts_with("LIST SUBQUERY") && !d.starts_with("CORRELATED")),
        "{}",
        render(&new)
    );
}

fn counts_of(file: &CrawlFile, cfg: &CrawlConfig) -> Vec<(String, String, Option<u64>)> {
    super::super::filter_counts(file, cfg)
        .unwrap()
        .into_iter()
        .map(|c| (c.tab, c.filter, c.count))
        .collect()
}

fn ids(conn: &rusqlite::Connection, population: &str) -> BTreeSet<String> {
    let mut stmt = conn
        .prepare(&format!("SELECT u.address FROM urls u WHERE {population}"))
        .unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn ai_decisions_rows(file: &CrawlFile, cfg: &CrawlConfig) -> BTreeSet<String> {
    let mut q = ViewQuery::new(tabs::ai_decisions::ID, "All");
    q.limit = 500;
    let page = super::super::query_view(file, cfg, &q).unwrap();
    let address = page.columns.iter().position(|c| c == "Address").unwrap();
    page.rows
        .iter()
        .map(|r| match &r[address] {
            Value::Text(s) => s.clone(),
            other => panic!("Adresse: {other:?}"),
        })
        .collect()
}

// spec: UI-145
// spec: AI-039
#[test]
fn counts_of_all_tabs_and_filters_are_the_same_with_and_without_the_link_index() {
    for parity in [true, false] {
        let cfg = config(parity);
        let (_dir, file) = fixture(&cfg);
        assert!(os_store::link_index::present(file.conn()).unwrap());
        let with_index = counts_of(&file, &cfg);
        let rows_with_index = ai_decisions_rows(&file, &cfg);
        assert!(
            with_index.iter().filter(|(_, _, n)| n.is_some()).count() > 100,
            "Zahlen vieler Filter: {with_index:?}"
        );
        // „AI Decisions“: dieselben URLs wie die Grundmenge vor dem Nachtrag.
        let old = ids(file.conn(), OLD_AI_DECISIONS_POPULATION);
        let mut expected: BTreeSet<String> = EXPECTED_AI_DECISIONS
            .iter()
            .map(|s| s.to_string())
            .collect();
        expected.insert(EXPECTED_ORPHAN.into());
        assert_eq!(old, expected, "Grundmenge vor dem Nachtrag");
        assert_eq!(
            ids(file.conn(), tabs::ai_decisions::population(file.conn())),
            old
        );
        for form in [
            tabs::ai_decisions::POPULATION_WITH_LINK_INDEX,
            tabs::ai_decisions::POPULATION_WITHOUT_LINK_INDEX,
        ] {
            assert_eq!(ids(file.conn(), form), old, "{form}");
        }
        assert_eq!(rows_with_index, old);
        let all = |counts: &[(String, String, Option<u64>)]| {
            counts
                .iter()
                .find(|(t, f, _)| t == tabs::ai_decisions::ID && f == "All")
                .and_then(|(_, _, n)| *n)
        };
        assert_eq!(all(&with_index), Some(old.len() as u64));

        without_link_index(&file);
        assert_eq!(
            counts_of(&file, &cfg),
            with_index,
            "parity_filters = {parity}"
        );
        for form in [
            tabs::ai_decisions::POPULATION_WITH_LINK_INDEX,
            tabs::ai_decisions::POPULATION_WITHOUT_LINK_INDEX,
        ] {
            assert_eq!(ids(file.conn(), form), old, "{form}");
        }
        assert_eq!(ids(file.conn(), OLD_AI_DECISIONS_POPULATION), old);
        assert_eq!(ai_decisions_rows(&file, &cfg), old);
    }
}

/// Die übrigen Prädikate, die der Plan-Test ohne `links_target` fand (korreliertes `EXISTS` über Tabellen ohne Index
/// auf der Vergleichsspalte), vorher (Wortlaut auf main `533e280f`) und nachher.
const REWRITTEN: [(&str, &str); 6] = [
    (
        "u.robots_blocked = 1 AND NOT EXISTS (SELECT 1 FROM render_blocked b WHERE b.url=u.url AND b.reason IN ('robots','error'))",
        "u.robots_blocked = 1 AND u.url NOT IN (SELECT b.url FROM render_blocked b WHERE b.reason IN ('robots','error'))",
    ),
    (
        "u.in_tables = 1 AND u.is_internal = 1 AND NOT EXISTS (SELECT 1 FROM sitemaps sm WHERE sm.url_id = u.id AND sm.kind IN ('urlset', 'index'))",
        "u.in_tables = 1 AND u.is_internal = 1 AND u.id NOT IN (SELECT sm.url_id FROM sitemaps sm WHERE sm.url_id IS NOT NULL AND sm.kind IN ('urlset', 'index'))",
    ),
    (
        "EXISTS (SELECT 1 FROM sitemaps s WHERE s.url_id = u.id AND s.kind IN ('urlset', 'index'))",
        "u.id IN (SELECT s.url_id FROM sitemaps s WHERE s.url_id IS NOT NULL AND s.kind IN ('urlset', 'index'))",
    ),
    (
        "EXISTS (SELECT 1 FROM sitemaps s WHERE s.url_id = u.id AND s.kind IN ('urlset', 'index') AND s.entries > 50000)",
        "u.id IN (SELECT s.url_id FROM sitemaps s WHERE s.url_id IS NOT NULL AND s.kind IN ('urlset', 'index') AND s.entries > 50000)",
    ),
    (
        "EXISTS (SELECT 1 FROM sitemaps s WHERE s.url_id = u.id AND s.kind IN ('urlset', 'index') AND s.size_bytes > 52428800)",
        "u.id IN (SELECT s.url_id FROM sitemaps s WHERE s.url_id IS NOT NULL AND s.kind IN ('urlset', 'index') AND s.size_bytes > 52428800)",
    ),
    (
        "EXISTS (SELECT 1 FROM api_errors e WHERE e.source = 'psi' AND e.url = u.url)",
        "u.url IN (SELECT e.url FROM api_errors e WHERE e.source = 'psi' AND e.url IS NOT NULL)",
    ),
];

// spec: UI-145
#[test]
fn the_rewritten_predicates_select_the_same_urls_as_before_also_negated() {
    let cfg = config(true);
    let (_dir, file) = fixture(&cfg);
    without_link_index(&file);
    for (old, new) in REWRITTEN {
        for (a, b) in [
            (old.to_string(), new.to_string()),
            (format!("NOT ({old})"), format!("NOT ({new})")),
        ] {
            let before = ids(file.conn(), &a);
            assert!(!before.is_empty(), "die Fixture trifft {a}");
            assert_eq!(ids(file.conn(), &b), before, "{b}");
        }
    }
    // Die Tabs tragen die neue Form.
    let registry = tabs::configured_for_file(&cfg, &file);
    let sql: String = registry
        .iter()
        .flat_map(|t| {
            std::iter::once(t.population.to_string())
                .chain(t.hidden_population.map(str::to_string))
                .chain(t.filters.iter().map(|f| f.predicate.to_string()))
        })
        .collect::<Vec<_>>()
        .join("\n");
    for (old, new) in REWRITTEN {
        assert!(!sql.contains(old), "{old}");
        let mobile = new.replace("e.source = 'psi'", "e.source='psi'");
        assert!(sql.contains(new) || sql.contains(&mobile), "{new}");
    }
}

/// Name des durchlaufenen Objekts ist `links` (Alias `l`), als Tabelle oder über einen Index.
fn scans_links(detail: &str) -> bool {
    scanned(detail) == Some("l")
}

// spec: UI-145
// spec: AI-039
#[test]
fn ai_decisions_searches_per_url_with_the_link_index_and_passes_links_at_most_once_without() {
    let cfg = config(true);
    let mut urls = Vec::new();
    for with_index in [true, false] {
        let (_dir, file) = fixture(&cfg);
        if !with_index {
            without_link_index(&file);
        }
        let registry = tabs::configured_for_file(&cfg, &file);
        let tab = registry
            .iter()
            .find(|t| t.id == tabs::ai_decisions::ID)
            .unwrap();
        assert_eq!(
            tab.population,
            if with_index {
                tabs::ai_decisions::POPULATION_WITH_LINK_INDEX
            } else {
                tabs::ai_decisions::POPULATION_WITHOUT_LINK_INDEX
            },
            "Form nach links_target der Datei (mit Index: {with_index})"
        );
        let mut checked = 0;
        for filter in &tab.filters {
            let built = build(&registry, &ViewQuery::new(tab.id, filter.id), &cfg).unwrap();
            let counted = sum_query(
                &built.plan.population_sql,
                std::slice::from_ref(&built.plan.filter_sql),
                built.plan.params.clone(),
            );
            let where_view = super::super::build::where_sql(&built.plan);
            let queries = [
                ("Zählung", counted.sql.clone()),
                ("Zählung je URL", counted.members.clone()),
                (
                    "Tabelle: Summe",
                    format!("SELECT COUNT(*) FROM {URLS_FROM} WHERE {where_view}"),
                ),
                (
                    "Tabelle: Seite",
                    format!(
                        "SELECT u.id FROM {URLS_FROM} WHERE {where_view} {} LIMIT 501 OFFSET 0",
                        built.plan.order_by
                    ),
                ),
            ];
            for (kind, sql) in queries {
                let plan = explain(file.conn(), &sql, &built.plan.params);
                let text = render(&plan);
                let passes = plan.iter().filter(|(_, _, d)| scans_links(d)).count();
                if with_index {
                    assert_eq!(
                        passes, 0,
                        "{}:{} [{kind}] mit Index: {text}",
                        tab.id, filter.id
                    );
                    assert!(
                        plan.iter().any(|(_, _, d)| d.starts_with("SEARCH l")
                            && d.contains("INDEX links_target")),
                        "{}:{} [{kind}] Suche je URL über links_target: {text}",
                        tab.id,
                        filter.id
                    );
                } else {
                    assert!(
                        passes <= 1,
                        "{}:{} [{kind}] ohne Index: {text}",
                        tab.id,
                        filter.id
                    );
                    let tables = FileTables::new(file.conn(), &sql);
                    assert_eq!(
                        repeated_full_scan(&plan, &tables),
                        None,
                        "{}:{} [{kind}] ohne Index: {text}",
                        tab.id,
                        filter.id
                    );
                }
                checked += 1;
            }
        }
        assert!(checked >= 4 * 10, "alle Filter des Tabs: {checked}");
        urls.push(ai_decisions_rows(&file, &cfg));
    }
    assert_eq!(urls[0], urls[1], "dieselben URLs mit und ohne links_target");
    let mut expected: BTreeSet<String> = EXPECTED_AI_DECISIONS
        .iter()
        .map(|s| s.to_string())
        .collect();
    expected.insert(EXPECTED_ORPHAN.into());
    assert_eq!(urls[0], expected);
}

// spec: UI-145
// spec: UI-018
#[test]
fn no_table_view_of_any_tab_or_filter_scans_a_table_per_row_without_the_link_index() {
    let mut checked = 0;
    for parity in [true, false] {
        let cfg = config(parity);
        let (_dir, file) = fixture(&cfg);
        without_link_index(&file);
        let registry = tabs::configured_for_file(&cfg, &file);
        let mut failures = Vec::new();
        for tab in &registry {
            for filter in &tab.filters {
                let mut q = ViewQuery::new(tab.id, filter.id);
                q.columns = crate::views::ColumnSelection::All;
                let built = build(&registry, &q, &cfg)
                    .unwrap_or_else(|e| panic!("{}:{}: {e:?}", tab.id, filter.id));
                for (kind, sql) in super::super::exec::view_sqls(file.conn(), &built).unwrap() {
                    let plan = explain(file.conn(), &sql, &built.plan.params);
                    let tables = FileTables::new(file.conn(), &sql);
                    if let Some(scan) = repeated_full_scan(&plan, &tables) {
                        failures.push(format!(
                            "{}:{} [{kind}]: {scan} | {}",
                            tab.id,
                            filter.id,
                            render(&plan)
                        ));
                    }
                    checked += 1;
                }
            }
        }
        assert!(
            failures.is_empty(),
            "Tabellen-View durchläuft ohne links_target eine Tabelle je Zeile (parity_filters = {parity}):\n{}",
            failures.join("\n")
        );
    }
    assert!(
        checked > 800,
        "Summe und Seite aller Filter aller Tabs geprüft: {checked}"
    );
}

/// Spalte „PSI Error“ der Tabs PageSpeed und Mobile vor dieser Änderung (Wortlaut aus `tabs/pagespeed.rs` und
/// `tabs/mobile.rs` auf main `533e280f`): je Zeile ein korrelierter Lauf über `api_errors`.
const OLD_PSI_ERROR: [(&str, &str); 2] = [
    (
        "PageSpeed",
        "CASE WHEN EXISTS (SELECT 1 FROM api_errors e WHERE e.source = 'psi' AND e.url = u.url) THEN \
         (SELECT CASE WHEN e.message LIKE 'Quota exceeded%' AND e.message NOT LIKE 'Quota exceeded:%' \
         THEN 'Quota exceeded: Tageskontingent erschöpft' ELSE TRIM(COALESCE(e.code, '') || ' ' || e.message) END \
         FROM api_errors e WHERE e.source = 'psi' AND e.url = u.url ORDER BY e.id DESC LIMIT 1) \
         ELSE (SELECT a.v_text FROM api_values a WHERE a.url_id = u.id AND a.source = 'psi' AND a.metric = 'PSI Error' \
         AND a.level = 'url') END",
    ),
    (
        "Mobile",
        "CASE WHEN EXISTS (SELECT 1 FROM api_errors e WHERE e.source='psi' AND e.url=u.url) THEN \
         (SELECT TRIM(COALESCE(e.code,'') || ' ' || e.message) FROM api_errors e WHERE e.source='psi' AND e.url=u.url \
         ORDER BY e.id DESC LIMIT 1) \
         ELSE (SELECT a.v_text FROM api_values a WHERE a.url_id=u.id AND a.source='psi' AND a.metric='PSI Error' \
         AND a.level='url') END",
    ),
];

/// PSI-Fehler: mehrere je URL (der jüngste gewinnt, auch vor jüngeren Fehlern anderer Quellen), erschöpftes
/// Kontingent, leerer Code, nur fremde Fehler, ein gespeicherter Fehler ohne Eintrag in `api_errors`; dazu 100 URLs
/// mit je drei PSI-Fehlern für die Zahl der Durchlaufschritte.
const PSI_ERRORS: &str = "
INSERT INTO api_errors(id,source,url,code,message,at) VALUES
(10,'psi','https://site.test/','500','Alt','2026-12-11T09:00:00Z'),
(11,'majestic','https://site.test/','401','Fremd','2026-12-11T09:00:01Z'),
(12,'psi','https://site.test/','429','Quota exceeded for quota metric','2026-12-11T09:00:02Z'),
(13,'majestic','https://site.test/','402','Fremd neuer','2026-12-11T09:00:03Z'),
(14,'psi','https://site.test/blog/a','503','Neuer Fehler','2026-12-11T09:00:04Z'),
(15,'psi','https://site.test/old','','Ohne Code','2026-12-11T09:00:05Z'),
(16,'majestic','https://site.test/missing','500','Nur fremd','2026-12-11T09:00:06Z');
INSERT INTO api_values(url_id,source,metric,level,v_text,fetched_at)
SELECT id,'psi','PSI Error','url','Gespeichert','2026-12-11T09:00:07Z' FROM urls WHERE url='https://site.test/noindex';
WITH RECURSIVE n(i) AS (SELECT 100 UNION ALL SELECT i + 1 FROM n WHERE i < 199)
INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,url_length,content_class,status_code,status)
SELECT i,'https://site.test/psi/' || i,'https://site.test/psi/' || i,'https://site.test',1,1,'done','link',1,30,'HTML',200,'OK' FROM n;
WITH RECURSIVE n(i) AS (SELECT 100 UNION ALL SELECT i + 1 FROM n WHERE i < 399)
INSERT INTO api_errors(id,source,url,code,message,at)
SELECT i,'psi','https://site.test/psi/' || (100 + i % 100),'500','Fehler ' || i,'2026-12-11T10:00:00Z' FROM n;
";

fn psi_column(registry: &[TabDef], tab: &str) -> &'static str {
    let tab = registry.iter().find(|t| t.id == tab).unwrap();
    let column = tab
        .columns
        .iter()
        .find(|c| c.key == "PSI Error")
        .unwrap_or_else(|| panic!("{}: Spalte PSI Error", tab.id));
    match column.sql {
        crate::defs::ColumnSql::Expr(e) => e,
        _ => panic!("PSI Error ist ein Ausdruck"),
    }
}

/// Werte je URL, Reihenfolge nach der Spalte und Durchlaufschritte eines Spaltenausdrucks.
type PsiValues = (Vec<(i64, Option<String>)>, Vec<i64>, u64);

fn psi_values(conn: &rusqlite::Connection, expr: &str) -> PsiValues {
    let mut stmt = conn
        .prepare(&format!("SELECT u.id, ({expr}) FROM urls u ORDER BY u.id"))
        .unwrap();
    let values = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let steps = stmt.get_status(rusqlite::StatementStatus::FullscanStep) as u64;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT u.id FROM urls u ORDER BY ({expr}) DESC, u.id"
        ))
        .unwrap();
    let order = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    (values, order, steps)
}

// spec: UI-145
// spec: INTEG-143
#[test]
fn psi_error_column_shows_the_latest_psi_error_as_before_without_a_pass_over_api_errors_per_row() {
    let cfg = config(true);
    let (_dir, file) = fixture(&cfg);
    without_link_index(&file);
    file.conn().execute_batch(PSI_ERRORS).unwrap();
    let registry = tabs::configured_for_file(&cfg, &file);
    let id = |url: &str| -> i64 {
        file.conn()
            .query_row("SELECT id FROM urls WHERE url = ?1", [url], |r| r.get(0))
            .unwrap()
    };
    let value = |values: &[(i64, Option<String>)], url: &str| {
        let id = id(url);
        values.iter().find(|(i, _)| *i == id).unwrap().1.clone()
    };
    for (tab, old) in OLD_PSI_ERROR {
        let new = psi_column(&registry, tab);
        let (old_values, old_order, old_steps) = psi_values(file.conn(), old);
        let (new_values, new_order, new_steps) = psi_values(file.conn(), new);
        assert_eq!(new_values, old_values, "{tab}: Werte je URL");
        assert_eq!(new_order, old_order, "{tab}: Sortierung über die Spalte");
        let root = value(&new_values, "https://site.test/");
        if tab == "PageSpeed" {
            assert_eq!(
                root.as_deref(),
                Some("Quota exceeded: Tageskontingent erschöpft")
            );
        } else {
            assert_eq!(root.as_deref(), Some("429 Quota exceeded for quota metric"));
        }
        assert_eq!(
            value(&new_values, "https://site.test/blog/a").as_deref(),
            Some("503 Neuer Fehler")
        );
        assert_eq!(
            value(&new_values, "https://site.test/old").as_deref(),
            Some("Ohne Code")
        );
        assert_eq!(value(&new_values, "https://site.test/missing"), None);
        assert_eq!(
            value(&new_values, "https://site.test/noindex").as_deref(),
            Some("Gespeichert")
        );
        assert_eq!(
            value(&new_values, "https://site.test/psi/150").as_deref(),
            Some("500 Fehler 350")
        );

        // Plan: früher je Zeile ein Lauf über `api_errors`, jetzt nicht mehr.
        let sql = format!("SELECT u.id, ({new}) FROM urls u");
        let tables = FileTables::new(file.conn(), &sql);
        let plan = explain(file.conn(), &sql, &[]);
        assert_eq!(
            repeated_full_scan(&plan, &tables),
            None,
            "{tab}: {}",
            render(&plan)
        );
        let sql_old = format!("SELECT u.id, ({old}) FROM urls u");
        let plan_old = explain(file.conn(), &sql_old, &[]);
        assert_eq!(
            repeated_full_scan(&plan_old, &FileTables::new(file.conn(), &sql_old)).as_deref(),
            Some("SCAN e"),
            "{tab} vorher: {}",
            render(&plan_old)
        );

        // Ausführung: eine feste Zahl von Durchläufen (Menge der Fehler-URLs, jüngster Fehler je URL, Suche im
        // Ergebnis), nicht je Zeile.
        let (urls, errors): (u64, u64) = file
            .conn()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM urls), (SELECT COUNT(*) FROM api_errors)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert!(
            new_steps <= urls + 3 * errors,
            "{tab}: {new_steps} Schritte bei {urls} URLs und {errors} Fehlern"
        );
        assert!(
            old_steps > 10 * new_steps,
            "{tab}: vorher {old_steps}, jetzt {new_steps}"
        );
    }
}

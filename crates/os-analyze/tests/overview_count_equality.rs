//! 05 UI-145: Die beschleunigten Prädikate der Tabs „Links“ und „URL“ wählen dieselben URLs wie zuvor, mit und ohne
//! `links_target`. Vergleichsmaß für „Links“ ist der Wortlaut der Prädikate vor der Änderung (main `fc0301b53`).
#[path = "tab_links_support.rs"]
mod support;
use os_analyze::views::{filter_counts, query_view, ViewQuery};
use os_model::CrawlConfig;
use os_store::{queries::anchors::phrase, CrawlFile};
use support::{file, nodes, sql};

const POPULATION: &str = "u.is_internal = 1 AND u.in_tables = 1 AND u.content_class = 'HTML' AND u.status_code BETWEEN 200 AND 299";
/// Filter, Prädikat vor der Änderung.
const OLD: [(&str, &str); 4] = [
    ("Non-Descriptive Anchor Text In Internal Outlinks", "EXISTS (SELECT 1 FROM links l JOIN urls t ON t.id = l.target_id, json_each(:anchor_phrases) p WHERE l.source_id = u.id AND l.link_type = 'Hyperlink' AND l.crawlable = 1 AND t.is_internal = 1 AND (CASE WHEN COALESCE(l.anchor, '') COLLATE OLD_ANCHOR = '' THEN COALESCE(l.alt_text, '') ELSE l.anchor END) COLLATE OLD_ANCHOR_PHRASE = p.value AND p.value COLLATE OLD_ANCHOR_PHRASE <> '')"),
    ("Pages With High External Outlinks", "u.id IN (SELECT l.source_id FROM links l JOIN urls t ON t.id = l.target_id WHERE l.link_type = 'Hyperlink' AND l.crawlable = 1 AND l.follow = 1 AND t.is_internal = 0 GROUP BY l.source_id HAVING COUNT(*) >= :external)"),
    ("Pages With High Internal Outlinks", "u.id IN (SELECT l.source_id FROM links l JOIN urls t ON t.id = l.target_id WHERE l.link_type = 'Hyperlink' AND l.crawlable = 1 AND l.follow = 1 AND t.is_internal = 1 AND l.source_id <> l.target_id GROUP BY l.source_id HAVING COUNT(*) >= :internal)"),
    ("Outlinks To Localhost", "EXISTS (SELECT 1 FROM links l JOIN urls t ON t.id = l.target_id WHERE l.source_id = u.id AND os_is_loopback(t.address) AND NOT (os_is_loopback((SELECT value FROM crawl_meta WHERE key = 'start_url')) AND os_authority(t.address) = os_authority((SELECT value FROM crawl_meta WHERE key = 'start_url'))))"),
];

fn old_ids(file: &CrawlFile, cfg: &CrawlConfig, predicate: &str) -> Vec<i64> {
    let mut stmt = file
        .conn()
        .prepare(&format!(
            "SELECT u.id FROM urls u WHERE {POPULATION} AND ({predicate}) ORDER BY u.id"
        ))
        .unwrap();
    let phrases = serde_json::to_string(&cfg.links.non_descriptive_anchors).unwrap();
    for (name, value) in [
        (":anchor_phrases", &phrases as &dyn rusqlite::ToSql),
        (":external", &cfg.links.high_external_outlinks),
        (":internal", &cfg.links.high_internal_outlinks),
    ] {
        if let Some(at) = stmt.parameter_index(name).unwrap() {
            stmt.raw_bind_parameter(at, value).unwrap();
        }
    }
    let mut rows = stmt.raw_query();
    let mut ids = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        ids.push(row.get(0).unwrap());
    }
    ids
}

fn new_ids(file: &CrawlFile, cfg: &CrawlConfig, filter: &str) -> Vec<i64> {
    let mut query = ViewQuery::new("Links", filter);
    query.limit = 500;
    let page = query_view(file, cfg, &query).unwrap();
    let mut ids: Vec<i64> = page.row_keys.iter().map(|id| id.0).collect();
    ids.sort_unstable();
    ids
}

/// 200 Seiten mit 0 bis 8 Links; Anker, Alt-Texte, Linkarten, Ziele (auch keines) und Schalter gemischt.
fn mixed(file: &CrawlFile) {
    const TEXTS: [Option<&str>; 16] = [
        None,
        Some(""),
        Some(" \u{2003}\n"),
        Some("click here"),
        Some("  Click\u{a0}HERE … "),
        Some("clickhere"),
        Some("click here now"),
        Some("!!!"),
        Some("MEHR »"),
        Some("Änderung!"),
        Some("ÄNDERUNG"),
        Some("Über uns"),
        Some("hier."),
        Some("hier . "),
        Some("Produkt 1"),
        Some("日本 語"),
    ];
    const TARGETS: [&str; 16] = [
        "http://localhost/",
        "http://LOCALHOST:8080/x",
        "http://a.localhost/",
        "http://localhost.example/",
        "http://user@127.0.0.1:81/",
        "http://127.9.9.9/x?y=@z",
        "http://127.example/",
        "http://[::1]:80/",
        "http://[2001:db8::1]/",
        "http://0.0.0.0/",
        "http://10.0.0.1/",
        "https://ext.example/",
        "https://ext.example/localhost",
        "https://xlocalhost/",
        "mailto:info@localhost",
        "//localhost/",
    ];
    nodes(file, 200);
    sql(
        file,
        "UPDATE urls SET status_code = 404 WHERE id % 23 = 0;
         UPDATE urls SET content_class = 'CSS' WHERE id % 29 = 0;",
    );
    for (i, url) in TARGETS.iter().enumerate() {
        file.conn().execute("INSERT INTO urls (id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,content_class,status_code) VALUES (?1,?2,?2,'x',?3,'done','link',0,1,'HTML',200)", rusqlite::params![201 + i, url, i % 5 == 0]).unwrap();
    }
    // Kleiner fester Zufallsgenerator (LCG).
    let mut state = 145_u64;
    let mut next = |n: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) % n
    };
    let mut id = 0;
    for source in 1..=200_i64 {
        for position in 0..next(9) {
            id += 1;
            let target = match next(8) {
                0 => None,
                1 => Some(source),
                2 => Some(201 + next(16) as i64),
                _ => Some(1 + next(200) as i64),
            };
            file.conn().execute(
                "INSERT INTO links(id,source_id,target_id,target_raw,link_type,position,anchor,alt_text,follow,path_type,link_origin,crawlable) VALUES(?1,?2,?3,'x',?4,?5,?6,?7,?8,'Absolute','HTML',?9)",
                rusqlite::params![
                    id,
                    source,
                    target,
                    if next(5) == 0 { "Canonical" } else { "Hyperlink" },
                    position as i64,
                    TEXTS[next(16) as usize],
                    TEXTS[next(16) as usize],
                    next(5) != 0,
                    next(6) != 0,
                ],
            ).unwrap();
        }
    }
}

// spec: UI-145
// spec: TECH-136
// spec: TECH-137
// spec: TECH-138
// spec: TECH-141
#[test]
fn link_filters_select_the_same_urls_as_before_with_and_without_the_link_index() {
    let (_dir, file) = file();
    mixed(&file);
    // Kollationen im Wortlaut vor der Änderung.
    let normalize = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    file.conn()
        .create_collation("OLD_ANCHOR", move |a, b| normalize(a).cmp(&normalize(b)))
        .unwrap();
    file.conn()
        .create_collation("OLD_ANCHOR_PHRASE", |a, b| phrase(a).cmp(&phrase(b)))
        .unwrap();
    let standard = CrawlConfig::default();
    let mut low = CrawlConfig::default();
    low.links.high_external_outlinks = 1;
    low.links.high_internal_outlinks = 3;
    low.links.non_descriptive_anchors =
        vec!["änderung".into(), " ".into(), "?!".into(), "日本 語".into()];
    let mut none = low.clone();
    none.links.high_external_outlinks = 0;
    none.links.high_internal_outlinks = 0;
    none.links.non_descriptive_anchors.clear();
    let mut hits = [0; OLD.len()];
    for index in [true, false] {
        if !index {
            os_store::link_index::drop_index(file.conn()).unwrap();
        }
        for start in [
            "https://site.test/1",
            "http://127.9.9.9/",
            "http://localhost/",
        ] {
            file.set_meta("start_url", start).unwrap();
            for cfg in [&standard, &low, &none] {
                let counts = filter_counts(&file, cfg).unwrap();
                for (at, (filter, predicate)) in OLD.iter().enumerate() {
                    let expected = old_ids(&file, cfg, predicate);
                    assert_eq!(new_ids(&file, cfg, filter), expected, "{filter}, {start}");
                    let count = counts
                        .iter()
                        .find(|c| c.tab == "Links" && c.filter == *filter)
                        .and_then(|c| c.count);
                    assert_eq!(count, Some(expected.len() as u64), "{filter}, {start}");
                    hits[at] += expected.len();
                }
            }
        }
    }
    assert!(hits.iter().all(|n| *n > 0), "jeder Filter trifft: {hits:?}");
}

/// Dekodiert gültige Prozent-Bytes genau einmal.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .filter(|h| bytes[at] == b'%' && h.iter().all(u8::is_ascii_hexdigit));
        if let Some(hex) = hex {
            out.push(u8::from_str_radix(std::str::from_utf8(hex).unwrap(), 16).unwrap());
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

/// Filter „Internal Search“ ohne Vorauswahl und ohne SQL: ganze Segmente bzw. Parameter mit Wert.
fn is_search(path: &str, cfg: &CrawlConfig) -> bool {
    let hit = |list: &[String], text: &str| list.iter().any(|c| c.eq_ignore_ascii_case(text));
    let path = path.split('#').next().unwrap();
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    path.split('/')
        .any(|s| !s.is_empty() && hit(&cfg.url.internal_search_segments, &decode(s)))
        || query.split('&').any(|part| {
            part.split_once('=').is_some_and(|(name, value)| {
                !value.is_empty()
                    && hit(
                        &cfg.url.internal_search_params,
                        &decode(&name.replace('+', " ")),
                    )
            })
        })
}

// spec: UI-145
// spec: ONPAGE-077
#[test]
fn internal_search_prefilter_keeps_every_segment_and_parameter() {
    const PARTS: [&str; 24] = [
        "/",
        "search",
        "SEARCH",
        "/search/",
        "/research/",
        "/s%65arch",
        "%53earch/",
        "%2573earch",
        "/suche",
        "?",
        "q=1",
        "&q=",
        "&Q=x",
        "&s%20t=1",
        "s+t=2",
        "&",
        "=",
        "#",
        "#/search/",
        "?q=2",
        "/gr%C3%BC%C3%9Fe/",
        "/grüße",
        "%zz",
        "/a/b",
    ];
    let (_dir, file) = file();
    let mut state = 77_u64;
    let mut paths = std::collections::BTreeSet::new();
    while paths.len() < 450 {
        let mut path = String::from("/");
        for _ in 0..5 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            path.push_str(PARTS[((state >> 33) % 24) as usize]);
        }
        paths.insert(path);
    }
    let paths: Vec<String> = paths.into_iter().collect();
    for (id, path) in paths.iter().enumerate() {
        file.conn().execute("INSERT INTO urls (id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,content_class,status_code) VALUES (?1,?2,?2,'https://site.test',1,'done','link',0,1,'HTML',200)", rusqlite::params![id as i64 + 1, format!("https://site.test{path}")]).unwrap();
    }
    let mut custom = CrawlConfig::default();
    custom.url.internal_search_segments = vec!["Grüße".into(), "%73earch".into(), "".into()];
    custom.url.internal_search_params = vec!["s t".into()];
    for cfg in [CrawlConfig::default(), custom] {
        let expected: Vec<i64> = (1..)
            .zip(&paths)
            .filter(|(_, path)| is_search(path, &cfg))
            .map(|(id, _)| id)
            .collect();
        assert!(!expected.is_empty() && expected.len() < paths.len());
        let mut query = ViewQuery::new("URL", "Internal Search");
        query.limit = 500;
        let page = query_view(&file, &cfg, &query).unwrap();
        let mut actual: Vec<i64> = page.row_keys.iter().map(|id| id.0).collect();
        actual.sort_unstable();
        assert_eq!(actual, expected);
    }
}

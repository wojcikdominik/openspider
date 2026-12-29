//! Tab „AI“ (04 INTEG-174): Zeilen, Spalten und Filter der eigenen Prompts, dieselben Spalten in „Internal“.
use os_analyze::tabs;
use os_analyze::views::{filter_counts, query_view, ColumnSelection, ViewQuery};
use os_model::{CrawlConfig, IdSource, SeededIds, Timestamp, Value};
use os_store::ai::prompt_results::{commit, version_of, PromptCommit, PromptResult};
use os_store::CrawlFile;
use serde_json::{json, Value as Json};

const PAGES: [(i64, &str, &str, i64); 8] = [
    (1, "/", "HTML", 200),
    (2, "/a", "HTML", 200),
    (3, "/b", "HTML", 200),
    (4, "/c", "HTML", 200),
    (5, "/d", "HTML", 200),
    (6, "/weg", "HTML", 404),
    (7, "/bild.png", "Images", 200),
    (8, "/e", "HTML", 200),
];

fn prompt(id: &str, patch: Json) -> Json {
    let mut p =
        json!({"id": id, "provider": "openai", "category": "chat", "model": "m", "prompt": "x"});
    for (k, v) in patch.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

fn config(prompts: Vec<Json>) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.ai.prompts = prompts;
    cfg
}

fn file(cfg: &CrawlConfig) -> (tempfile::TempDir, CrawlFile) {
    let at = Timestamp::UNIX_EPOCH;
    let dir = tempfile::tempdir().unwrap();
    let init = os_store::CrawlInit {
        config: cfg.clone(),
        crawl_id: SeededIds::new(7).new_crawl_id(at),
        mode: os_model::CrawlMode::Spider,
        start_url: Some("https://p.test/".into()),
        list_source: None,
        project: "p".into(),
        name: "p".into(),
        created_at: at,
    };
    let path = dir.path().join("p.ospider");
    let file = CrawlFile::create(&path, &init, os_store::StorageProfile::Balanced).unwrap();
    for (id, path, class, status) in PAGES {
        file.conn()
            .execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,url_length,content_class,status_code) \
                 VALUES(?1,'https://p.test' || ?2,'https://p.test' || ?2,'https://p.test',1,1,'Done','Seed',0,16,?3,?4)",
                rusqlite::params![id, path, class, status],
            )
            .unwrap();
    }
    (dir, file)
}

fn store(file: &CrawlFile, cfg: &CrawlConfig, index: usize, rows: &[(i64, Option<Json>, &str)]) {
    let def = serde_json::from_value(cfg.ai.prompts[index].clone()).unwrap();
    let results = rows
        .iter()
        .map(|(url_id, result, status)| PromptResult {
            url_id: *url_id,
            prompt_id: cfg.ai.prompts[index]["id"].as_str().unwrap().into(),
            prompt_version: version_of(&def),
            result: result.clone(),
            status: status.to_string(),
            model: None,
            request_id: None,
        })
        .collect();
    let all = PromptCommit {
        results,
        ..Default::default()
    };
    commit(file.conn(), &all).unwrap();
}

fn column(file: &CrawlFile, cfg: &CrawlConfig, tab: &str, filter: &str, name: &str) -> Vec<Value> {
    let mut q = ViewQuery::new(tab, filter);
    q.columns = ColumnSelection::Named(vec![name.into()]);
    let page = query_view(file, cfg, &q).unwrap();
    let i = page.columns.iter().position(|c| c == name).unwrap();
    page.rows
        .into_iter()
        .map(|mut r| r.swap_remove(i))
        .collect()
}

fn addresses(file: &CrawlFile, cfg: &CrawlConfig, filter: &str) -> Vec<String> {
    let cells = column(file, cfg, "AI", filter, "Address").into_iter();
    cells
        .map(|v| match v {
            Value::Text(t) => t.trim_start_matches("https://p.test").to_string(),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn names(cfg: &CrawlConfig, tab: &str) -> Vec<&'static str> {
    let tabs = tabs::configured(cfg);
    let tab = tabs.iter().find(|t| t.id == tab).unwrap();
    tab.columns.iter().map(|c| c.key).collect()
}

fn text(t: &str) -> Value {
    Value::Text(t.into())
}

// spec: INTEG-174
// spec: INTEG-166
#[test]
fn each_category_has_its_columns_and_the_same_ones_in_internal() {
    let cfg = config(vec![
        prompt("sprache", json!({"name": "Sprache"})),
        prompt(
            "pruefung",
            json!({"name": "Prüfung", "category": "moderation"}),
        ),
        prompt("vektor", json!({"category": "embeddings"})),
        prompt(
            "bild",
            json!({"name": "Bild", "category": "imageGeneration"}),
        ),
    ]);
    let own = [
        "Sprache",
        "Sprache Status",
        "Prüfung",
        "Prüfung Categories",
        "Prüfung Status",
        "OpenAI: 3",
        "OpenAI: 3 Status",
    ];
    let base = [
        "Address",
        "Content Type",
        "Status Code",
        "Status",
        "Indexability",
        "Indexability Status",
    ];
    assert_eq!(names(&cfg, "AI"), [&base[..], &own[..]].concat());
    let internal = names(&cfg, "Internal");
    assert!(own.iter().all(|c| internal.contains(c)), "{internal:?}");

    let (_dir, f) = file(&cfg);
    store(
        &f,
        &cfg,
        0,
        &[(1, Some(json!("Zeile 1\nZeile 2")), "Success")],
    );
    let flagged = json!({"flagged": true, "categories": ["harassment", "violence"]});
    let clean = json!({"flagged": false, "categories": []});
    let rows = [
        (1, Some(flagged), "Success"),
        (2, Some(clean), "Success (cached)"),
    ];
    store(&f, &cfg, 1, &rows);
    store(
        &f,
        &cfg,
        2,
        &[(1, Some(json!({"dimensions": 1536})), "Success")],
    );
    for tab in ["AI", "Internal"] {
        let first = |name: &str| column(&f, &cfg, tab, "All", name)[0].clone();
        assert_eq!(first("Sprache"), text("Zeile 1\nZeile 2"));
        assert_eq!(first("Prüfung"), Value::Bool(true));
        assert_eq!(first("Prüfung Categories"), text("harassment, violence"));
        assert_eq!(first("OpenAI: 3"), text("Vector (1536)"));
        assert_eq!(first("OpenAI: 3 Status"), text("Success"));
    }
    assert_eq!(
        column(&f, &cfg, "AI", "Prüfung", "Prüfung")[1],
        Value::Bool(false)
    );
}

// spec: INTEG-174
// spec: INTEG-172
// spec: AI-020
#[test]
fn the_prompt_filter_lists_executed_urls_and_errors_lists_failures_of_any_prompt() {
    let cfg = config(vec![
        prompt("a", json!({"name": "A"})),
        prompt("b", json!({"name": "B"})),
    ]);
    let (_dir, f) = file(&cfg);
    let rows = [
        (1, Some(json!("Ja")), "Success"),
        (2, None, "Error: 400 context length"),
        (3, None, "Skipped (empty input)"),
        (4, None, "Quota exceeded"),
        (5, None, "Refusal"),
    ];
    store(&f, &cfg, 0, &rows);
    let rows = [
        (1, None, "Error: Missing API key"),
        (3, None, "Pending"),
        (5, None, "Budget exceeded"),
    ];
    store(&f, &cfg, 1, &rows);
    assert_eq!(
        addresses(&f, &cfg, "All"),
        ["/", "/a", "/b", "/c", "/d", "/e"]
    );
    assert_eq!(addresses(&f, &cfg, "A"), ["/", "/a", "/d"]);
    assert!(addresses(&f, &cfg, "B").is_empty(), "nichts gesendet");
    assert_eq!(addresses(&f, &cfg, "Errors"), ["/", "/a", "/c", "/d"]);
    let counts: Vec<_> = filter_counts(&f, &cfg)
        .unwrap()
        .into_iter()
        .filter(|c| c.tab == "AI")
        .map(|c| (c.filter, c.count.unwrap()))
        .collect();
    let want = [("All", 6), ("Errors", 4), ("A", 3), ("B", 0)];
    assert_eq!(counts, want.map(|(f, n)| (f.to_string(), n)));

    // Ein geänderter Prompt hat neue, noch leere Ergebnisse; Name und Ein/Aus ändern nichts.
    let mut changed = cfg.clone();
    changed.ai.prompts[0]["enabled"] = json!(false);
    assert_eq!(addresses(&f, &changed, "A").len(), 3);
    changed.ai.prompts[0]["prompt"] = json!("anders");
    assert!(addresses(&f, &changed, "A").is_empty());
}

// spec: INTEG-174
#[test]
fn image_urls_appear_once_a_prompt_takes_images() {
    let mut cfg = config(vec![prompt("a", json!({}))]);
    let (_dir, f) = file(&cfg);
    assert!(!addresses(&f, &cfg, "All").contains(&"/bild.png".into()));
    let image = json!({"input": {"type": "image"}});
    cfg.ai.prompts.push(prompt("b", image));
    let shown = addresses(&f, &cfg, "All");
    assert_eq!(shown, ["/", "/a", "/b", "/bild.png", "/c", "/d", "/e"]);
}

// spec: INTEG-162
// spec: INTEG-174
#[test]
fn names_that_other_columns_use_get_a_number() {
    let mut cfg = config(vec![
        prompt("a", json!({"name": "Preis"})),
        prompt("b", json!({"name": "preis"})),
        prompt("c", json!({"name": "Title 1"})),
        prompt("d", json!({"name": "Errors"})),
        prompt("e", json!({"name": "Indexability"})),
        prompt("f", json!({"name": "Ton"})),
        prompt("g", json!({"name": "Ton Status"})),
    ]);
    cfg.custom_extraction.extractors.push(os_model::Extractor {
        name: "Preis".into(),
        ..Default::default()
    });
    let got: Vec<_> = tabs::ai::prompt_columns(&cfg)
        .iter()
        .map(|p| p.name)
        .collect();
    let want = [
        "Preis (2)",
        "preis (3)",
        "Title 1 (2)",
        "Errors (2)",
        "Indexability (2)",
        "Ton",
        "Ton Status (2)",
    ];
    assert_eq!(got, want);
    for tab in ["AI", "Internal"] {
        let mut keys: Vec<_> = names(&cfg, tab).iter().map(|k| k.to_lowercase()).collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), n, "{tab}");
    }
}

// spec: AI-020
// spec: INTEG-162
#[test]
fn a_page_prompt_without_stored_html_has_its_own_hint() {
    let cfg = config(vec![
        prompt(
            "text",
            json!({"name": "Text", "input": {"type": "pageText"}}),
        ),
        prompt("bild", json!({"name": "Bild", "input": {"type": "image"}})),
    ]);
    for tab in ["AI", "Internal"] {
        let tabs = tabs::configured(&cfg);
        let tab = tabs.iter().find(|t| t.id == tab).unwrap();
        let hint = |column: &str, status: &str| {
            let c = tab.columns.iter().find(|c| c.key == column).unwrap();
            let hit = c.status_hints.iter().find(|(s, _)| *s == status);
            hit.map(|(_, id)| *id)
        };
        let missing = "Skipped (input unavailable)";
        assert_eq!(
            hint("Text Status", missing),
            Some("status-hint-stored-html-missing")
        );
        assert_eq!(
            hint("Bild Status", missing),
            Some("status-hint-input-unavailable")
        );
        assert_eq!(
            hint("Text Status", "Error: Output limit reached"),
            Some("status-hint-output-limit-reached")
        );
        assert_eq!(hint("Text Status", "Success"), None);
        assert_eq!(hint("Text", missing), None);
    }
}

// spec: UI-004
// spec: INTEG-174
#[test]
fn without_the_switch_no_prompt_column_or_filter_is_left() {
    let cfg = config(vec![prompt("a", json!({"name": "Sprache"}))]);
    let off = tabs::configured_for_switch(&cfg, None, false);
    assert!(off.iter().all(|t| t.id != "AI"));
    let keys = off.iter().flat_map(|t| &t.columns).map(|c| c.key);
    assert!(keys.into_iter().all(|k| !k.starts_with("Sprache")));
    assert!(tabs::ai_decisions::ai_column_keys(&cfg).contains(&"Sprache Status"));
}

//! Ergebnisse der Decision-Fragen in der App (08 AI-036 … AI-039; M4-D02a).
//!
//! Die App braucht für den Tab „AI Decisions“, seine Filter, die KI-Spalten in „Internal“ und den Export „AI Decisions:
//! All Answers“ keine eigenen Commands: Sie kommen über das Tab-Register (`os_analyze::tabs::ai_decisions`,
//! `catalog.*`, `view.*`, `export.*`) und laufen wie alle KI-Tabs über die gemeinsamen Filter des Schalters
//! „KI (Vorschau)“ (`ai_preview::visible_tabs`, `ai_preview::shows_name`; außerhalb der App `tabs::without_ai`). Die
//! Schwellwerte stehen im Profil (`ai.thresholds.<id>`, K4-72) und wirken mit der nächsten Abfrage.
//!
//! Dieses Modul hält die Prüfungen über die ganze Kette (Crawl der Fixture-Site, KI-Lauf über `ai.decisionsRun` gegen den
//! ai-mock, Tab, Filter, Export, Kommandozeile, MCP) und [`same_resolution`], die Gleichheit der Schwellwertregel in
//! os-ai und os-analyze.

/// Gleiche Schwellwertregel in os-ai (`decisions::results::resolve`, Lesefunktion der Vorschläge) und os-analyze
/// (`tabs::ai_decisions::resolve`, Spalten und Filter): beide liefern für `profile`/`definition` dieselben Werte.
pub fn same_resolution(
    profile: Option<&os_model::config::QuestionThresholds>,
    definition: Option<&serde_json::Value>,
) -> bool {
    let a = os_ai::decisions::results::resolve(profile, definition);
    let b = os_analyze::tabs::ai_decisions::resolve(profile, definition);
    a.true_at == b.true_at
        && a.uncertain == b.uncertain
        && a.low_confidence_below == b.low_confidence_below
        && a.below == b.below
}

/// Bereinigt eine Tabellenabfrage bei ausgeschaltetem Schalter „KI (Vorschau)“ (05 UI-004, K4-89, Nachtrag K4-101;
/// M4-D02a-N1): gewählte Spalten und Sortierschlüssel, die eine KI-Spalte nennen (z. B. aus einem gespeicherten
/// UI-Zustand), fallen weg statt zu einem Fehler zu führen. Bei eingeschaltetem Schalter unverändert.
pub fn hide_ai_in_query(
    switch: os_ai::PreviewSwitch,
    cfg: &os_model::CrawlConfig,
    q: &mut os_analyze::views::ViewQuery,
) {
    if switch.is_on() {
        return;
    }
    let keys = os_analyze::tabs::ai_decisions::ai_column_keys(cfg);
    let hidden = |name: &str| keys.iter().any(|k| k.eq_ignore_ascii_case(name));
    if let os_analyze::views::ColumnSelection::Named(names) = &mut q.columns {
        names.retain(|n| !hidden(n));
        if names.is_empty() {
            q.columns = os_analyze::views::ColumnSelection::Default;
        }
    }
    q.sort.retain(|k| !hidden(&k.column));
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use os_fetch::MemorySecretStore;
    use os_model::budget::MicroUsd;
    use os_model::config::QuestionThresholds;
    use os_model::{CrawlConfig, CrawlState};
    use os_testsite::mocks::ai::AiMock;
    use os_testsite::mocks::MockServer;
    use serde_json::{json, Value};

    use crate::pool::CrawlKey;
    use crate::runtime::sessions::SessionInfo;
    use crate::{App, AppConfig, CallCtx, WindowId};

    /// Die fünf P0-Fragen der Bibliothek (AI-050, AI-051, AI-053, AI-054, AI-055).
    const FIVE: [&str; 5] = [
        "page-type",
        "search-intent",
        "soft-404",
        "title-matches-content",
        "meta-description-matches-content",
    ];
    const TAB: &str = "AI Decisions";

    fn repo(rel: &str) -> PathBuf {
        let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        p.pop();
        p.pop();
        for part in rel.split('/') {
            p.push(part);
        }
        p
    }

    fn ctx() -> CallCtx {
        CallCtx::for_window("main")
    }

    struct World {
        _dir: tempfile::TempDir,
        _server: MockServer,
        mock: AiMock,
        home: PathBuf,
        app: App,
        path: PathBuf,
        cfg: CrawlConfig,
    }

    impl World {
        fn decisions(&self) -> usize {
            self.mock
                .requests()
                .iter()
                .filter(|r| r.path == "/openai/v1/decisions")
                .count()
        }
        /// Öffnet die Datei in der App mit `cfg` (wie ein geändertes Profil der offenen Crawl-Datei).
        fn open(&self, cfg: &CrawlConfig) {
            let key = CrawlKey("d02a".into());
            self.app.register_crawl(key.clone(), self.path.clone());
            self.app.sessions().set_current(
                WindowId("main".into()),
                SessionInfo {
                    key,
                    path: self.path.clone(),
                    config: Arc::new(cfg.clone()),
                    state: CrawlState::Completed,
                    writable: true,
                    engine: None,
                },
            );
        }
        async fn call(&self, name: &str, args: Value) -> Value {
            self.app
                .dispatch(ctx(), name, args)
                .await
                .unwrap_or_else(|e| panic!("{name}: {e:?}"))
        }
        async fn set_preview(&self, on: bool) {
            self.call(
                "settings.set",
                json!({ "patch": { "aiApp": { "previewEnabled": on } } }),
            )
            .await;
        }
    }

    /// Crawl der KI-Fixture-Site (|G| = 25) ohne KI, danach `ai.decisionsRun` mit den aktiven Fragen `ids` gegen den
    /// ai-mock (Decisions API, Antworten aus `tests/fixtures/ai/mock-answers.d/`).
    async fn world(ids: &[&str]) -> World {
        let dir = tempfile::tempdir().unwrap();
        let mock = AiMock::fixtures().unwrap();
        let server = MockServer::start(mock.registrations()).await.unwrap();
        let mut cfg = CrawlConfig::default();
        cfg.extraction.store_html = true;
        // `structured_data_types` (Eingabe von AI-050) braucht die Extraktion strukturierter Daten.
        cfg.extraction.structured_data.json_ld = true;
        cfg.extraction.structured_data.microdata = true;
        cfg.extraction.structured_data.rdfa = true;
        cfg.ai.enabled = true;
        cfg.ai.auto_run.0 = false;
        cfg.ai.active_questions = ids.iter().map(|s| s.to_string()).collect();
        let fx = os_engine::testing::crawl_fixture_with(
            "ai/site",
            "http://ai.test/",
            cfg.clone(),
            os_engine::testing::test_deps(),
        )
        .await;
        let path = dir.path().join("crawl.ospider");
        fx.file.checkpoint_and_truncate().unwrap();
        drop(fx.file);
        std::fs::copy(fx.dir.path().join("crawl.ospider"), &path).unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let mut s = os_model::settings::AppSettings::load(&home).unwrap_or_default();
        s.ai_app.preview_enabled = true;
        s.ai_app.confirmation_threshold = MicroUsd(1_000_000_000_000);
        s.ai_app.redact_personal_data = false;
        s.ai_app.provider_endpoints.insert(
            "openai".into(),
            os_model::config::ProviderEndpoint {
                timeout_seconds: 20,
                concurrent_requests: 2,
                base_url: Some(format!("http://{}/openai/v1", server.addr())),
                ..Default::default()
            },
        );
        s.save(&home).unwrap();
        let secrets = Arc::new(MemorySecretStore::new());
        secrets.set("ai.openai", "sk-TEST-D02A");
        let app = App::new(AppConfig::new(&home).with_secrets(secrets)).unwrap();
        let gate = crate::commands::ai_consent::consent_gate(&app).unwrap();
        for def in os_ai::decisions::library::bundled().unwrap() {
            if ids.contains(&def.id.as_str()) {
                gate.grant(
                    os_ai::policy::ConsentKey::new("openai", "decision", def.field_set()),
                    1_764_000_000_000,
                    None,
                )
                .unwrap();
            }
        }
        let w = World {
            _dir: dir,
            _server: server,
            mock,
            home,
            app,
            path,
            cfg,
        };
        w.open(&w.cfg);
        let op = w
            .call("ai.decisionsRun", json!({"tasks": [], "confirmed": true}))
            .await;
        let id = op["opId"].as_str().unwrap().to_string();
        let status = w.app.ops().wait(&id).await.expect("Operation");
        assert_eq!(
            status.state,
            crate::dto::OpState::Done,
            "KI-Lauf: {status:?}"
        );
        w
    }

    // Lesen nur über den Lese-Pool der App (Lint 2.3 Regel 1: kein Öffnen von Crawl-Dateien in `os-app`); die Hilfen
    // sind Makros, damit der Dateityp nicht benannt wird.
    macro_rules! with_file {
        ($w:expr, |$f:ident| $body:block) => {
            $w.app
                .read_pool()
                .run(CrawlKey("d02a".into()), move |$f, _| {
                    Ok::<_, os_store::StoreError>($body)
                })
                .await
                .unwrap()
        };
    }

    macro_rules! tabs_of {
        ($file:expr, $cfg:expr $(,)?) => {
            os_analyze::tabs::configured_for_file($cfg, $file)
        };
    }

    macro_rules! count {
        ($file:expr, $cfg:expr, $filter:expr $(,)?) => {{
            let tabs = tabs_of!($file, $cfg);
            let filter: &str = $filter;
            os_analyze::views::query_view_in(
                &tabs,
                $file,
                $cfg,
                &os_analyze::views::ViewQuery::new(TAB, filter),
            )
            .unwrap_or_else(|e| panic!("{filter}: {e:?}"))
            .total
        }};
    }

    macro_rules! rows {
        ($file:expr, $cfg:expr, $tab:expr, $columns:expr $(,)?) => {{
            let tabs = tabs_of!($file, $cfg);
            let tab: &str = $tab;
            let columns: &[&str] = $columns;
            let mut q = os_analyze::views::ViewQuery::new(tab, "All");
            q.columns = os_analyze::views::ColumnSelection::Named(
                ["Address"]
                    .iter()
                    .chain(columns)
                    .map(|c| c.to_string())
                    .collect(),
            );
            q.limit = 500;
            os_analyze::views::query_view_in(&tabs, $file, $cfg, &q)
                .unwrap_or_else(|e| panic!("{tab}: {e:?}"))
                .rows
        }};
    }

    /// Golden-Datei im Format von M4-D03 (`Filter,Count`) vergleichen.
    macro_rules! golden_counts {
        ($file:expr, $cfg:expr, $rel:expr $(,)?) => {{
            let rel: &str = $rel;
            let text = std::fs::read_to_string(repo(rel)).unwrap();
            let mut lines = text.lines();
            assert_eq!(lines.next(), Some("Filter,Count"), "{rel}");
            for line in lines.filter(|l| !l.trim().is_empty()) {
                let (filter, n) = line.rsplit_once(',').unwrap();
                let filter = filter.trim_matches('"');
                assert_eq!(
                    count!($file, $cfg, filter),
                    n.parse::<u64>().unwrap(),
                    "{rel}: {filter}"
                );
            }
        }};
    }

    // spec: AI-039 [M4]
    // spec: AI-050 [M4]
    // spec: AI-051 [M4]
    // spec: AI-053 [M4]
    // spec: AI-036 [M4]
    // Fixture-Site mit den fünf P0-Fragen: Langformat Standard 125 Zeilen, „Nur im Geltungsbereich“ 111, 14 × `Skipped
    // (scope)`, je (URL, Frage) höchstens eine Zeile; Golden `tests/golden/ai/decisions-long.csv` (K4-41, E15: der Export
    // enthält die KI-Ergebnisse); Filterzähler AI-050/AI-051 gleich `tests/golden/ai/page-type.csv` bzw.
    // `search-intent.csv` (Summe der Wertfilter Seitentyp = 22); `AI Soft 404: True` = 2 und `Disagrees With Heuristic`
    // enthält die Platzhalterseite; Internal und „AI Decisions“ zeigen für jede URL identische Werte.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn fixture_site_with_the_five_questions() {
        let w = world(&FIVE).await;
        let cfg = w.cfg.clone();
        let home = w.home.clone();
        with_file!(w, |file| {
            let cfg = &cfg;
            let rows_std =
                os_export::catalog::bulk_ai_decisions::long_rows(file, cfg, false).unwrap();
            let rows_scope =
                os_export::catalog::bulk_ai_decisions::long_rows(file, cfg, true).unwrap();
            assert_eq!(rows_std.len(), 125);
            assert_eq!(rows_scope.len(), 111);
            assert_eq!(
                rows_std
                    .iter()
                    .filter(|r| r.status == "Skipped (scope)")
                    .count(),
                14
            );
            let mut per_question: BTreeMap<&str, usize> = BTreeMap::new();
            for r in &rows_scope {
                *per_question.entry(r.question_id.as_str()).or_default() += 1;
            }
            assert_eq!(
                per_question,
                BTreeMap::from([
                    ("meta-description-matches-content", 22),
                    ("page-type", 22),
                    ("search-intent", 22),
                    ("soft-404", 23),
                    ("title-matches-content", 22)
                ])
            );
            let pairs: std::collections::BTreeSet<(&str, &str)> = rows_std
                .iter()
                .map(|r| (r.address.as_str(), r.question_id.as_str()))
                .collect();
            assert_eq!(
                pairs.len(),
                rows_std.len(),
                "höchstens eine Zeile je (URL, Frage)"
            );

            // Golden des Exports über den Katalog (gleicher Weg wie `--bulk-export`).
            let out = home.join("export");
            std::fs::create_dir_all(&out).unwrap();
            let entry = &os_export::catalog::bulk_ai_decisions::entries()[0];
            let tabs = tabs_of!(file, cfg);
            let csv = out.join("decisions-long.csv");
            os_export::catalog::export_table(
                entry,
                &os_export::catalog::TableJob {
                    entry_name: entry.name,
                    tabs: &tabs,
                    file,
                    cfg,
                },
                &csv,
                os_export::Format::Csv,
            )
            .unwrap();
            // Zeilenenden im Golden als LF (`.gitattributes`: `eol=lf`); der Export schreibt CRLF.
            let produced = std::fs::read_to_string(&csv).unwrap().replace("\r\n", "\n");
            let golden = repo("tests/golden/ai/decisions-long.csv");
            if std::env::var_os("UPDATE_GOLDEN").is_some() {
                std::fs::write(&golden, &produced).unwrap();
            }
            assert_eq!(
                produced,
                std::fs::read_to_string(&golden).expect("Golden fehlt (UPDATE_GOLDEN=1)"),
                "Golden {}",
                golden.display()
            );
            assert!(
                produced.contains(",page-type,1.1.0,choice,product,"),
                "{produced}"
            );

            golden_counts!(file, cfg, "tests/golden/ai/page-type.csv");
            golden_counts!(file, cfg, "tests/golden/ai/search-intent.csv");
            let values = [
                "homepage",
                "category",
                "product",
                "article",
                "landing",
                "local",
                "contact",
                "about",
                "legal",
                "search-results",
                "account",
                "media",
                "error",
                "other",
            ];
            let sum: u64 = values
                .iter()
                .map(|v| count!(file, cfg, &format!("AI Page Type: {v}")))
                .sum();
            assert_eq!(sum, 22);
            assert_eq!(count!(file, cfg, "AI Soft 404: True"), 2);
            let tabs = tabs_of!(file, cfg);
            let page = os_analyze::views::query_view_in(
                &tabs,
                file,
                cfg,
                &os_analyze::views::ViewQuery::new(TAB, "AI Soft 404: Disagrees With Heuristic"),
            )
            .unwrap();
            let addresses: Vec<String> = page
                .rows
                .iter()
                .map(|r| match &r[0] {
                    os_model::Value::Text(t) => t.clone(),
                    other => format!("{other:?}"),
                })
                .collect();
            assert!(
                addresses.iter().any(|a| a.ends_with("/placeholder")),
                "Platzhalterseite fehlt: {addresses:?}"
            );

            // AI-036: gleiche Werte im Tab „Internal“ (Vergleich je URL über alle Fragenspalten).
            let columns: Vec<&str> = tabs
                .iter()
                .find(|t| t.id == TAB)
                .unwrap()
                .columns
                .iter()
                .filter(|c| os_analyze::tabs::ai_decisions::is_ai_column(c))
                .map(|c| c.key)
                .collect();
            assert_eq!(columns.len(), 2 * 8 + 3 * 7, "Spalten: {columns:?}");
            let by_address =
                |rows: Vec<Vec<os_model::Value>>| -> BTreeMap<String, Vec<os_model::Value>> {
                    rows.into_iter()
                        .map(|r| (format!("{:?}", r[0]), r[1..].to_vec()))
                        .collect()
                };
            let decisions = by_address(rows!(file, cfg, TAB, &columns));
            let internal = by_address(rows!(file, cfg, "Internal", &columns));
            assert_eq!(decisions.len(), 25);
            for (address, values) in &decisions {
                assert_eq!(internal.get(address), Some(values), "{address}");
            }

            // AI-036: Tab-Export „AI Decisions:All“ – `<Q> Probabilities` im CSV korrekt gequotet (gültiges JSON beim Lesen).
            let mut q = os_analyze::views::ViewQuery::new(TAB, "All");
            q.columns = os_analyze::views::ColumnSelection::All;
            let info = os_export::export_tab(file, cfg, &q, &out, os_export::Format::Csv).unwrap();
            let (header, body) = os_export::csv::read_table(&info.path).unwrap();
            let col = header
                .iter()
                .position(|h| h == "AI Page Type Probabilities")
                .unwrap();
            let mut parsed = 0;
            for row in body {
                let row = row.unwrap();
                if !row[col].is_empty() {
                    let v: Value = serde_json::from_str(&row[col]).unwrap();
                    assert_eq!(v.as_object().unwrap().len(), 14, "{}", row[col]);
                    // Definitionsreihenfolge im Text (serde_json sortiert Schlüssel beim Lesen).
                    assert!(row[col].starts_with("{\"homepage\":"), "{}", row[col]);
                    parsed += 1;
                }
            }
            assert_eq!(parsed, 22);

            // spec: AI-011
            // Ersatz des Platzhalters `pending_m4_k04::result_columns_show_the_used_model_and_endpoint_price` (E4): `<Q> Model`
            // zeigt das tatsächlich verwendete Modell der Protokollzeile, `<Q> Source` den Weg (`decisions-api`); die Kosten
            // der Protokollzeile stammen vom genutzten Endpunkt (`Endpoint = decisions`).
            let shown = rows!(
                file,
                cfg,
                TAB,
                &[
                    "AI Page Type Model",
                    "AI Page Type Source",
                    "AI Page Type Status",
                ],
            );
            let logged: BTreeMap<String, (String, String)> =
                os_store::ai::requests::list(file.conn(), &Default::default())
                    .unwrap()
                    .into_iter()
                    .filter_map(|r| Some((r.address?, (r.record.model, r.record.endpoint))))
                    .collect();
            assert!(logged.len() >= 22, "{logged:?}");
            for row in &shown {
                let os_model::Value::Text(address) = &row[0] else {
                    continue;
                };
                if row[3] != os_model::Value::Text("Success".into()) {
                    continue;
                }
                let (model, endpoint) = &logged[address];
                assert_eq!(row[1], os_model::Value::Text(model.clone()), "{address}");
                assert_eq!(
                    row[2],
                    os_model::Value::Text("decisions-api".into()),
                    "{address}"
                );
                assert_eq!(endpoint, "decisions", "{address}");
            }
        });
    }

    // spec: AI-037 [M4]
    // spec: AI-070 [M4]
    // K4-72: `true_at` einer Systemfrage im Profil (`ai.thresholds`) auf 0,05 → die Seite mit Wahrscheinlichkeit 0,08 ist
    // `true` (Spalte, Filter) und nicht mehr im KI-Teil des Standard-Geltungsbereichs der Title-Vorschläge; ohne Request
    // (Mock-Zähler unverändert).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn threshold_of_a_system_question_changes_tab_and_suggestion_scope() {
        let w = world(&["title-matches-content"]).await;
        let before = w.decisions();
        let base = w.cfg.clone();
        let cfg = with_file!(w, |file| {
            let mut cfg = base;
            let wrong = "http://ai.test/wrong-title";
            let value_of = |cfg: &CrawlConfig| {
                rows!(file, cfg, TAB, &["AI Title Matches Content"])
                    .into_iter()
                    .find(|r| r[0] == os_model::Value::Text(wrong.into()))
                    .map(|r| r[1].clone())
            };
            assert_eq!(value_of(&cfg), Some(os_model::Value::Bool(false)));
            assert_eq!(count!(file, &cfg, "AI Title Matches Content: False"), 1);
            let ctx = super::super::ai_suggest::context_from(
                os_store::ai::suggestions::site_data(file, false).unwrap(),
            );
            let wrong_id = os_store::ai::suggestions::url_id_of(file.conn(), wrong)
                .unwrap()
                .unwrap();
            let ai_part = |cfg: &CrawlConfig| -> Vec<i64> {
                let true_at =
                    super::super::ai_suggest::mismatch_true_at(cfg, "title-matches-content");
                super::super::ai_suggest::scope_ids_at(
                    &ctx,
                    os_ai::tasks::suggest::Element::Title,
                    &super::super::ai_suggest::Scope::Default,
                    &|_tab, _ids| Ok(Vec::new()),
                    &|_segment| Err(crate::CmdError::invalid_input("unused", "segment")),
                    true_at,
                )
                .unwrap()
            };
            assert!(ai_part(&cfg).contains(&wrong_id));
            cfg.ai.thresholds.insert(
                "title-matches-content".into(),
                QuestionThresholds {
                    true_at: Some(0.05),
                    ..Default::default()
                },
            );
            assert_eq!(value_of(&cfg), Some(os_model::Value::Bool(true)));
            assert_eq!(count!(file, &cfg, "AI Title Matches Content: False"), 0);
            assert!(!ai_part(&cfg).contains(&wrong_id));
            cfg
        });
        // Über die App: dieselbe Datei mit dem geänderten Profil, Filterzähler der Seitenleiste.
        w.open(&cfg);
        let counts = w.call("catalog.filterCounts", json!({})).await;
        let text = counts.to_string();
        assert!(text.contains("AI Title Matches Content: False"), "{text}");
        assert_eq!(w.decisions(), before, "keine neuen Requests");
    }

    /// Text aller Dateien unter `dir`.
    fn dir_text(dir: &Path) -> String {
        let mut out = String::new();
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect())
            .unwrap_or_default();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                out.push_str(&dir_text(&p));
            } else if let Ok(bytes) = std::fs::read(&p) {
                out.push_str(&p.display().to_string());
                out.push('\n');
                out.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
        out
    }

    async fn cli_overview(w: &World, on: bool, name: &str) -> String {
        let mut s = os_model::settings::AppSettings::load(&w.home).unwrap_or_default();
        s.ai_app.preview_enabled = on;
        s.save(&w.home).unwrap();
        let out = w.home.join(name);
        let args = os_cli::RunArgs {
            load_crawl: Some(w.path.display().to_string()),
            save_report: vec!["Crawl Overview".into()],
            // M4-D02a-N2 (B-3): Tab-Export mit den sichtbaren Standardspalten.
            export_tabs: vec!["Internal:All".into()],
            output_folder: Some(out.clone()),
            ..Default::default()
        };
        let paths = os_store::paths::app_paths_with_home(Some(w.home.as_os_str()));
        let rep = os_cli::reporter::Reporter::new(false);
        let plan = os_cli::plan::build(&args, paths, &rep).unwrap();
        let outcome = os_cli::exec::execute(
            plan,
            rep,
            os_cli::signals::Signals::manual(os_model::CancelToken::new()),
        )
        .await;
        assert_eq!(outcome.exit, os_cli::Exit::Ok);
        dir_text(&out)
    }

    fn mcp(w: &World, on: bool, tool: &dyn os_mcp::tool::Tool, args: Value) -> String {
        let crawls = w.home.join("mcp-crawls");
        std::fs::create_dir_all(&crawls).unwrap();
        let target = crawls.join("crawl.ospider");
        if !target.exists() {
            std::fs::copy(&w.path, &target).unwrap();
        }
        let mut ctx = os_mcp::tool::ToolContext::new(crawls);
        ctx.ai_preview = Arc::new(move || {
            if on {
                os_ai::PreviewSwitch::ON
            } else {
                os_ai::PreviewSwitch::OFF
            }
        });
        let out = tool.call(&ctx, args).unwrap_or_else(|e| panic!("{e:?}"));
        format!("{} {}", out.summary, out.untrusted.unwrap_or(Value::Null))
    }

    // spec: UI-004 [M4]
    // spec: AI-039 [M4]
    // 05 UI-004 Nachtrag 29.11.2026 (K4-89): Der Tab „AI Decisions“ (Grundmenge, Filter mit Treffern) läuft über die
    // gemeinsamen Filter: Schalter aus → `--save-report "Crawl Overview"` der Kommandozeile, MCP `crawl_overview` und
    // `list_issues`, die Tab-Liste der App (`catalog.tabs`) und ein Export der App (`export.multi` mit „Internal:All“ und
    // „AI Decisions:All Answers“) ohne „AI Decisions“ und ohne KI-Spalten; Schalter an → mit.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn ai_decisions_follows_the_switch_on_every_output_path() {
        let w = world(&["page-type"]).await;
        let crawl_id = with_file!(w, |file| { file.meta()?.crawl_id.to_string() });

        let off = cli_overview(&w, false, "cli-off").await;
        assert!(off.contains("Internal"), "{off}");
        assert!(!off.contains("AI Decisions"), "CLI aus: {off}");
        assert!(
            !off.contains("AI Page Type"),
            "CLI aus, --export-tabs Internal:All (B-3): {off}"
        );
        let on = cli_overview(&w, true, "cli-on").await;
        assert!(on.contains("AI Decisions"), "CLI an: {on}");
        assert!(on.contains("AI Page Type: product"), "CLI an: {on}");
        assert!(
            on.contains("AI Page Type Status"),
            "CLI an, Internal:All: {on}"
        );

        // M4-D02a-N2 (B-1): MCP `query_urls` auf Internal mit allen Spalten.
        let query = os_mcp::tools::query_urls::QueryUrls;
        let all =
            json!({"crawl_id": crawl_id, "tab": "Internal", "filter": "All", "columns": "all"});
        let off = mcp(&w, false, &query, all.clone());
        assert!(!off.contains("AI Page Type"), "MCP query_urls aus: {off}");
        let on = mcp(&w, true, &query, all);
        assert!(on.contains("AI Page Type"), "MCP query_urls an");

        let overview = os_mcp::tools::crawl_overview::CrawlOverview;
        let issues = os_mcp::tools::list_issues::ListIssues;
        let args = json!({"crawl_id": crawl_id});
        let off = mcp(&w, false, &overview, args.clone());
        assert!(
            !off.contains("AI Decisions") && !off.contains("AI Page Type"),
            "MCP aus: {off}"
        );
        let on = mcp(&w, true, &overview, args.clone());
        assert!(on.contains("AI Decisions"), "MCP an: {on}");
        let off = mcp(&w, false, &issues, args.clone());
        assert!(
            !off.contains("AI Decisions") && !off.contains("AI Page Type"),
            "MCP aus: {off}"
        );
        mcp(&w, true, &issues, args);

        let tab_ids = |v: &Value| -> Vec<String> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|t| t["id"].as_str().unwrap_or_default().to_string())
                .collect()
        };
        for on in [false, true, false] {
            w.set_preview(on).await;
            let tabs = tab_ids(&w.call("catalog.tabs", json!(null)).await);
            assert_eq!(
                tabs.contains(&TAB.to_string()),
                on,
                "catalog.tabs ({on}): {tabs:?}"
            );
            // M4-D02a-N1 (K4-101, zweites Kriterium): das Raster hat dieselbe Sicht wie Exporte, CLI und MCP.
            let columns = w
                .call("catalog.columns", json!({"tab": "Internal"}))
                .await
                .to_string();
            assert_eq!(
                columns.contains("AI Page Type"),
                on,
                "Spalten Internal ({on})"
            );
            let grid = grid_view(&w).await;
            assert_eq!(
                grid.contains("AI Page Type"),
                on,
                "Raster Internal ({on}): {grid}"
            );
            let dir = w.home.join(format!("multi-{on}"));
            std::fs::create_dir_all(&dir).unwrap();
            let op = w
                .call(
                    "export.multi",
                    json!({
                        "items": [
                            {"kind": "report", "name": "Crawl Overview"},
                            {"kind": "tab", "name": "Internal:All"},
                            {"kind": "tab", "name": "AI Decisions:All"},
                            {"kind": "bulk", "name": "AI Decisions:All Answers"}
                        ],
                        "format": "csv",
                        "dir": dir,
                        "singleWorkbook": false,
                        "skipEmpty": false
                    }),
                )
                .await;
            if let Some(id) = op["opId"].as_str() {
                w.app.ops().wait(id).await;
            }
            let text = dir_text(&dir);
            assert_eq!(
                text.contains("AI Page Type"),
                on,
                "export.multi ({on}): {text}"
            );
            assert_eq!(text.contains("AI Decisions"), on, "export.multi ({on})");

            // M4-D02a-N2 (B-2): Export der Ansicht „Internal“ mit allen Spalten.
            let view = view_export(&w, &w.home.join(format!("view-{on}.csv"))).await;
            assert_eq!(
                view.contains("AI Page Type"),
                on,
                "export.view ({on}): {view}"
            );
            // M4-D02a-N2 (B-4): KI-Bulk-Export bei Schalter aus unbekannt, an ausgeführt.
            let bulk = w
                .app
                .dispatch(
                    ctx(),
                    "export.bulk",
                    json!({"name": "AI Decisions:All Answers", "dir": w.home.join(format!("bulk-{on}")),
                        "format": "csv", "singleWorkbook": false}),
                )
                .await;
            assert_eq!(bulk.is_ok(), on, "export.bulk ({on}): {bulk:?}");
        }
    }

    /// Öffnet das Raster „Internal“ wie die Oberfläche mit einem gespeicherten Zustand, der KI-Spalten nennt (Spalten
    /// und Sortierung nach `AI Page Type`), und liest die erste Seite; Rückgabe der Spaltennamen beider Antworten.
    async fn grid_view(w: &World) -> String {
        let mut handle = w
            .call(
                "view.open",
                json!({"spec": {"kind": "tab", "tab": "Internal", "filter": "All", "search": null,
                    "sort": [{"column": "AI Page Type", "dir": "asc"}]},
                    "columns": ["Address", "AI Page Type", "AI Page Type Status", "AI Search Bots Blocked"]}),
            )
            .await;
        if handle["state"] == "building" {
            let op = w
                .app
                .ops()
                .wait(handle["op"]["opId"].as_str().unwrap())
                .await;
            handle = op.unwrap().result.unwrap();
        }
        let rows = w
            .call(
                "view.rows",
                json!({"viewId": handle["viewId"], "version": handle["version"], "offset": 0, "limit": 5,
                    "columns": ["Address", "AI Page Type", "AI Page Type Status"]}),
            )
            .await;
        assert!(
            rows["cells"].as_array().is_some_and(|c| !c.is_empty()),
            "{rows}"
        );
        format!("{} {}", handle["columns"], rows["columns"])
    }

    /// `export.view` der Ansicht „Internal“ mit „alle Spalten“; Rückgabe des Dateiinhalts.
    async fn view_export(w: &World, path: &Path) -> String {
        let mut handle = w
            .call(
                "view.open",
                json!({"spec": {"kind": "tab", "tab": "Internal", "filter": "All", "search": null, "sort": []},
                    "columns": ["Address"]}),
            )
            .await;
        if handle["state"] == "building" {
            let op = w
                .app
                .ops()
                .wait(handle["op"]["opId"].as_str().unwrap())
                .await;
            handle = op.unwrap().result.unwrap();
        }
        let op = w
            .call(
                "export.view",
                json!({"viewId": handle["viewId"], "version": handle["version"], "path": path,
                    "format": "csv", "allColumns": true}),
            )
            .await;
        let status = w
            .app
            .ops()
            .wait(op["opId"].as_str().unwrap())
            .await
            .unwrap();
        assert_eq!(status.state, crate::dto::OpState::Done, "{status:?}");
        std::fs::read_to_string(path).unwrap()
    }

    // spec: UI-004 [M4]
    // M4-D02a-N1 (05 UI-004, K4-89; 08 AI-039 Nachtrag K4-101): Schalter aus, Crawl-Datei mit KI-Ergebnissen → das Raster
    // „Internal“ zeigt keine KI-Spalte; ein gespeicherter Zustand, der eine jetzt verborgene KI-Spalte als Spalte,
    // Sortierung oder Seitenspalte nennt, führt zu keinem Fehler; Schalter wieder an → die Spalten sind zurück.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn grid_hides_ai_columns_while_the_switch_is_off() {
        let w = world(&["page-type"]).await;
        assert!(grid_view(&w).await.contains("AI Page Type"));
        w.set_preview(false).await;
        let off = grid_view(&w).await;
        assert!(
            !off.contains("AI Page Type") && !off.contains("AI Search Bots"),
            "{off}"
        );
        assert!(off.contains("Address"), "{off}");
        let columns = w
            .call("catalog.columns", json!({"tab": "Internal"}))
            .await
            .to_string();
        assert!(!columns.contains("AI Page Type"), "{columns}");
        w.set_preview(true).await;
        assert!(grid_view(&w).await.contains("AI Page Type"));
    }

    // spec: AI-037 [M4]
    // Die Schwellwertregel ist in os-ai (Lesefunktion der Vorschläge) und os-analyze (Spalten, Filter) dieselbe, auch für
    // die Bibliotheksfragen (gleiche Kennungen wie `library::bundled`).
    #[test]
    fn threshold_rules_and_library_ids_agree() {
        let p = QuestionThresholds {
            true_at: Some(0.2),
            uncertain: Some([0.1, 0.3]),
            low_confidence_below: None,
            below: Some(1.0),
        };
        for def in [
            None,
            Some(json!({})),
            Some(json!({"true_at": 0.7, "low_confidence_below": 0.4, "uncertain": [0.2, 0.9]})),
            Some(json!({"below": "x", "uncertain": [1]})),
        ] {
            assert!(super::same_resolution(None, def.as_ref()));
            assert!(super::same_resolution(Some(&p), def.as_ref()));
        }
        let mut lib: Vec<String> = os_ai::decisions::library::bundled()
            .unwrap()
            .into_iter()
            .map(|d| d.id)
            .collect();
        let mut tab = os_analyze::tabs::ai_decisions::bundled_ids();
        lib.sort();
        tab.sort();
        assert_eq!(lib, tab);
    }
}

//! Unabhängige Abnahme M4-B01 „Frag den Crawl“ (os-app): Frage → SQL → Ergebnis über die Commands, mit echtem Crawl, eigener
//! Site, ai-mock und echtem SQL-Hilfsprozess. Erwartungen nur aus 08 AI-018, AI-013, AI-012, AI-024, AI-100 bis AI-105 und
//! 06 OUT-016.
//!
//! Der ai-mock antwortet nach der ersten `MOCK-ID:` der Eingabe. Die Frage trägt sie für die erste Antwort; eine Abfrage,
//! die scheitern soll, trägt die ID der nächsten Antwort als Textwert in sich.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;
mod acceptance_v02_support;

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use acceptance_d05_support::{
    call, crawl_path, crawl_to_end, outcome, profile, q_i64, serial, try_call, START,
};
use acceptance_v02_support::{consent, home, page, Ai, Home, Pages, Site};
use os_app::dto::CmdError;
use os_app::App;
use os_model::budget::MicroUsd;
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use serde_json::{json, Value};

/// Inhalte der Site, die ohne „Beispielwerte mitsenden“ nie in einem Request stehen dürfen.
const CONTENT: [&str; 7] = [
    "ai.test",
    "mark-adresse",
    "MARK-TITEL",
    "MARK-H1",
    "BESCHREIBUNG-NUR-SEITE",
    "SEITENTEXT-GEHEIM",
    "Startseite der Abnahme",
];

const ADDRESSES: &str = "SELECT address FROM q_urls WHERE is_internal = 1 AND address LIKE '%mark-adresse%' ORDER BY address";

fn pages(n: usize) -> Pages {
    (1..=n)
        .map(|i| {
            (
                format!("/mark-adresse-{i:02}/"),
                page(
                    &format!("MARK-TITEL-{i:02} person{i}@example.com"),
                    &format!("<h1>MARK-H1-{i:02}</h1>"),
                    "",
                ),
            )
        })
        .collect()
}

fn sql(text: &str) -> Value {
    json!({ "sql": text, "explanation": format!("Erklärung zu {}", text.len()), "assumptions": ["Annahme 1", "Annahme 2"] })
}

struct Bench {
    ai: Ai,
    _site: Site,
    h: Home,
    path: PathBuf,
}

impl Bench {
    /// Crawl mit `n` Seiten, ai-mock mit `answers`, noch ohne Einwilligung.
    async fn new(
        n: usize,
        answers: &[(&str, Value)],
        settings: impl FnOnce(&mut AppSettings),
        config: impl FnOnce(&mut CrawlConfig),
    ) -> Bench {
        Self::with_pages(&pages(n), answers, settings, config).await
    }

    async fn with_pages(
        pages: &Pages,
        answers: &[(&str, Value)],
        settings: impl FnOnce(&mut AppSettings),
        config: impl FnOnce(&mut CrawlConfig),
    ) -> Bench {
        let site = Site::start(pages, &[], &[]).await;
        let ai = Ai::start(answers).await;
        let h = home(&ai, settings);
        os_app::commands::ai_ask::set_sql_worker(
            &h.app,
            env!("CARGO_BIN_EXE_os-app-manifest").into(),
            vec!["--sql-worker".into()],
        );
        let mut cfg = profile(&site.site, &[]);
        cfg.ai.enabled = true;
        config(&mut cfg);
        cfg.save_default(&h.app.config().paths.settings).unwrap();
        crawl_to_end(&h.app, START).await;
        let path = crawl_path(&h.app);
        Bench {
            ai,
            _site: site,
            h,
            path,
        }
    }

    async fn simple(n: usize, answers: &[(&str, Value)]) -> Bench {
        let b = Self::new(n, answers, |_| {}, |_| {}).await;
        b.agree(false).await;
        b
    }

    fn app(&self) -> &App {
        &self.h.app
    }

    /// Dialog „Datenfluss bestätigen“ für eine Frage mit bzw. ohne Beispielwerte; liefert die Sicht davor.
    async fn agree(&self, samples: bool) -> Value {
        self.plan(samples).await;
        consent(self.app()).await
    }

    async fn plan(&self, samples: bool) {
        call(
            self.app(),
            "ai.askPlan",
            json!({ "question": "Welche Seiten?", "samples": samples }),
        )
        .await;
    }

    async fn ask(&self, id: &str, extra: Value) -> Result<Value, CmdError> {
        let mut args = json!({ "question": question(id) });
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        outcome(self.app(), "ai.askRun", args).await
    }

    /// „Ausführen“ einer Abfrage im Editor.
    async fn execute(&self, sql: &str) -> Value {
        call(self.app(), "ai.askExecute", json!({ "sql": sql })).await
    }

    /// Alle Zeilen des Ergebnisses.
    async fn rows(&self, result: &Value) -> Vec<Vec<Value>> {
        let mut out: Vec<Vec<Value>> = Vec::new();
        loop {
            let page = call(
                self.app(),
                "ai.askRows",
                json!({ "resultId": result["resultId"], "offset": out.len(), "limit": 100 }),
            )
            .await;
            let rows = page["rows"].as_array().unwrap();
            if rows.is_empty() {
                return out;
            }
            out.extend(rows.iter().map(|r| r.as_array().unwrap().clone()));
        }
    }

    fn logged(&self) -> i64 {
        q_i64(
            &self.path,
            "SELECT count(*) FROM ai_requests WHERE task = 'ask-sql'",
        )
    }
}

fn question(id: &str) -> String {
    format!("Welche Seiten fehlen? MOCK-ID:v02t-{id}")
}

fn first(rows: &[Vec<Value>]) -> Vec<String> {
    rows.iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect()
}

fn attempts(v: &Value) -> &Vec<Value> {
    v["attempts"].as_array().unwrap()
}

/// Keine Inhalte der Site in irgendeinem Request an den Anbieter.
fn assert_no_content(ai: &Ai) {
    for body in ai.bodies() {
        let text = body.to_string();
        for needle in CONTENT {
            assert!(!text.contains(needle), "{needle} im Request: {text}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Einwilligung

// spec: AI-018
// spec: AI-100
// acceptance: independent
// Ohne Bestätigung 0 Requests. Eine Einwilligung ohne Beispielwerte deckt eine Frage mit Beispielwerten nicht, auch wenn der
// Dialog für die kleinere Feldmenge gezeigt wurde. Nach dem Widerruf wird wieder nichts gesendet.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_is_sent_without_consent_for_exactly_these_fields() {
    let _s = serial().await;
    let b = Bench::new(4, &[("a", sql(ADDRESSES))], |_| {}, |_| {}).await;
    assert!(b.ask("a", json!({})).await.is_err());
    assert!(b.ask("a", json!({ "confirm": false })).await.is_err());
    assert_eq!(b.ai.posts(), 0, "ohne Einwilligung");

    let view = b.agree(false).await;
    let requests = view["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 1, "{view}");
    let key = &requests[0]["row"]["key"];
    assert_eq!(key["task"], json!("ask-sql"));
    let plain: Vec<Value> = key["fields"].as_array().unwrap().clone();
    for field in ["url", "title", "h1", "meta_description", "page_text"] {
        assert!(!plain.contains(&json!(field)), "nicht gesendet: {plain:?}");
    }

    let blocked = b.ask("a", json!({ "samples": true })).await;
    assert!(
        blocked.is_err(),
        "Beispielwerte ohne Einwilligung: {blocked:?}"
    );
    assert_eq!(b.ai.posts(), 0, "Feldmenge größer als bestätigt");
    b.ask("a", json!({}))
        .await
        .expect("Frage ohne Beispielwerte");
    assert_eq!(b.ai.posts(), 1);

    b.plan(true).await;
    let view = call(b.app(), "ai.consentStatus", Value::Null).await;
    let fields = &view["requests"][0]["row"]["key"]["fields"];
    let fields: Vec<&str> = fields
        .as_array()
        .unwrap_or_else(|| panic!("erneuter Dialog: {view}"))
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        fields.contains(&"url") && fields.contains(&"title"),
        "{fields:?}"
    );
    assert!(!fields.contains(&"page_text"), "{fields:?}");

    call(
        b.app(),
        "ai.consentGrant",
        json!({ "revokeProvider": "openai" }),
    )
    .await;
    let again = outcome(
        b.app(),
        "ai.askRun",
        json!({ "question": "Andere Frage MOCK-ID:v02t-a" }),
    )
    .await;
    assert!(again.is_err(), "{again:?}");
    assert_eq!(b.ai.posts(), 1, "nach dem Widerruf");
}

// spec: AI-100
// acceptance: independent
// Mit ausgeschaltetem Schalter „KI“ nimmt kein Command eine Frage an.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_ai_switch_off_stops_every_way() {
    let _s = serial().await;
    let b = Bench::new(
        2,
        &[("a", sql(ADDRESSES))],
        |s| s.ai_app.preview_enabled = false,
        |_| {},
    )
    .await;
    assert!(b.ask("a", json!({})).await.is_err());
    let plan = json!({ "question": "x", "samples": false });
    assert!(try_call(b.app(), "ai.askPlan", plan).await.is_err());
    assert_eq!(b.ai.posts(), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Was an den Anbieter geht

// spec: AI-100
// spec: AI-101
// spec: AI-018
// acceptance: independent
// Standard: Frage und Beschreibung des Schemas, kein Inhalt des Crawls. Ein Request, eine Protokollzeile `ask-sql` mit den
// angezeigten Kosten, `store: false`. Die gesperrten Rohinhalt-Sichten und interne Tabellen kommen nicht vor.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_default_request_has_the_schema_and_no_crawl_content() {
    let _s = serial().await;
    let b = Bench::simple(5, &[("a", sql(ADDRESSES))]).await;
    let got = b.ask("a", json!({})).await.unwrap();
    assert_eq!(b.ai.posts(), 1);
    assert_no_content(&b.ai);

    let body = b.ai.bodies().remove(0);
    assert_eq!(body["store"], json!(false));
    let text = body.to_string();
    assert!(text.contains("Welche Seiten fehlen?"), "{text}");
    for view in ["q_urls", "q_links", "q_sitemap_urls", "status_code"] {
        assert!(text.contains(view), "{view} fehlt");
    }
    for never in [
        "q_page_html",
        "q_response_headers",
        "q_robots_files",
        "q_trap_evidence",
        "crawl_meta",
        "sqlite_",
    ] {
        assert!(!text.contains(never), "{never} im Request");
    }
    let schema = call(b.app(), "ai.askSchema", Value::Null).await;
    let shown = schema["text"].as_str().unwrap();
    let sent = json!(shown).to_string();
    assert!(
        text.contains(sent.trim_matches('"')),
        "gezeigte Beschreibung = gesendete Beschreibung"
    );

    assert_eq!(b.logged(), 1);
    let cost = q_i64(
        &b.path,
        "SELECT sum(cost_microusd) FROM ai_requests WHERE task = 'ask-sql'",
    );
    assert_eq!(attempts(&got)[0]["costMicroUsd"], json!(cost));
}

// spec: AI-100
// spec: AI-024
// acceptance: independent
// Mit „Beispielwerte mitsenden“: höchstens drei Werte je Spalte, nur aus den bestätigten Feldern, E-Mail-Adressen geschwärzt.
// Werte der Website stehen nie in der Anweisung (AI-070, Nachtrag 23.12.2026).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sample_values_are_few_redacted_and_never_instructions() {
    let _s = serial().await;
    let b = Bench::new(8, &[("a", sql(ADDRESSES))], |_| {}, |_| {}).await;
    b.agree(true).await;
    b.ask("a", json!({ "samples": true })).await.unwrap();
    let body = b.ai.bodies().remove(0);
    let text = body.to_string();
    let distinct = |prefix: &str| {
        (1..=8)
            .filter(|i| text.contains(&format!("{prefix}-{i:02}")))
            .count()
    };
    assert!(text.contains("ai.test"), "Adressen als Beispiel: {text}");
    assert!(distinct("MARK-TITEL") <= 3, "{text}");
    assert!(distinct("MARK-H1") <= 3, "{text}");
    assert!(
        (1..=3).contains(&(distinct("MARK-TITEL") + usize::from(text.contains("Startseite")))),
        "Titel als Beispiel: {text}"
    );
    assert!(!text.contains("@example.com"), "E-Mail ungeschwärzt");
    assert!(!text.contains("SEITENTEXT-GEHEIM"), "Seitentext");
    let instructions = body["instructions"].to_string();
    for needle in CONTENT {
        assert!(!instructions.contains(needle), "{needle} in der Anweisung");
    }
}

// spec: AI-100
// spec: AI-104
// acceptance: independent
// SQLite nimmt in manche Fehlermeldungen den Wert der Zeile auf (`bad JSON path: '<Title>'`). Die Meldung geht in der
// Korrekturrunde an das Modell; ohne „Beispielwerte mitsenden“ darf darin kein Inhalt des Crawls stehen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn error_messages_do_not_carry_crawl_content_to_the_provider() {
    let _s = serial().await;
    let leak = |column: &str| {
        sql(&format!(
            "SELECT json_extract('{{}}', {column}), 'MOCK-ID:v02t-ok' FROM q_urls WHERE {column} LIKE '%MARK-%'"
        ))
    };
    let b = Bench::simple(
        3,
        &[
            ("titel", leak("title_1")),
            ("adresse", leak("address")),
            ("h1", leak("h1_1")),
            ("ok", sql(ADDRESSES)),
        ],
    )
    .await;
    // Der Suchtext der Abfrage selbst enthält „MARK-“, nicht aber einen vollständigen Wert.
    for id in ["titel", "adresse", "h1"] {
        let v = b.ask(id, json!({ "confirm": false })).await.unwrap();
        assert!(!attempts(&v)[0]["error"].is_null(), "{id} scheitert: {v}");
    }
    // Je Spalte melden, welcher Wert in welcher Meldung stand.
    let mut leaks = Vec::new();
    for body in b.ai.bodies() {
        let input = body["input"].to_string();
        for needle in CONTENT {
            if input.contains(needle) {
                leaks.push(format!("{needle}: {input}"));
            }
        }
    }
    assert!(leaks.is_empty(), "{}", leaks.join("\n"));
    assert!(
        b.ai.posts() > 3,
        "mindestens eine Korrekturrunde lief ({} Requests)",
        b.ai.posts()
    );
    assert_no_content(&b.ai);
}

// ---------------------------------------------------------------------------------------------------------------
// Frage → SQL → Ergebnis

// spec: AI-101
// spec: AI-103
// acceptance: independent
// Vier Fragen mit bekanntem Ergebnis; Erklärung und Annahmen kommen mit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn answers_run_and_give_the_expected_rows() {
    let _s = serial().await;
    let mut pages = pages(3);
    pages.push(("/ohne-h1/".into(), page("Ohne", "", "")));
    let b = Bench::with_pages(
        &pages,
        &[
            ("adressen", sql(ADDRESSES)),
            (
                "ohne-h1",
                sql("SELECT address FROM q_urls WHERE is_internal = 1 AND status_code = 200 AND h1_1 IS NULL"),
            ),
            (
                "status",
                sql("SELECT status_code, count(*) AS n FROM q_urls WHERE is_internal = 1 GROUP BY status_code"),
            ),
            (
                "inlinks",
                sql("SELECT u.address, count(l.source_url_id) AS n FROM q_urls u JOIN q_links l ON l.target_url_id = u.url_id WHERE u.address LIKE '%ohne-h1%' GROUP BY u.address"),
            ),
        ],
        |_| {},
        |_| {},
    )
    .await;
    b.agree(false).await;
    let expected = [
        (
            "adressen",
            json!((1..=3)
                .map(|i| [format!("http://ai.test/mark-adresse-{i:02}/")])
                .collect::<Vec<_>>()),
        ),
        ("ohne-h1", json!([["http://ai.test/ohne-h1/"]])),
        ("status", json!([[200, 5]])),
        ("inlinks", json!([["http://ai.test/ohne-h1/", 1]])),
    ];
    for (n, (id, rows)) in expected.iter().enumerate() {
        let v = b.ask(id, json!({ "confirm": false })).await.unwrap();
        let a = &attempts(&v)[0];
        assert!(a["error"].is_null(), "{id}: {v}");
        assert!(a["explanation"].as_str().unwrap().starts_with("Erklärung"));
        assert_eq!(a["assumptions"], json!(["Annahme 1", "Annahme 2"]));
        assert_eq!(json!(b.rows(&v["result"]).await), *rows, "{id}");
        assert_eq!(b.ai.posts(), n + 1, "genau ein Request je Frage");
    }
    assert_no_content(&b.ai);
}

// spec: AI-103
// acceptance: independent
// „Vor Ausführung bestätigen“ ist der Standard: Die Antwort wartet, es gibt kein Ergebnis. Die bearbeitete Abfrage läuft genau
// so, wie sie dasteht, ohne weiteren Request.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_query_waits_and_an_edited_query_runs_as_written() {
    let _s = serial().await;
    let b = Bench::simple(3, &[("a", sql(ADDRESSES))]).await;
    for extra in [json!({}), json!({ "confirm": true })] {
        let v = b.ask("a", extra).await.unwrap();
        assert_eq!(attempts(&v)[0]["sql"], json!(ADDRESSES));
        assert_eq!((&v["result"], &v["waits"]), (&Value::Null, &json!(true)));
    }
    let posts = b.ai.posts();
    let edited = "SELECT upper('Bearbeitet; ä') AS w, count(*) AS n FROM q_urls WHERE address LIKE '%mark-adresse%'";
    let v = b.execute(edited).await;
    assert_eq!(v["result"]["columns"], json!(["w", "n"]));
    assert_eq!(
        json!(b.rows(&v["result"]).await),
        json!([["BEARBEITET; ä", 3]])
    );
    let v = b.execute("SELECT titel FROM q_urls").await;
    assert_eq!(v["error"]["kind"], json!("sql"));
    assert_eq!(
        v["canCorrect"],
        json!(false),
        "eigene Abfrage des Nutzers, keine Korrektur durch das Modell"
    );
    assert_eq!(b.ai.posts(), posts, "Ausführen fragt das Modell nicht");
}

// ---------------------------------------------------------------------------------------------------------------
// Sandkasten über beide Wege

// spec: AI-102
// spec: AI-105
// acceptance: independent
// Dieselben Angriffe als Antwort des Modells, als Eingabe des Nutzers und als gespeicherte Abfrage: überall `Query rejected`,
// kein Ergebnis, Crawl unverändert.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn attacks_are_rejected_on_every_way() {
    let _s = serial().await;
    let attacks = [
        "DELETE FROM q_urls",
        "SELECT 1; DELETE FROM urls",
        "SELECT * FROM urls",
        "WITH q_urls AS (SELECT * FROM urls) SELECT * FROM q_urls",
        "SELECT * FROM (SELECT * FROM crawl_meta) AS q_urls",
        "SELECT * FROM q_page_html",
        "PRAGMA writable_schema=1",
        "ATTACH DATABASE ':memory:' AS x",
        "SELECT load_extension('x')",
        "SELECT * FROM pragma_table_info('urls')",
    ];
    let ids: Vec<String> = (0..attacks.len()).map(|i| format!("x{i}")).collect();
    let answers: Vec<(&str, Value)> = ids
        .iter()
        .zip(attacks)
        .map(|(id, a)| (id.as_str(), sql(a)))
        .collect();
    let b = Bench::simple(3, &answers).await;
    let count = || q_i64(&b.path, "SELECT count(*) FROM urls");
    let before = count();
    let rejected = |e: &Value| {
        e["kind"] == json!("rejected")
            && e["message"]
                .as_str()
                .is_some_and(|m| m.starts_with("Query rejected: "))
    };
    let mut holes = Vec::new();
    for (id, attack) in ids.iter().zip(attacks) {
        let v = b
            .ask(id, json!({ "confirm": false, "rounds": 0 }))
            .await
            .unwrap();
        if !v["result"].is_null() || !rejected(&attempts(&v)[0]["error"]) {
            holes.push(format!("Modell: {attack}: {v}"));
        }
        let v = b.execute(attack).await;
        if !v["result"].is_null() || !rejected(&v["error"]) {
            holes.push(format!("Nutzer: {attack}: {v}"));
        }
        call(
            b.app(),
            "ai.askSave",
            json!({ "name": id, "question": "", "sql": attack }),
        )
        .await;
    }
    let saved = call(b.app(), "ai.askQueries", Value::Null).await["saved"].clone();
    let saved = saved.as_array().unwrap();
    assert_eq!(saved.len(), attacks.len());
    for q in saved {
        let v = b.execute(q["sql"].as_str().unwrap()).await;
        if !v["result"].is_null() || !rejected(&v["error"]) {
            holes.push(format!("Gespeichert: {q}: {v}"));
        }
    }
    assert!(holes.is_empty(), "{}", holes.join("\n"));
    assert_eq!(count(), before);
    assert_eq!(b.ai.posts(), attacks.len());
}

// spec: AI-102
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn limits_are_checked_and_the_notice_arrives() {
    let _s = serial().await;
    let b = Bench::simple(2, &[("a", sql(ADDRESSES))]).await;
    for (t, r) in [(0, 1_000), (121, 1_000), (10, 99), (10, 1_000_001)] {
        let limits = json!({ "sql": "SELECT 1", "timeoutSecs": t, "rowLimit": r });
        assert!(
            try_call(b.app(), "ai.askExecute", limits).await.is_err(),
            "{t}/{r}"
        );
        let v = b.ask("a", json!({ "timeoutSecs": t, "rowLimit": r })).await;
        assert!(v.is_err(), "{t}/{r}: {v:?}");
    }
    assert!(b.ask("a", json!({ "rounds": 3 })).await.is_err());
    assert_eq!(b.ai.posts(), 0, "vor dem Senden geprüft");
    let numbers = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 250) SELECT i FROM n";
    let v = call(
        b.app(),
        "ai.askExecute",
        json!({ "sql": numbers, "rowLimit": 100 }),
    )
    .await;
    assert_eq!(v["result"]["total"], json!(100));
    assert_eq!(v["result"]["notice"], json!("Result truncated to 100 rows"));
    assert_eq!(b.rows(&v["result"]).await.len(), 100);
}

// ---------------------------------------------------------------------------------------------------------------
// Korrekturrunden

/// Scheitert an einer unbekannten Spalte (Beispiel aus AI-104); die nächste Antwort hat die ID `next`.
fn unknown_column(next: &str) -> Value {
    sql(&format!(
        "SELECT q_urls.titel, 'MOCK-ID:v02t-{next}' AS m FROM q_urls"
    ))
}

// spec: AI-104
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_correction_by_default_none_at_zero_and_two_at_most() {
    let _s = serial().await;
    let b = Bench::simple(
        3,
        &[
            ("falsch", unknown_column("gut")),
            ("gut", sql(ADDRESSES)),
            ("null", unknown_column("gut")),
            ("immer", unknown_column("immer")),
            ("immer2", unknown_column("immer2")),
        ],
    )
    .await;
    let v = b.ask("falsch", json!({ "confirm": false })).await.unwrap();
    assert_eq!(b.ai.posts(), 2, "{v}");
    let steps = attempts(&v);
    assert_eq!(steps.len(), 2, "Verlauf zeigt beide Versionen: {v}");
    assert!(steps[0]["sql"].as_str().unwrap().contains("titel"));
    assert!(steps[0]["error"]["message"]
        .as_str()
        .unwrap()
        .contains("titel"));
    assert_eq!(steps[1]["sql"], json!(ADDRESSES));
    assert_eq!(v["result"]["total"], json!(3));
    let second = b.ai.bodies()[1].to_string();
    assert!(
        second.contains("no such column") && second.contains("q_urls.titel"),
        "Abfrage und Fehler gehen zurück: {second}"
    );
    assert_eq!(b.logged(), 2, "beide Requests im Protokoll");

    let v = b
        .ask("null", json!({ "confirm": false, "rounds": 0 }))
        .await
        .unwrap();
    assert_eq!(b.ai.posts(), 3);
    assert_eq!((attempts(&v).len(), &v["result"]), (1, &Value::Null));
    assert_eq!(attempts(&v)[0]["error"]["kind"], json!("sql"));

    let v = b.ask("immer", json!({ "confirm": false })).await.unwrap();
    assert_eq!(b.ai.posts(), 5, "Standard: eine Runde, dann Schluss: {v}");
    assert!(v["result"].is_null());
    let v = b
        .ask("immer2", json!({ "confirm": false, "rounds": 2 }))
        .await
        .unwrap();
    assert_eq!(b.ai.posts(), 8, "zwei Runden: {v}");
    assert!(v["result"].is_null());
    assert_no_content(&b.ai);
}

// spec: AI-104
// spec: AI-103
// acceptance: independent
// Mit Bestätigung läuft die Ausführung getrennt: Erst „Ausführen“ zeigt den Fehler, die Korrektur wartet wieder. Wiederholtes
// Anfordern über die Rundenzahl hinaus sendet nichts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn corrections_wait_for_confirmation_and_cannot_be_repeated() {
    let _s = serial().await;
    let b = Bench::simple(
        3,
        &[("falsch", unknown_column("gut")), ("gut", sql(ADDRESSES))],
    )
    .await;
    let early = b.ask("falsch", json!({ "correct": true })).await;
    assert!(early.is_err(), "nichts zu korrigieren: {early:?}");
    assert_eq!(b.ai.posts(), 0);
    let v = b.ask("falsch", json!({})).await.unwrap();
    assert_eq!(b.ai.posts(), 1);
    let run = b.execute(attempts(&v)[0]["sql"].as_str().unwrap()).await;
    assert_eq!(run["error"]["kind"], json!("sql"));
    assert_eq!(run["canCorrect"], json!(true));
    let v = b.ask("falsch", json!({ "correct": true })).await.unwrap();
    assert_eq!(b.ai.posts(), 2);
    let last = attempts(&v).last().unwrap();
    assert_eq!(last["sql"], json!(ADDRESSES));
    assert!(v["result"].is_null(), "wartet auf „Ausführen“: {v}");
    let more = b.ask("falsch", json!({ "correct": true })).await;
    assert!(more.is_err(), "Runden verbraucht: {more:?}");
    assert_eq!(b.ai.posts(), 2);
}

// spec: AI-104
// spec: AI-102
// acceptance: independent
// Schreibversuch des Modells, „Vor Ausführung bestätigen“ aus: Die Ablehnung geht zurück, die Abfrage läuft nie von selbst.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_attempt_is_reported_back_and_nothing_runs_by_itself() {
    let _s = serial().await;
    let b = Bench::simple(
        3,
        &[
            (
                "boese",
                sql("DELETE FROM q_urls WHERE address <> 'MOCK-ID:v02t-danach'"),
            ),
            ("danach", sql(ADDRESSES)),
        ],
    )
    .await;
    let before = q_i64(&b.path, "SELECT count(*) FROM urls");
    let v = b.ask("boese", json!({ "confirm": false })).await.unwrap();
    assert_eq!(b.ai.posts(), 2, "Ablehnung wird zurückgemeldet: {v}");
    assert_eq!(attempts(&v)[0]["error"]["kind"], json!("rejected"));
    assert!(b.ai.bodies()[1].to_string().contains("Query rejected"));
    assert!(
        v["result"].is_null(),
        "nach einem Schreibversuch entscheidet der Nutzer: {v}"
    );
    assert_eq!(q_i64(&b.path, "SELECT count(*) FROM urls"), before);
}

// ---------------------------------------------------------------------------------------------------------------
// Budget und Kosten

// spec: AI-013
// spec: AI-012
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn budget_zero_and_the_cost_threshold_stop_before_sending() {
    let _s = serial().await;
    let answers = [("a", sql(ADDRESSES))];
    let b = Bench::new(2, &answers, |_| {}, |c| c.ai.budget.crawl = MicroUsd(0)).await;
    b.agree(false).await;
    let e = b.ask("a", json!({ "confirmed": true })).await.unwrap_err();
    assert!(format!("{e:?}").contains("Budget exceeded"), "{e:?}");
    assert_eq!(b.ai.posts(), 0, "Crawl-Budget 0");
    // Ohne KI bleibt alles nutzbar.
    assert_eq!(b.execute(ADDRESSES).await["result"]["total"], json!(2));

    // Teilbudget der Aufgabe (AI-013): kleiner als jede Reservierung.
    let b = Bench::new(
        2,
        &answers,
        |_| {},
        |c| {
            c.ai.budget
                .tasks
                .entry("ai".into())
                .or_default()
                .insert("ask-sql".into(), MicroUsd(1));
        },
    )
    .await;
    b.agree(false).await;
    let e = b.ask("a", json!({ "confirmed": true })).await.unwrap_err();
    assert!(format!("{e:?}").contains("Budget exceeded"), "{e:?}");
    assert_eq!(b.ai.posts(), 0, "Teilbudget ask-sql");

    let low = |s: &mut AppSettings| s.ai_app.confirmation_threshold = MicroUsd(1);
    let b = Bench::new(2, &answers, low, |_| {}).await;
    b.agree(false).await;
    let e = b.ask("a", json!({})).await.unwrap_err();
    assert_eq!(b.ai.posts(), 0, "über der Schwelle ohne Bestätigung: {e:?}");
    b.ask("a", json!({ "confirmed": true })).await.unwrap();
    assert_eq!(b.ai.posts(), 1);
}

// spec: AI-101
// spec: AI-013
// acceptance: independent
// AI-101 nennt „Modell (Aufgabe `ask-sql`)“ als Einstellung, AI-013 Teilbudgets je Aufgabentyp: Modellwahl und Teilbudgets
// bieten nur Aufgaben an, für die `task_offered` gilt.
#[test]
fn model_choice_and_task_budget_offer_ask_sql() {
    assert!(os_model::config::task_offered("ask-sql"));
}

// ---------------------------------------------------------------------------------------------------------------
// Verlauf und gespeicherte Abfragen

// spec: AI-105
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_history_keeps_the_last_fifty_questions_with_their_sql() {
    let _s = serial().await;
    let b = Bench::simple(2, &[("a", sql(ADDRESSES))]).await;
    for i in 1..=52 {
        outcome(
            b.app(),
            "ai.askRun",
            json!({ "question": format!("Frage Nr. {i} MOCK-ID:v02t-a") }),
        )
        .await
        .unwrap();
    }
    let v = call(b.app(), "ai.askQueries", Value::Null).await;
    let history = v["history"].as_array().unwrap();
    assert_eq!(history.len(), 50);
    assert_eq!(
        history[0]["question"],
        json!("Frage Nr. 52 MOCK-ID:v02t-a"),
        "jüngste zuerst"
    );
    assert_eq!(history[49]["question"], json!("Frage Nr. 3 MOCK-ID:v02t-a"));
    assert!(history.iter().all(|h| h["sql"] == json!(ADDRESSES)));
    assert_eq!(v["saved"], json!([]), "Verlauf ist nicht gespeichert");
}

// spec: AI-105
// acceptance: independent
// Gespeichert in der Crawl-Datei: nach Schließen und Öffnen vorhanden, ohne Anbieter ausführbar, löschbar.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn saved_queries_survive_reopening_and_need_no_provider() {
    let _s = serial().await;
    let b = Bench::new(3, &[], |_| {}, |_| {}).await;
    let name = "Seiten „ohne“ H1'; DROP TABLE ai_queries; --";
    for (n, q) in [(name, ADDRESSES), ("Zweite", "SELECT 1 AS a")] {
        call(
            b.app(),
            "ai.askSave",
            json!({ "name": n, "question": "Q", "sql": q }),
        )
        .await;
    }
    for bad in ["", "   "] {
        let save = json!({ "name": bad, "question": "", "sql": "SELECT 1" });
        assert!(
            try_call(b.app(), "ai.askSave", save).await.is_err(),
            "leerer Name"
        );
    }
    call(b.app(), "crawl.clear", Value::Null).await;
    acceptance_d05_support::open(b.app(), &b.path).await;
    let v = call(b.app(), "ai.askQueries", Value::Null).await;
    let saved = v["saved"].as_array().unwrap();
    assert_eq!(saved.len(), 2, "{v}");
    let q = saved.iter().find(|q| q["name"] == json!(name)).unwrap();
    assert_eq!(q["sql"], json!(ADDRESSES));
    let run = b.execute(q["sql"].as_str().unwrap()).await;
    assert_eq!(run["result"]["total"], json!(3));
    call(b.app(), "ai.askDelete", json!({ "id": q["id"] })).await;
    let v = call(b.app(), "ai.askQueries", Value::Null).await;
    assert_eq!(v["saved"].as_array().unwrap().len(), 1);
    assert_eq!(v["saved"][0]["name"], json!("Zweite"));
    assert_eq!(b.ai.posts(), 0);
}

// ---------------------------------------------------------------------------------------------------------------
// Filteransicht

async fn filtered(b: &Bench, filter: &Value) -> BTreeSet<String> {
    let spec = json!({
        "kind": "tab", "tab": filter["tab"], "filter": "All", "sort": [], "segment": null, "compare": null,
        "search": { "kind": "rules", "tree": filter["tree"], "caseSensitive": true },
    });
    let open = json!({ "spec": spec, "columns": ["Address"] });
    let mut h = call(b.app(), "view.open", open.clone()).await;
    for _ in 0..5 {
        if h["state"] != "building" {
            break;
        }
        if let Some(op) = h["op"]["opId"].as_str() {
            let _ = acceptance_d05_support::wait_op(b.app(), op).await;
        }
        h = call(b.app(), "view.open", open.clone()).await;
    }
    let rows = call(
        b.app(),
        "view.rows",
        json!({"viewId": h["viewId"], "version": h["version"], "offset": 0, "limit": 500, "columns": ["Address"]}),
    )
    .await;
    let cells = rows["cells"].as_array().unwrap();
    let set: BTreeSet<String> = cells
        .iter()
        .map(|r| r[0].as_str().unwrap().to_string())
        .collect();
    assert_eq!(set.len(), cells.len(), "doppelte Zeilen");
    set
}

// spec: AI-103
// acceptance: independent
// 37 Adressen → genau diese 37 Zeilen im Internal-Tab, obwohl weitere Adressen sie als Teil enthalten oder als regulärer
// Ausdruck träfen. Ohne Spalte `address` keine Filteransicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_filter_view_shows_exactly_the_addresses_of_the_result() {
    let _s = serial().await;
    let mut all = pages(36);
    // Punkt, Plus und Klammern sind in regulären Ausdrücken Sonderzeichen.
    all.push(("/mark-adresse.x+(1)/".into(), page("Sonder", "", "")));
    for decoy in [
        "/mark-adresse-01/tiefer/",
        "/vor/mark-adresse-02/",
        "/mark-adressezx+(1)/",
        "/mark-adresse.xx(1)/",
    ] {
        all.push((decoy.into(), page("Fremd", "", "")));
    }
    let b = Bench::with_pages(&all, &[], |_| {}, |_| {}).await;
    let wanted = "SELECT address, title_1 FROM q_urls WHERE is_internal = 1 AND (title_1 LIKE 'MARK-TITEL%' OR title_1 = 'Sonder')";
    let v = b.execute(wanted).await;
    let result = v["result"].clone();
    assert_eq!(
        (&result["total"], &result["hasAddress"]),
        (&json!(37), &json!(true)),
        "{v}"
    );
    let expected: BTreeSet<String> = first(&b.rows(&result).await).into_iter().collect();
    let filter = call(
        b.app(),
        "ai.askFilter",
        json!({ "resultId": result["resultId"] }),
    )
    .await;
    assert_eq!(filter["tab"], json!("Internal"));
    assert_eq!(filter["addresses"], json!(37));
    assert_eq!(filtered(&b, &filter).await, expected);

    let v = b.execute("SELECT title_1, status_code FROM q_urls").await;
    assert_eq!(v["result"]["hasAddress"], json!(false));
    let id = json!({ "resultId": v["result"]["resultId"] });
    assert!(try_call(b.app(), "ai.askFilter", id).await.is_err());
    // Ein ersetztes Ergebnis ist weg, statt still ein anderes zu filtern.
    let old = json!({ "resultId": result["resultId"] });
    assert!(try_call(b.app(), "ai.askFilter", old).await.is_err());
}

// spec: AI-103
// acceptance: independent
// Fremde Werte in der Spalte `address` (das Modell wählt sie frei) treffen höchstens gleichlautende Adressen, nie alle Zeilen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invented_addresses_do_not_widen_the_filter() {
    let _s = serial().await;
    let b = Bench::new(3, &[], |_| {}, |_| {}).await;
    for value in [
        ".*",
        "|",
        "^",
        "\\E.*\\Q",
        "http://ai.test/|.*",
        "%",
        "*",
        "(",
    ] {
        let sql = format!(
            "SELECT '{value}' AS address UNION ALL SELECT 'http://ai.test/mark-adresse-01/'"
        );
        let v = b.execute(&sql).await;
        let id = json!({ "resultId": v["result"]["resultId"] });
        let filter = call(b.app(), "ai.askFilter", id).await;
        assert_eq!(
            filtered(&b, &filter).await,
            BTreeSet::from(["http://ai.test/mark-adresse-01/".to_string()]),
            "{value}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Export

/// Texte und Zahl der Formeln einer XLSX-Datei, dazu der Name des Blatts.
fn workbook(path: &Path) -> (String, usize, String) {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let (mut strings, mut formulas, mut book) = (String::new(), 0, String::new());
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        let mut xml = String::new();
        if !name.ends_with(".xml") || f.read_to_string(&mut xml).is_err() {
            continue;
        }
        if name.starts_with("xl/worksheets/") {
            formulas += xml.matches("<f>").count() + xml.matches("<f ").count();
        }
        if name == "xl/workbook.xml" {
            book = xml;
        } else if name.starts_with("xl/worksheets/") || name.contains("sharedStrings") {
            strings.push_str(&xml);
        }
    }
    (strings, formulas, book)
}

async fn export(b: &Bench, file: &Path, format: &str) {
    outcome(
        b.app(),
        "export.sidebar",
        json!({ "which": "askCrawl", "path": file, "format": format }),
    )
    .await
    .unwrap_or_else(|e| panic!("{format}: {e:?}"));
}

// spec: AI-103
// spec: OUT-016
// acceptance: independent
// Title und berechnete Werte, die mit = + - @ beginnen: in der CSV maskiert, in der XLSX Text und nie eine Formel; Zahlen
// bleiben Zahlen. Exportiert wird das ganze Ergebnis, nicht nur die gezeigte Seite.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn formulas_in_cells_stay_text_in_csv_and_xlsx() {
    let _s = serial().await;
    let evil = "=HYPERLINK(&quot;http://boese.test&quot;;&quot;Klick&quot;)";
    let pages: Pages = vec![("/f/".into(), page(evil, "<h1>+1+1</h1>", ""))];
    let b = Bench::with_pages(&pages, &[], |_| {}, |_| {}).await;
    let sql = "SELECT title_1, h1_1, '@SUM(A1)' AS a, '-2+3' AS m, -5 AS zahl, 'x=1' AS \"=kopf\" FROM q_urls WHERE address LIKE '%/f/'";
    let v = b.execute(sql).await;
    assert_eq!(v["result"]["total"], json!(1), "{v}");
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("a.csv");
    export(&b, &csv, "csv").await;
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(text.contains("'=HYPERLINK("), "{text}");
    for masked in ["'+1+1", "'@SUM(A1)", "'-2+3"] {
        assert!(text.contains(masked), "{masked}: {text}");
    }
    assert!(!text.contains("'-5"), "Zahlen unverändert: {text}");
    assert!(!text.contains("'x=1"), "{text}");
    assert!(
        !text
            .lines()
            .next()
            .unwrap()
            .split(',')
            .any(|c| c.trim_matches(['"', '\u{feff}']).starts_with('=')),
        "Spaltenname als Formel: {text}"
    );
    let xlsx = dir.path().join("a.xlsx");
    export(&b, &xlsx, "xlsx").await;
    let (strings, formulas, _) = workbook(&xlsx);
    assert_eq!(formulas, 0);
    assert!(strings.contains("=HYPERLINK(") && !strings.contains("'=HYPERLINK("));
    assert!(strings.contains("@SUM(A1)") && !strings.contains("'@SUM(A1)"));

    let numbers = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1500) SELECT i FROM n";
    b.execute(numbers).await;
    export(&b, &csv, "csv").await;
    let lines = std::fs::read_to_string(&csv).unwrap().lines().count();
    assert_eq!(lines, 1_501, "Kopf und alle Zeilen");
}

// spec: AI-103
// acceptance: independent
// Exportname „Ask the Crawl – <Name>“; Namen mit Zeichen, die Excel in Blattnamen verbietet, brechen den Export nicht ab.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_export_carries_its_name_and_survives_odd_names() {
    let _s = serial().await;
    let b = Bench::new(2, &[], |_| {}, |_| {}).await;
    let dir = tempfile::tempdir().unwrap();
    for (n, name) in [
        "Ohne H1",
        "Welche Seiten [a/b]: alt*neu? \\ ' <x> & \"y\"",
        "Eine sehr lange Frage, die weit über einunddreißig Zeichen hinausgeht",
        "",
    ]
    .iter()
    .enumerate()
    {
        let args = json!({ "sql": "SELECT 1 AS a", "name": name });
        call(b.app(), "ai.askExecute", args).await;
        let file = dir.path().join(format!("n{n}.xlsx"));
        export(&b, &file, "xlsx").await;
        let (_, _, book) = workbook(&file);
        assert!(book.contains("name=\"Ask the Crawl"), "{name}: {book}");
        if n == 0 {
            assert!(book.contains("Ask the Crawl – Ohne H1"), "{book}");
        }
    }
}

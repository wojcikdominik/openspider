//! Unabhängige Abnahme M4-U02 (os-app, Commands): Ansicht „KI-Protokoll“ (`ai.costLog`), Cache übernehmen
//! (`ai.cacheImport`) und Cache leeren (`ai.cacheClear`).
//!
//! Soll ausschließlich aus 08 AI-014 („Eingaben/Konfiguration“, Ausgabe, Kriterien, Nachträge 24.11., 26.11. und
//! 28.11.2026), AI-015 (Kriterium „nur gelesen, byte-identisch“, Nachtrag 28.11.2026), AI-020 (fremder Writer,
//! unterbrochener Crawl) und 05 UI-004 (Nachträge 29.11.2026, Schalter „KI (Vorschau)“) sowie den Kriterien (1)–(6) des
//! Pakets M4-U02 in `docs/plan/M4-packages.json`. Die Protokollzeilen schreibt der Test über den echten Schreibweg des Kerns
//! (`os_ai::cost::detailed_request_record` bzw. `cache_hit_record` → `os_store::ai::requests::insert_with_details`) in eine
//! echte Crawl-Datei; die Erwartungen (Summen, Filter) rechnet der Test unabhängig aus seiner eigenen Zeilenliste (Preise
//! je 1 Mio. Tokens = µUSD je Token). Läufe gegen den ai-mock stehen in `acceptance_u02_run.rs`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod ai_log_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ai_log_support::{app, call, open_in};
use os_ai::adapters::openrouter::ReportedCost;
use os_ai::cost::{
    cache_hit_record, detailed_request_record, LogContext, OutcomeDetails, PriceSource, Rates,
    RequestOutcome, UsageReport,
};
use os_ai::provider::Usage;
use os_app::{App, CmdError};
use os_model::ai::AiStatus;
use os_model::budget::MicroUsd;
use os_model::time::{IdSource, SeededIds};
use os_model::{Clock, CrawlConfig, CrawlMode, SystemClock, Timestamp};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use serde_json::{json, Value};

/// Spalten der Ansicht bzw. des Exports `AI:Request Log` laut 08 AI-014 „Ausgabe“ mit den Nachträgen 24.11.2026
/// (`Reasoning Level` nach `Endpoint`, `Reasoning Tokens` nach `Output Tokens`, `Computed Cost (USD)` nach `Cost (USD)`)
/// und 26.11.2026 (`Refusal Reason` nach `Error Code` und vor `Duration ms`, `Flags` als letzte Spalte nach `Retries`).
const SPEC_COLUMNS: [&str; 31] = [
    "Timestamp",
    "Run",
    "Task",
    "Provider",
    "Model",
    "Endpoint",
    "Reasoning Level",
    "Address",
    "Question/Prompt Version",
    "Input Tokens",
    "Cached Input Tokens",
    "Cache Write Tokens",
    "Output Tokens",
    "Reasoning Tokens",
    "Images",
    "Token Cost (USD)",
    "Fixed Fees (USD)",
    "Regional Uplift (USD)",
    "Cost (USD)",
    "Computed Cost (USD)",
    "Price Source",
    "Batch",
    "Cache Hit",
    "Status",
    "HTTP Status",
    "Error Code",
    "Refusal Reason",
    "Duration ms",
    "Provider Request ID",
    "Retries",
    "Flags",
];

/// Modell-ID mit Sonderzeichen (Schrägstrich, Punkt, Doppelpunkt, Leerzeichen, Umlaut, SQL-Platzhalter `%` und `_`).
const ODD_MODEL: &str = "openrouter/anthropic/claude-3.5:beta ü%_";

const FOREIGN_PID: &str = "4294967294";

// ---------------------------------------------------------------------------------------------------------------------
// Zeilen und Erwartungen (Orakel des Tests)

#[derive(Clone, Debug)]
enum Kind {
    /// Antwort mit `usage`; Kosten = Tokens × Preis.
    Ok {
        input: u64,
        output: u64,
        reasoning: Option<u64>,
    },
    /// Antwort mit `usage` und vom Anbieter gemeldeten Ist-Kosten (`Price Source = reported`).
    Reported { input: u64, output: u64, micro: u64 },
    /// Endgültiger HTTP-Fehler ohne `usage` nach `retries` Wiederholungen: Kosten 0.
    Fail { code: u16, retries: u32 },
    /// Cache-Treffer: keine Tokens, Kosten 0.
    Hit,
}

#[derive(Clone, Debug)]
struct Row {
    ts: String,
    task: &'static str,
    provider: &'static str,
    model: &'static str,
    endpoint: &'static str,
    url: Option<i64>,
    kind: Kind,
}

/// Preise je 1 Mio. Tokens (USD) = µUSD je Token: `mock-claude` 1/5 (08 Konventionen), `mock-gpt` 2/8, sonst 3/15.
fn price(model: &str) -> (u64, u64) {
    match model {
        "mock-claude" => (1, 5),
        "mock-gpt" => (2, 8),
        _ => (3, 15),
    }
}

impl Row {
    fn new(
        ts: &str,
        task: &'static str,
        provider: &'static str,
        model: &'static str,
        url: Option<i64>,
        kind: Kind,
    ) -> Row {
        let endpoint = match provider {
            "anthropic" => "messages",
            "openai" => "responses",
            _ => "chat-completions",
        };
        Row {
            ts: ts.to_string(),
            task,
            provider,
            model,
            endpoint,
            url,
            kind,
        }
    }
    fn input(&self) -> u64 {
        match self.kind {
            Kind::Ok { input, .. } | Kind::Reported { input, .. } => input,
            _ => 0,
        }
    }
    fn output(&self) -> u64 {
        match self.kind {
            Kind::Ok { output, .. } | Kind::Reported { output, .. } => output,
            _ => 0,
        }
    }
    fn reasoning(&self) -> u64 {
        match self.kind {
            Kind::Ok { reasoning, .. } => reasoning.unwrap_or(0),
            _ => 0,
        }
    }
    fn cost(&self) -> u64 {
        let (pi, po) = price(self.model);
        match self.kind {
            Kind::Ok { input, output, .. } => input * pi + output * po,
            Kind::Reported { micro, .. } => micro,
            Kind::Fail { .. } | Kind::Hit => 0,
        }
    }
    fn status(&self) -> String {
        match self.kind {
            Kind::Ok { .. } | Kind::Reported { .. } => "Success".into(),
            Kind::Fail { code, .. } => format!("Error: {code} Internal Server Error"),
            Kind::Hit => "Success (cached)".into(),
        }
    }
    fn day(&self) -> &str {
        &self.ts[..10]
    }
}

/// Summen einer Gruppe bzw. aller Zeilen (Orakel).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Sum {
    rows: u64,
    input: u64,
    output: u64,
    reasoning: u64,
    cost: u64,
}

impl Sum {
    fn add(&mut self, r: &Row) {
        self.rows += 1;
        self.input += r.input();
        self.output += r.output();
        self.reasoning += r.reasoning();
        self.cost += r.cost();
    }
    fn of(v: &Value) -> Sum {
        Sum {
            rows: v["requests"].as_u64().unwrap(),
            input: v["inputTokens"].as_u64().unwrap(),
            output: v["outputTokens"].as_u64().unwrap(),
            reasoning: v["reasoningTokens"].as_u64().unwrap(),
            cost: v["costMicroUsd"].as_u64().unwrap(),
        }
    }
}

fn expected_groups<'a>(rows: impl Iterator<Item = &'a Row>) -> BTreeMap<(String, String), Sum> {
    let mut m: BTreeMap<(String, String), Sum> = BTreeMap::new();
    for r in rows {
        m.entry((r.task.to_string(), r.model.to_string()))
            .or_default()
            .add(r);
    }
    m
}

fn view_groups(view: &Value) -> BTreeMap<(String, String), Sum> {
    view["totals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            (
                (
                    g["task"].as_str().unwrap().to_string(),
                    g["model"].as_str().unwrap().to_string(),
                ),
                Sum::of(g),
            )
        })
        .collect()
}

/// Gemischtes Protokoll: zwei Anbieter-Aufgaben plus Embeddings, drei Modelle (eins mit Sonderzeichen), Erfolg, Fehler mit
/// Wiederholungen, Cache-Treffer, gemeldete statt berechneter Kosten; Zeitstempel in der Datenbankform des Kerns
/// (`Timestamp::to_db`, Millisekunden, UTC) an Tagesgrenzen.
fn mixed() -> Vec<Row> {
    use Kind::*;
    vec![
        Row::new(
            "2026-11-24T10:00:00.000Z",
            "decision",
            "anthropic",
            "mock-claude",
            Some(1),
            Ok {
                input: 1000,
                output: 200,
                reasoning: None,
            },
        ),
        Row::new(
            "2026-11-24T23:59:59.999Z",
            "decision",
            "anthropic",
            "mock-claude",
            Some(2),
            Ok {
                input: 1000,
                output: 200,
                reasoning: None,
            },
        ),
        Row::new(
            "2026-11-25T00:00:00.000Z",
            "suggest-title",
            "openai",
            "mock-gpt",
            Some(1),
            Ok {
                input: 2000,
                output: 300,
                reasoning: Some(100),
            },
        ),
        Row::new(
            "2026-11-25T08:00:00.000Z",
            "suggest-title",
            "openai",
            "mock-gpt",
            Some(4),
            Fail {
                code: 500,
                retries: 5,
            },
        ),
        Row::new(
            "2026-11-25T09:30:00.250Z",
            "decision",
            "openrouter",
            ODD_MODEL,
            Some(3),
            Reported {
                input: 1500,
                output: 100,
                micro: 7_777,
            },
        ),
        Row::new(
            "2026-11-25T23:59:59.999Z",
            "decision",
            "anthropic",
            "mock-claude",
            Some(1),
            Hit,
        ),
        Row::new(
            "2026-11-26T00:00:00.000Z",
            "embedding",
            "openai",
            "mock-gpt",
            None,
            Ok {
                input: 123,
                output: 0,
                reasoning: None,
            },
        ),
        Row::new(
            "2026-11-26T12:00:00.000Z",
            "suggest-title",
            "openai",
            "mock-gpt",
            Some(2),
            Reported {
                input: 500,
                output: 50,
                micro: 1,
            },
        ),
        Row::new(
            "2026-11-26T12:00:01.000Z",
            "decision",
            "openrouter",
            ODD_MODEL,
            Some(4),
            Ok {
                input: 10,
                output: 10,
                reasoning: None,
            },
        ),
    ]
}

fn three(reasoning: Option<u64>) -> Vec<Row> {
    (0..3)
        .map(|i| {
            Row::new(
                &format!("2026-11-24T10:00:0{i}.000Z"),
                if reasoning.is_some() {
                    "suggest-title"
                } else {
                    "decision"
                },
                "anthropic",
                "mock-claude",
                Some(i + 1),
                Kind::Ok {
                    input: 1000,
                    output: 200,
                    reasoning,
                },
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// Crawl-Datei

/// Neue, abgeschlossene Crawl-Datei mit KI-Lauf 1 und den URLs 1–4, ohne Protokollzeilen.
fn blank_crawl(dir: &Path, name: &str, seed: u64) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    let created = Timestamp::from_db("2026-11-24T09:58:00.000Z").unwrap();
    let init = CrawlInit {
        crawl_id: SeededIds::new(seed).new_crawl_id(created),
        mode: CrawlMode::Spider,
        start_url: Some("http://ai.test:8080/".into()),
        list_source: None,
        project: "U02-Abnahme".into(),
        name: name.into(),
        config: CrawlConfig::default(),
        created_at: created,
    };
    let f = CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap();
    f.conn()
        .execute(
            "INSERT INTO ai_runs(id, started_at, config_json) VALUES(1, '2026-11-24T09:59:00.000Z', '{}')",
            [],
        )
        .unwrap();
    for i in 1..=4i64 {
        let a = format!("http://ai.test:8080/p{i}/");
        f.conn()
            .execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length)
                 VALUES(?1, ?2, ?2, 'http://ai.test:8080', 1, 'Done', 'Seed', 1, ?3)",
                rusqlite::params![i, a, a.len() as i64],
            )
            .unwrap();
    }
    f.set_meta("state", "Completed").unwrap();
    f.checkpoint_and_truncate().unwrap();
    drop(f);
    path
}

fn insert(f: &CrawlFile, r: &Row) {
    let ctx = LogContext {
        run_id: 1,
        timestamp: r.ts.clone(),
        task: r.task.into(),
        provider: r.provider.into(),
        model: r.model.into(),
        endpoint: r.endpoint.into(),
        url_id: r.url,
        definition_version: Some("acc-u02@1".into()),
        batch_id: None,
        redactions: 0,
    };
    if let Kind::Hit = r.kind {
        let rec = cache_hit_record(&ctx, PriceSource::Table, 0);
        os_store::ai::requests::insert(f.conn(), &rec).unwrap();
        return;
    }
    let (pi, po) = price(r.model);
    let rates = Rates::per_million(&pi.to_string(), &po.to_string(), PriceSource::Table).unwrap();
    let usage = Usage {
        input_tokens: Some(r.input()),
        output_tokens: Some(r.output()),
        cached_input_tokens: None,
        cache_write_tokens: None,
        reasoning_tokens: match r.kind {
            Kind::Ok { reasoning, .. } => reasoning,
            _ => None,
        },
    };
    let mut outcome = RequestOutcome::success(usage, 0, 25);
    let mut reported = None;
    match r.kind {
        Kind::Fail { code, retries } => {
            outcome.status = AiStatus::HttpError {
                code,
                message: "Internal Server Error".into(),
            };
            outcome.usage = UsageReport::NoResponse;
            outcome.http_status = Some(code);
            outcome.retries = retries;
        }
        Kind::Reported { micro, .. } => {
            reported = Some(ReportedCost {
                cost_micro_usd: Some(micro),
                upstream_inference_cost_micro_usd: Some(micro),
                is_byok: Some(false),
            });
        }
        _ => {}
    }
    let logged = detailed_request_record(
        &ctx,
        &rates,
        MicroUsd(100_000),
        &outcome,
        &OutcomeDetails {
            reasoning: None,
            reported_cost: reported,
            estimated_output_tokens: None,
        },
    );
    assert_eq!(
        logged.record.cost.0,
        r.cost(),
        "Orakel und Kern rechnen die Zeile gleich: {r:?}"
    );
    os_store::ai::requests::insert_with_details(f.conn(), &logged.record, &logged.details).unwrap();
}

fn write_rows(path: &Path, rows: &[Row]) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    f.conn().execute_batch("BEGIN").unwrap();
    for r in rows {
        insert(&f, r);
    }
    f.conn().execute_batch("COMMIT").unwrap();
    f.checkpoint_and_truncate().unwrap();
}

/// Cache-Einträge (`definition_id`, Status) direkt in `ai_cache`.
fn put_cache(path: &Path, entries: &[(&str, &str)], salt: u64) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    for (i, (def, status)) in entries.iter().enumerate() {
        os_store::ai::cache::put(
            f.conn(),
            &os_store::ai::cache::CacheRow {
                cache_key: format!("{:064x}", salt * 1000 + i as u64 + 1),
                provider: "anthropic".into(),
                model: "mock-claude".into(),
                endpoint: "https://api.anthropic.com".into(),
                definition_id: def.to_string(),
                definition_version: "1".into(),
                input_hash: format!("{:064x}", salt * 1000 + 500 + i as u64),
                params_hash: format!("{:064x}", 0),
                result_json: json!({"answer": format!("{def}-{i}")}).to_string(),
                status: status.to_string(),
                created_at: "2026-11-24T10:00:00.000Z".into(),
            },
        )
        .unwrap();
    }
    f.checkpoint_and_truncate().unwrap();
}

fn cache_rows(path: &Path) -> BTreeMap<String, u64> {
    let f = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut st = f
        .conn()
        .prepare("SELECT definition_id, count(*) FROM ai_cache GROUP BY definition_id")
        .unwrap();
    let rows = st
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64))
        })
        .unwrap()
        .collect::<Result<BTreeMap<_, _>, _>>()
        .unwrap();
    rows
}

fn set_meta(path: &Path, pairs: &[(&str, String)]) {
    let f = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    for (k, v) in pairs {
        f.set_meta(k, v).unwrap();
    }
    f.checkpoint_and_truncate().unwrap();
}

fn now_minus(ms: i64) -> String {
    Timestamp::from_unix_millis(SystemClock.now().unix_millis() - ms).to_db()
}

/// Inhalt der Hauptdatei und der Begleitdateien (`-wal`, `-shm`, `-journal`; `None` = nicht vorhanden).
fn file_state(path: &Path) -> (Vec<u8>, BTreeMap<&'static str, Option<Vec<u8>>>) {
    let mut companions = BTreeMap::new();
    for s in ["-wal", "-shm", "-journal"] {
        let mut p = path.as_os_str().to_os_string();
        p.push(s);
        companions.insert(s, std::fs::read(PathBuf::from(p)).ok());
    }
    (std::fs::read(path).unwrap(), companions)
}

fn mtime(path: &Path) -> std::time::SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

// ---------------------------------------------------------------------------------------------------------------------
// Commands

struct Fx {
    _dir: tempfile::TempDir,
    root: PathBuf,
    app: App,
    path: PathBuf,
}

fn fx(rows: &[Row]) -> Fx {
    fx_with(rows, true)
}

fn fx_with(rows: &[Row], on: bool) -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let path = blank_crawl(&root.join("crawls"), "ziel.ospider", 7);
    write_rows(&path, rows);
    let app = app(&root.join("home"), on);
    Fx {
        _dir: dir,
        root,
        app,
        path,
    }
}

async fn view(app: &App, args: Value) -> Value {
    call(app, "ai.costLog", args)
        .await
        .unwrap_or_else(|e| panic!("ai.costLog: {e:?}"))
}

async fn try_view(app: &App, args: Value) -> Result<Value, CmdError> {
    call(app, "ai.costLog", args).await
}

fn err_json(e: &CmdError) -> Value {
    serde_json::to_value(e).unwrap()
}

fn col(view: &Value, name: &str) -> usize {
    view["columns"]
        .as_array()
        .unwrap()
        .iter()
        .position(|c| c == name)
        .unwrap_or_else(|| panic!("Spalte {name} fehlt: {}", view["columns"]))
}

fn cells(view: &Value, name: &str) -> Vec<String> {
    let i = col(view, name);
    view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r[i].as_str().unwrap().to_string())
        .collect()
}

/// `0.007777` → 7777 (Schreibweise der Ansicht: USD mit Punkt und sechs Nachkommastellen).
fn micro(text: &str) -> u64 {
    let (whole, frac) = text.split_once('.').expect("Betrag mit Punkt");
    assert_eq!(frac.len(), 6, "sechs Nachkommastellen: {text}");
    whole.parse::<u64>().unwrap() * 1_000_000 + frac.parse::<u64>().unwrap()
}

/// Prüft eine Antwort von `ai.costLog` gegen die Teilmenge `want` der Zeilen (in Schreibreihenfolge): Zeilen, Zeilenzahl,
/// Summenzeilen je Aufgabe und Modell, Gesamtsumme – und dass die Summen der Zeilen den Summenzeilen entsprechen.
fn assert_view(view: &Value, want: &[&Row], what: &str) {
    assert_eq!(
        view["rowCount"].as_u64().unwrap(),
        want.len() as u64,
        "{what}: Zeilenzahl"
    );
    assert_eq!(
        cells(view, "Timestamp"),
        want.iter().map(|r| r.ts.clone()).collect::<Vec<_>>(),
        "{what}: Zeilen"
    );
    assert_eq!(
        view_groups(view),
        expected_groups(want.iter().copied()),
        "{what}: Summenzeilen je Aufgabe und Modell"
    );
    let mut total = Sum::default();
    for r in want {
        total.add(r);
    }
    assert_eq!(Sum::of(&view["total"]), total, "{what}: Gesamtsumme");
    let row_cost: u64 = cells(view, "Cost (USD)").iter().map(|c| micro(c)).sum();
    assert_eq!(
        row_cost,
        view["total"]["costMicroUsd"].as_u64().unwrap(),
        "{what}: Summe der Zeilen = Summenzeile (Kosten)"
    );
    let row_input: u64 = cells(view, "Input Tokens")
        .iter()
        .map(|c| c.parse::<u64>().unwrap_or(0))
        .sum();
    assert_eq!(
        row_input,
        view["total"]["inputTokens"].as_u64().unwrap(),
        "{what}: Summe der Zeilen = Summenzeile (Input Tokens)"
    );
}

// =====================================================================================================================
// Kriterien (1) und (2): Summenzeile

// spec: AI-014 [M4]
// acceptance: independent
// Kriterium (1): 3 Mock-Antworten mit je 1.000 Eingabe- und 200 Ausgabe-Tokens auf `mock-claude` (1/5 USD je 1M) → die
// Summenzeile zeigt `Input Tokens 3000`, `Output Tokens 600`, `Cost 0.006000`.
#[tokio::test]
async fn k1_three_mock_claude_answers_give_sum_row_3000_600_0_006000() {
    let rows = three(None);
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    let v = view(&f.app, Value::Null).await;
    let totals = v["totals"].as_array().unwrap();
    assert_eq!(totals.len(), 1, "eine Summenzeile (decision, mock-claude)");
    let g = &totals[0];
    assert_eq!(
        (g["task"].as_str(), g["model"].as_str()),
        (Some("decision"), Some("mock-claude"))
    );
    assert_eq!(g["inputTokens"], 3000);
    assert_eq!(g["outputTokens"], 600);
    assert_eq!(g["costMicroUsd"], 6000);
    assert_eq!(
        ai_log_support::usd6(g["costMicroUsd"].as_u64().unwrap()),
        "0.006000"
    );
    assert_eq!(v["total"]["costMicroUsd"], 6000);
    assert_eq!(
        cells(&v, "Cost (USD)"),
        vec!["0.002000"; 3],
        "Zellen der Zeilen"
    );
    assert_eq!(cells(&v, "Input Tokens"), vec!["1000"; 3]);
    assert_eq!(cells(&v, "Output Tokens"), vec!["200"; 3]);
    assert_view(&v, &rows.iter().collect::<Vec<_>>(), "drei Antworten");
}

// spec: AI-014 [M4]
// acceptance: independent
// Kriterium (2): dasselbe mit `reasoning=120` → zusätzlich `Reasoning Tokens 360`, `Cost 0.006000` (Reasoning ist Teil von
// `Output Tokens` und wird nicht zusätzlich berechnet).
#[tokio::test]
async fn k2_reasoning_120_gives_reasoning_tokens_360_and_unchanged_cost() {
    let rows = three(Some(120));
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    let v = view(&f.app, Value::Null).await;
    let g = &v["totals"][0];
    assert_eq!(g["inputTokens"], 3000);
    assert_eq!(g["outputTokens"], 600);
    assert_eq!(g["reasoningTokens"], 360);
    assert_eq!(
        g["costMicroUsd"], 6000,
        "Cost 0.006000 (Reasoning nicht doppelt)"
    );
    assert_eq!(cells(&v, "Reasoning Tokens"), vec!["120"; 3]);
    assert_eq!(v["total"]["reasoningTokens"], 360);
}

// =====================================================================================================================
// Kriterium (3): Summen der Ansicht = KI-Anteil im Tooltip des Statusleistenfelds `Kosten` (auf 1 µUSD)

// spec: AI-014 [M4]
// acceptance: independent
// Kriterium (3) mit gemischten Zeilen: gemeldete statt berechneter Kosten (`Price Source = reported`), Fehler mit
// Wiederholungen (Kosten 0), Cache-Treffer (Kosten 0, `Cache Hit = true`), drei Aufgaben, drei Modelle → Gesamtsumme der
// Ansicht = `aiMicroUsd` von `ai.costBudget` (Quelle des Tooltips) = Orakel, auf 1 µUSD.
#[tokio::test]
async fn k3_view_sum_equals_ai_share_of_cost_field_to_the_micro_usd() {
    let rows = mixed();
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    let v = view(&f.app, Value::Null).await;
    assert_view(&v, &rows.iter().collect::<Vec<_>>(), "ungefiltert");
    let budget = call(&f.app, "ai.costBudget", Value::Null).await.unwrap();
    let oracle: u64 = rows.iter().map(Row::cost).sum();
    assert_eq!(oracle, 2000 + 2000 + 6400 + 7777 + 246 + 1 + 180);
    assert_eq!(
        v["total"]["costMicroUsd"].as_u64().unwrap(),
        oracle,
        "Ansicht"
    );
    assert_eq!(
        budget["aiMicroUsd"].as_u64().unwrap(),
        v["total"]["costMicroUsd"].as_u64().unwrap(),
        "KI-Anteil der Budgetanzeige = Summe der Ansicht: {budget}"
    );
    // Cache-Treffer: eigene Zeile mit `Cache Hit = true` und `Cost = 0`; Fehler: `Retries = 5`, `Cost = 0`.
    let hits = cells(&v, "Cache Hit");
    let costs = cells(&v, "Cost (USD)");
    let statuses = cells(&v, "Status");
    let retries = cells(&v, "Retries");
    let sources = cells(&v, "Price Source");
    for (i, r) in rows.iter().enumerate() {
        match r.kind {
            Kind::Hit => {
                assert_eq!(hits[i], "true", "Cache-Treffer");
                assert_eq!(costs[i], "0.000000");
            }
            Kind::Fail { .. } => {
                assert_eq!(retries[i], "5");
                assert_eq!(costs[i], "0.000000");
            }
            Kind::Reported { micro, .. } => {
                assert_eq!(sources[i], "reported");
                assert_eq!(self::micro(&costs[i]), micro);
            }
            Kind::Ok { .. } => assert_eq!(hits[i], "false"),
        }
        assert_eq!(statuses[i], r.status(), "Status Zeile {i}");
    }
    // Cache-Statistik: Treffer laut Protokoll.
    assert_eq!(v["cache"]["hits"], 1, "Treffer");
}

// spec: AI-014 [M4]
// acceptance: independent
// Sehr viele Zeilen: 12.000 Zeilen mit je 22 µUSD (7 Eingabe-, 3 Ausgabe-Tokens auf `mock-claude`) und 1.000 Zeilen mit
// gemeldeten 1 µUSD → Summe exakt 265.000 µUSD (keine Rundungsdrift), Summe der Ansicht = KI-Anteil der Budgetanzeige,
// Zeilenzahl 13.000; die Summen gelten für alle gefilterten Zeilen, auch wenn die Ansicht weniger Zeilen liefert.
#[tokio::test]
async fn k3_many_rows_sum_exactly_in_micro_usd() {
    let mut rows = Vec::new();
    for i in 0..12_000u64 {
        rows.push(Row::new(
            &format!(
                "2026-11-24T{:02}:{:02}:{:02}.{:03}Z",
                (i / 3600) % 24,
                (i / 60) % 60,
                i % 60,
                i % 1000
            ),
            "decision",
            "anthropic",
            "mock-claude",
            Some((i % 4) as i64 + 1),
            Kind::Ok {
                input: 7,
                output: 3,
                reasoning: None,
            },
        ));
    }
    for i in 0..1_000u64 {
        rows.push(Row::new(
            &format!("2026-11-25T00:{:02}:{:02}.000Z", (i / 60) % 60, i % 60),
            "suggest-title",
            "openrouter",
            ODD_MODEL,
            Some(1),
            Kind::Reported {
                input: 1,
                output: 1,
                micro: 1,
            },
        ));
    }
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    let v = view(&f.app, Value::Null).await;
    assert_eq!(v["rowCount"], 13_000);
    assert_eq!(v["total"]["requests"], 13_000);
    assert_eq!(v["total"]["costMicroUsd"], 12_000 * 22 + 1_000);
    assert_eq!(v["total"]["inputTokens"], 12_000 * 7 + 1_000);
    let groups = view_groups(&v);
    assert_eq!(
        groups[&("decision".to_string(), "mock-claude".to_string())].cost,
        264_000
    );
    assert_eq!(
        groups[&("suggest-title".to_string(), ODD_MODEL.to_string())].cost,
        1_000
    );
    let shown = v["rows"].as_array().unwrap().len() as u64;
    assert!(shown <= 13_000 && shown > 0, "Zeilen geliefert: {shown}");
    let budget = call(&f.app, "ai.costBudget", Value::Null).await.unwrap();
    assert_eq!(budget["aiMicroUsd"], v["total"]["costMicroUsd"], "{budget}");
    // Gefiltert auf die 1.000 gemeldeten Zeilen: alle geliefert, Summe der Zeilen = Summe.
    let only = view(&f.app, json!({"model": ODD_MODEL})).await;
    assert_eq!(only["rowCount"], 1_000);
    let sum: u64 = cells(&only, "Cost (USD)").iter().map(|c| micro(c)).sum();
    assert_eq!(sum, 1_000);
    assert_eq!(only["total"]["costMicroUsd"], 1_000);
}

// spec: AI-014 [M4]
// acceptance: independent
// Leeres Protokoll: keine Zeilen, keine Summenzeilen, Gesamtsumme 0, Budgetanteil 0, leere Filterwerte, Cache leer.
#[tokio::test]
async fn k3_empty_log_gives_zero_sums() {
    let f = fx(&[]);
    open_in(&f.app, &f.path);
    let v = view(&f.app, Value::Null).await;
    assert_eq!(v["rowCount"], 0);
    assert_eq!(v["rows"].as_array().unwrap().len(), 0);
    assert_eq!(v["totals"].as_array().unwrap().len(), 0);
    assert_eq!(Sum::of(&v["total"]), Sum::default());
    assert_eq!(v["cache"]["hits"], 0);
    assert_eq!(v["cache"]["entries"], 0);
    assert_eq!(v["cache"]["sizeBytes"], 0);
    assert_eq!(
        v["columns"].as_array().unwrap().len(),
        SPEC_COLUMNS.len(),
        "Spalten auch ohne Zeilen"
    );
    let budget = call(&f.app, "ai.costBudget", Value::Null).await.unwrap();
    assert_eq!(budget["aiMicroUsd"], 0);
}

// =====================================================================================================================
// Kriterium (4): Filter

// spec: AI-014 [M4]
// acceptance: independent
// Kriterium (4): Jeder Filter (Aufgabe, Modell, Status, Zeitraum) und jede Kombination schränkt Zeilen und Summenzeile
// gleich ein – vollständige Aufzählung über das gemischte Protokoll, dazu Werte, die nicht vorkommen, und
// Modell-IDs mit Sonderzeichen (exakter Vergleich: `%` und `_` sind keine Platzhalter).
#[tokio::test]
async fn k4_every_filter_and_combination_restricts_rows_and_sums_alike() {
    let rows = mixed();
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    let tasks: Vec<Option<&str>> = vec![
        None,
        Some("decision"),
        Some("suggest-title"),
        Some("embedding"),
        Some("fehlt"),
    ];
    let models: Vec<Option<&str>> = vec![
        None,
        Some("mock-claude"),
        Some("mock-gpt"),
        Some(ODD_MODEL),
        Some("mock%"),
        Some("openrouter/anthropic/claude-3.5:beta ü__"),
    ];
    let statuses: Vec<Option<String>> = vec![
        None,
        Some("Success".into()),
        Some("Success (cached)".into()),
        Some("Error: 500 Internal Server Error".into()),
        Some("Refusal".into()),
    ];
    // Zeitraum: (von, bis) als Tag, einschließlich.
    let ranges: Vec<(Option<&str>, Option<&str>)> = vec![
        (None, None),
        (Some("2026-11-25"), Some("2026-11-25")),
        (Some("2026-11-25"), None),
        (None, Some("2026-11-24")),
        (Some("2026-11-24"), Some("2026-11-26")),
        (Some("2026-11-27"), None),
    ];
    let mut checked = 0;
    for t in &tasks {
        for m in &models {
            for s in &statuses {
                for (from, to) in &ranges {
                    let want: Vec<&Row> = rows
                        .iter()
                        .filter(|r| t.is_none_or(|t| r.task == t))
                        .filter(|r| m.is_none_or(|m| r.model == m))
                        .filter(|r| s.as_ref().is_none_or(|s| r.status() == *s))
                        .filter(|r| from.is_none_or(|d| r.day() >= d))
                        .filter(|r| to.is_none_or(|d| r.day() <= d))
                        .collect();
                    let mut args = serde_json::Map::new();
                    if let Some(t) = t {
                        args.insert("task".into(), json!(t));
                    }
                    if let Some(m) = m {
                        args.insert("model".into(), json!(m));
                    }
                    if let Some(s) = s {
                        args.insert("status".into(), json!(s));
                    }
                    if let Some(d) = from {
                        args.insert("from".into(), json!(d));
                    }
                    if let Some(d) = to {
                        args.insert("to".into(), json!(d));
                    }
                    let what = format!("Filter {}", Value::Object(args.clone()));
                    let v = view(&f.app, Value::Object(args)).await;
                    assert_view(&v, &want, &what);
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 5 * 6 * 5 * 6);
}

// spec: AI-014 [M4]
// acceptance: independent
// Kriterium (4), Zeitraum an Tagesgrenzen: `von` und `bis` als Tag schließen den ganzen Tag ein (UTC, wie die Spalte
// `Timestamp`): 23:59:59.999 gehört zum Vortag, 00:00:00.000 zum Tag.
#[tokio::test]
async fn k4_day_range_is_inclusive_at_day_borders() {
    let rows = mixed();
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    let v = view(&f.app, json!({"from": "2026-11-25", "to": "2026-11-25"})).await;
    assert_eq!(
        cells(&v, "Timestamp"),
        vec![
            "2026-11-25T00:00:00.000Z",
            "2026-11-25T08:00:00.000Z",
            "2026-11-25T09:30:00.250Z",
            "2026-11-25T23:59:59.999Z"
        ]
    );
    let v = view(&f.app, json!({"to": "2026-11-24"})).await;
    assert_eq!(
        cells(&v, "Timestamp"),
        vec!["2026-11-24T10:00:00.000Z", "2026-11-24T23:59:59.999Z"]
    );
    // Ein Zeitpunkt auf die Millisekunde genau als obere Grenze schließt die Zeile ein.
    let v = view(&f.app, json!({"to": "2026-11-25T08:00:00.000Z"})).await;
    assert_eq!(v["rowCount"], 4);
    // Ungültige Angaben werden mit Feldangabe abgewiesen statt still ignoriert.
    for bad in ["25.11.2026", "gestern"] {
        let e = try_view(&f.app, json!({ "from": bad }))
            .await
            .expect_err(bad);
        assert_eq!(err_json(&e)["code"], "InvalidInput", "{bad}");
    }
}

// spec: AI-014 [M4]
// acceptance: independent
// Kriterium (4), Zeitraum mit Zeitpunkt als untere Grenze: `ai.costLog` nimmt laut seinem Vertrag einen Zeitpunkt (ISO 8601)
// an, und der Zeitraum gilt einschließlich. Die Zeitstempel im Protokoll tragen Millisekunden (`…T09:30:00.250Z`). Eine
// Grenze `2026-11-25T09:30:00Z` muss deshalb die Zeile von 09:30:00.250 (danach) einschließen.
#[tokio::test]
async fn k4_timestamp_lower_bound_includes_rows_in_the_same_second() {
    let rows = mixed();
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    let v = view(&f.app, json!({"from": "2026-11-25T09:30:00Z"})).await;
    let want: Vec<&Row> = rows
        .iter()
        .filter(|r| r.ts.as_str() >= "2026-11-25T09:30")
        .collect();
    assert_eq!(want.len(), 5);
    assert_view(&v, &want, "von 2026-11-25T09:30:00Z");
}

// spec: AI-014 [M4]
// acceptance: independent
// Kriterium (4), Zeitzonen: Zeitstempel in Exporten sind ISO 8601 mit Zeitzonenoffset (06, Zahlenformat in Exporten).
// Eine Grenze mit Offset (`2026-11-25T10:30:00+01:00` = 09:30:00Z) muss entweder denselben Zeitpunkt meinen oder als
// ungültig abgewiesen werden – ein still falsches Ergebnis ist nicht zulässig.
#[tokio::test]
async fn k4_time_bounds_with_offset_are_honoured_or_rejected() {
    let rows = mixed();
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    let want_from: Vec<&Row> = rows
        .iter()
        .filter(|r| r.ts.as_str() >= "2026-11-25T09:30")
        .collect();
    match try_view(&f.app, json!({"from": "2026-11-25T10:30:00+01:00"})).await {
        Err(e) => assert_eq!(err_json(&e)["code"], "InvalidInput"),
        Ok(v) => assert_view(&v, &want_from, "von 2026-11-25T10:30:00+01:00 (= 09:30Z)"),
    }
    // bis 2026-11-25T09:00:00-01:00 = 10:00:00Z: Zeilen bis einschließlich 09:30:00.250Z.
    let want_to: Vec<&Row> = rows
        .iter()
        .filter(|r| r.ts.as_str() <= "2026-11-25T10:00")
        .collect();
    assert_eq!(want_to.len(), 5);
    match try_view(&f.app, json!({"to": "2026-11-25T09:00:00-01:00"})).await {
        Err(e) => assert_eq!(err_json(&e)["code"], "InvalidInput"),
        Ok(v) => assert_view(&v, &want_to, "bis 2026-11-25T09:00:00-01:00 (= 10:00Z)"),
    }
}

// spec: AI-014 [M4]
// acceptance: independent
// Filterwerte der Ansicht: Aufgaben, Modelle und Statuswerte, die im Protokoll vorkommen (auch mit Sonderzeichen), und der
// Zeitraum der Zeilen; ein Filter ändert die angebotenen Werte nicht.
#[tokio::test]
async fn k4_filter_options_list_the_values_of_the_log() {
    let rows = mixed();
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    for args in [Value::Null, json!({"task": "embedding"})] {
        let v = view(&f.app, args).await;
        let set = |k: &str| -> BTreeSet<String> {
            v["options"][k]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(
            set("tasks"),
            rows.iter()
                .map(|r| r.task.to_string())
                .collect::<BTreeSet<_>>()
        );
        assert_eq!(
            set("models"),
            rows.iter()
                .map(|r| r.model.to_string())
                .collect::<BTreeSet<_>>()
        );
        assert_eq!(
            set("statuses"),
            rows.iter().map(Row::status).collect::<BTreeSet<_>>()
        );
    }
}

// =====================================================================================================================
// Kriterium (5): Export

// spec: AI-014 [M4]
// acceptance: independent
// Kriterium (5): Der Export der Ansicht (`AI:Request Log`) ergibt `ai_request_log.csv` mit den Spalten aus AI-014 und ohne
// Summenzeile: eine Datenzeile je Protokollzeile, keine zusätzliche Zeile. Die Ansicht führt dieselben Spalten.
#[tokio::test]
async fn k5_export_is_ai_request_log_csv_with_spec_columns_and_no_sum_row() {
    let rows = mixed();
    let f = fx(&rows);
    open_in(&f.app, &f.path);
    let v = view(&f.app, json!({"task": "decision"})).await;
    assert_eq!(
        v["columns"],
        json!(SPEC_COLUMNS),
        "Spalten der Ansicht = Spalten aus AI-014"
    );
    let out = f.root.join("export");
    std::fs::create_dir_all(&out).unwrap();
    let op = call(
        &f.app,
        "export.bulk",
        json!({"name": "AI:Request Log", "dir": out, "format": "csv", "singleWorkbook": false}),
    )
    .await
    .unwrap_or_else(|e| panic!("export.bulk: {e:?}"));
    if let Some(id) = op["opId"].as_str() {
        let st = f.app.ops().wait(id).await.expect("Operation bekannt");
        assert!(st.error.is_none(), "Export: {:?}", st.error);
    }
    let file = out.join("ai_request_log.csv");
    let mut text = String::new();
    for _ in 0..100 {
        if let Ok(t) = std::fs::read_to_string(&file) {
            text = t;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let names: Vec<String> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["ai_request_log.csv"], "genau eine Datei");
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lines[0], SPEC_COLUMNS.join(","), "Kopfzeile");
    assert_eq!(
        lines.len() - 1,
        rows.len(),
        "eine Datenzeile je Protokollzeile, keine Summenzeile (Filter der Ansicht wirkt nicht): {text}"
    );
    for (line, r) in lines[1..].iter().zip(&rows) {
        assert!(line.starts_with(&r.ts), "Datenzeile {line} ↔ {}", r.ts);
    }
}

// =====================================================================================================================
// Kriterium (6): Schalter „KI (Vorschau)“ aus

// spec: AI-014 [M4]
// spec: AI-015 [M4]
// spec: UI-004 [M4]
// acceptance: independent
// Kriterium (6) im Kern (UI-004, Nachtrag 29.11.2026, K4-89; Plan E-2 b): Mit ausgeschaltetem Schalter antworten
// `ai.costLog`, `ai.cacheImport` und `ai.cacheClear` mit einem Fehler wie die übrigen KI-Commands, auch bei geöffneter
// Crawl-Datei mit Protokoll und Cache; nichts wird geschrieben. Gegenprobe mit eingeschaltetem Schalter.
#[tokio::test]
async fn k6_switch_off_all_three_commands_fail_and_nothing_changes() {
    let rows = mixed();
    let f = fx_with(&rows, false);
    put_cache(
        &f.path,
        &[("t-page-type", "Success"), ("title", "Success")],
        1,
    );
    let src = blank_crawl(&f.root.join("quelle"), "quelle.ospider", 8);
    put_cache(&src, &[("other", "Success")], 2);
    open_in(&f.app, &f.path);
    let before = file_state(&f.path);
    let reference = call(
        &f.app,
        "ai.costEstimate",
        json!({"tasks": [], "sample": null, "budgetMicroUsd": null}),
    )
    .await
    .err()
    .map(|e| err_json(&e));
    for (cmd, args) in [
        ("ai.costLog", Value::Null),
        ("ai.costLog", json!({"task": "decision"})),
        ("ai.cacheImport", json!({"path": src})),
        ("ai.cacheClear", json!({"definitionId": "title"})),
    ] {
        let e = call(&f.app, cmd, args.clone())
            .await
            .expect_err(&format!("{cmd} bei Schalter aus"));
        let j = err_json(&e);
        assert_eq!(j["messageKey"], "err-ai-preview-off", "{cmd}: {j}");
        if let Some(r) = &reference {
            assert_eq!(j["code"], r["code"], "{cmd}: wie die übrigen KI-Commands");
        }
    }
    assert_eq!(file_state(&f.path).0, before.0, "Crawl-Datei unverändert");
    assert_eq!(
        cache_rows(&f.path).values().sum::<u64>(),
        2,
        "Cache unverändert"
    );
    // Gegenprobe: Schalter an (neue App auf demselben Home) → alle drei antworten.
    drop(f.app);
    let on = app(&f.root.join("home-an"), true);
    open_in(&on, &f.path);
    assert!(call(&on, "ai.costLog", Value::Null).await.is_ok());
    assert!(call(&on, "ai.cacheClear", json!({"definitionId": "title"}))
        .await
        .is_ok());
    assert!(call(&on, "ai.cacheImport", json!({"path": src}))
        .await
        .is_ok());
}

// =====================================================================================================================
// AI-015: Cache übernehmen

fn same_entries(path: &Path) -> u64 {
    cache_rows(path).values().sum()
}

// spec: AI-015 [M4]
// acceptance: independent
// „KI-Cache aus anderer Crawl-Datei übernehmen…“: Pfad mit Leerzeichen und Umlauten; die Quelle wird nur gelesen (Hauptdatei
// byte-identisch, Änderungszeit gleich, keine Begleitdatei `-wal`/`-shm`/`-journal` angelegt oder verändert); alle Einträge
// (auch der Refusal) kommen an; zweimaliges Übernehmen erzeugt keine Dubletten. Die Statistik zeigt danach die Einträge.
#[tokio::test]
async fn import_reads_source_only_and_creates_no_duplicates() {
    let f = fx(&mixed());
    let src_dir = f.root.join("Quelle mit Leerzeichen ÄÖÜ ß");
    let src = blank_crawl(&src_dir, "alter Crawl – Übernahme ö.ospider", 9);
    put_cache(
        &src,
        &[
            ("t-page-type", "Success"),
            ("t-page-type", "Success"),
            ("t-page-type", "Success"),
            ("title", "Success"),
            ("title", "Refusal"),
        ],
        3,
    );
    open_in(&f.app, &f.path);
    let before = file_state(&src);
    let before_mtime = mtime(&src);
    let r1 = call(&f.app, "ai.cacheImport", json!({"path": src}))
        .await
        .unwrap_or_else(|e| panic!("Übernehmen: {e:?}"));
    assert_eq!(r1["imported"], 5, "{r1}");
    let r2 = call(&f.app, "ai.cacheImport", json!({"path": src}))
        .await
        .unwrap();
    assert_eq!(r2["imported"], 0, "zweites Übernehmen: {r2}");
    assert_eq!(r2["keptExisting"], 5);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let after = file_state(&src);
    assert!(after.0 == before.0, "Quelle byte-identisch");
    assert_eq!(
        after.1, before.1,
        "Begleitdateien der Quelle unverändert bzw. nicht angelegt"
    );
    assert_eq!(mtime(&src), before_mtime, "Änderungszeit der Quelle");
    assert_eq!(
        cache_rows(&f.path),
        BTreeMap::from([("t-page-type".to_string(), 3), ("title".to_string(), 2)]),
        "keine Dubletten"
    );
    let v = view(&f.app, Value::Null).await;
    assert_eq!(v["cache"]["entries"], 5);
    assert_eq!(v["cache"]["refusals"], 1);
    assert!(v["cache"]["sizeBytes"].as_u64().unwrap() > 0);
}

// spec: AI-015 [M4]
// acceptance: independent
// Übernehmen abgewiesen – ohne Änderung an Ziel und Quelle – für: keine Crawl-Datei (Text, fremde SQLite-Datenbank), Datei
// einer neueren Schemaversion, fehlende Datei, leerer Pfad, die geöffnete Datei selbst (auch in anderer Schreibweise des
// Pfads).
#[tokio::test]
async fn import_rejects_unusable_sources_without_changes() {
    let f = fx(&mixed());
    let dir = f.root.join("quellen");
    std::fs::create_dir_all(&dir).unwrap();
    let text = dir.join("notiz.ospider");
    std::fs::write(&text, "keine Crawl-Datei\n").unwrap();
    let foreign_db = dir.join("fremd.ospider");
    {
        let c = rusqlite::Connection::open(&foreign_db).unwrap();
        c.execute_batch("CREATE TABLE ai_cache(x TEXT); INSERT INTO ai_cache VALUES('a');")
            .unwrap();
    }
    let newer = blank_crawl(&dir, "neuer.ospider", 11);
    put_cache(&newer, &[("t-page-type", "Success")], 4);
    {
        let c = rusqlite::Connection::open(&newer).unwrap();
        let v: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        c.execute_batch(&format!("PRAGMA user_version = {}", v + 100))
            .unwrap();
        c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    }
    let missing = dir.join("fehlt.ospider");
    open_in(&f.app, &f.path);
    // Ziel mit eigenem Cache, damit „unverändert“ etwas bedeutet.
    let target_before = same_entries(&f.path);
    let same_alt = f
        .path
        .parent()
        .unwrap()
        .join(".")
        .join(f.path.file_name().unwrap());
    let cases: Vec<(&str, Value, &str)> = vec![
        ("Textdatei", json!({"path": text}), "err-not-a-crawl-file"),
        (
            "fremde SQLite-Datei",
            json!({"path": foreign_db}),
            "err-not-a-crawl-file",
        ),
        (
            "neuere Schemaversion",
            json!({"path": newer}),
            "err-crawl-newer-version",
        ),
        (
            "fehlende Datei",
            json!({"path": missing}),
            "err-file-not-found",
        ),
        ("leerer Pfad", json!({"path": ""}), ""),
        (
            "geöffnete Datei",
            json!({"path": f.path}),
            "err-ai-cache-same-file",
        ),
        (
            "geöffnete Datei (./)",
            json!({"path": same_alt}),
            "err-ai-cache-same-file",
        ),
    ];
    let newer_before = file_state(&newer);
    let mut wrong_keys = Vec::new();
    for (what, args, key) in cases {
        let e = call(&f.app, "ai.cacheImport", args).await.expect_err(what);
        let j = err_json(&e);
        if !key.is_empty() && j["messageKey"] != key {
            wrong_keys.push(format!("{what}: {j}"));
        }
        assert_eq!(
            same_entries(&f.path),
            target_before,
            "{what}: Ziel unverändert"
        );
    }
    assert_eq!(
        file_state(&newer).0,
        newer_before.0,
        "neuere Datei byte-identisch"
    );
    assert!(!missing.exists(), "fehlende Datei nicht angelegt");
    // Die Oberfläche zeigt für diese Schlüssel eigene Texte (LogView); andere Schlüssel enden im allgemeinen Text.
    assert!(wrong_keys.is_empty(), "Fehlerschlüssel: {wrong_keys:#?}");
}

// spec: AI-015 [M4]
// acceptance: independent
// Quelle, in die gerade ein anderer Prozess schreibt (laufender fremder Crawl, offene Schreibtransaktion im WAL): Die Spec
// verlangt nur „wird nur gelesen; bleibt byte-identisch“ (eine Ablehnung verlangt sie nicht, Unklarheit im Bericht).
// Geprüft: Hauptdatei und WAL der Quelle sind danach unverändert, und der Schreiber kann weiterschreiben.
#[tokio::test]
async fn import_from_a_source_with_a_live_writer_leaves_it_untouched() {
    let f = fx(&[]);
    let src = blank_crawl(&f.root.join("laufend"), "laufend.ospider", 12);
    put_cache(&src, &[("t-page-type", "Success"), ("title", "Success")], 5);
    set_meta(
        &src,
        &[
            ("state", "Running".into()),
            ("owner_kind", "cli".into()),
            ("owner_pid", FOREIGN_PID.into()),
            ("heartbeat_at", now_minus(0)),
        ],
    );
    // Schreiber hält die Datei offen und hat Änderungen im WAL.
    let writer = CrawlFile::open(&src, OpenMode::ReadWrite).unwrap();
    writer.set_meta("heartbeat_at", &now_minus(0)).unwrap();
    open_in(&f.app, &f.path);
    let before = file_state(&src);
    let res = call(&f.app, "ai.cacheImport", json!({"path": src})).await;
    let after = file_state(&src);
    println!(
        "Übernehmen aus laufendem fremdem Crawl: {:?}",
        res.as_ref().map_err(err_json)
    );
    assert!(after.0 == before.0, "Hauptdatei der Quelle unverändert");
    assert_eq!(
        after.1.get("-wal"),
        before.1.get("-wal"),
        "WAL der Quelle unverändert"
    );
    writer.set_meta("heartbeat_at", &now_minus(0)).unwrap();
    drop(writer);
}

// =====================================================================================================================
// AI-015: Cache leeren

// spec: AI-015 [M4]
// acceptance: independent
// „Cache für Aufgabe/Frage leeren“ löscht nur die Einträge der gewählten ID (alle Versionen), nicht ähnlich benannte; die
// Statistik (Einträge, Refusals, Größe, Auswahlliste) stimmt danach; das Protokoll bleibt unverändert; unbekannte ID →
// 0 gelöscht; leere ID → abgewiesen.
#[tokio::test]
async fn clear_removes_only_the_selected_definition_and_updates_stats() {
    let rows = mixed();
    let f = fx(&rows);
    put_cache(
        &f.path,
        &[
            ("t-page-type", "Success"),
            ("t-page-type", "Success"),
            ("title", "Success"),
            ("title", "Refusal"),
            ("title-2", "Success"),
            ("t%", "Success"),
        ],
        6,
    );
    open_in(&f.app, &f.path);
    let v0 = view(&f.app, Value::Null).await;
    assert_eq!(v0["cache"]["entries"], 6);
    assert_eq!(v0["cache"]["refusals"], 1);
    let size0 = v0["cache"]["sizeBytes"].as_u64().unwrap();
    let r = call(&f.app, "ai.cacheClear", json!({"definitionId": "title"}))
        .await
        .unwrap();
    assert_eq!(r["removed"], 2, "{r}");
    let v1 = view(&f.app, Value::Null).await;
    assert_eq!(v1["cache"]["entries"], 4);
    assert_eq!(v1["cache"]["refusals"], 0);
    assert!(
        v1["cache"]["sizeBytes"].as_u64().unwrap() < size0,
        "Größe sinkt"
    );
    assert_eq!(
        v1["cache"]["definitions"],
        json!([{"id": "t%", "entries": 1}, {"id": "t-page-type", "entries": 2}, {"id": "title-2", "entries": 1}])
    );
    assert_eq!(v1["rowCount"], rows.len() as u64, "Protokoll unverändert");
    assert_eq!(v1["total"], v0["total"]);
    let r = call(&f.app, "ai.cacheClear", json!({"definitionId": "t%"}))
        .await
        .unwrap();
    assert_eq!(r["removed"], 1, "`%` ist kein Platzhalter");
    let r = call(
        &f.app,
        "ai.cacheClear",
        json!({"definitionId": "gibt-es-nicht"}),
    )
    .await
    .unwrap();
    assert_eq!(r["removed"], 0);
    assert!(call(&f.app, "ai.cacheClear", json!({"definitionId": ""}))
        .await
        .is_err());
    assert_eq!(
        cache_rows(&f.path),
        BTreeMap::from([("t-page-type".to_string(), 2), ("title-2".to_string(), 1)])
    );
}

// =====================================================================================================================
// AI-020: Sperren

async fn assert_writes_refused(f: &Fx, src: &Path, expect_key: &str, what: &str) -> Vec<Value> {
    // Die Ansicht bleibt lesbar (Kosten und Cache-Statistik werden nur lesend gezeigt).
    let v = view(&f.app, Value::Null).await;
    assert_eq!(v["cache"]["entries"], 2, "{what}: Statistik lesbar");
    tokio::time::sleep(Duration::from_millis(200)).await;
    let before = file_state(&f.path);
    let mut errors = Vec::new();
    for (cmd, args) in [
        ("ai.cacheClear", json!({"definitionId": "title"})),
        ("ai.cacheImport", json!({"path": src})),
    ] {
        let e = call(&f.app, cmd, args)
            .await
            .expect_err(&format!("{what}: {cmd} gesperrt"));
        let j = err_json(&e);
        assert_eq!(j["messageKey"], expect_key, "{what}: {cmd}: {j}");
        errors.push(j);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let after = file_state(&f.path);
    assert!(after.0 == before.0, "{what}: Crawl-Datei byte-gleich");
    assert_eq!(
        after.1.get("-wal"),
        before.1.get("-wal"),
        "{what}: WAL unverändert"
    );
    assert_eq!(
        cache_rows(&f.path),
        BTreeMap::from([("t-page-type".to_string(), 1), ("title".to_string(), 1)]),
        "{what}: Cache unverändert"
    );
    errors
}

// spec: AI-015 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Fremder Writer (`owner_kind = cli`, fremde PID, aktueller Heartbeat; Zustand `Completed`): Cache leeren und übernehmen
// sind gesperrt – auch über die Commands direkt (Oberfläche umgangen) – mit dem Hinweis aus AGENT-020 (Art und PID), die
// Datei bleibt unverändert.
#[tokio::test]
async fn clear_and_import_are_locked_for_a_foreign_writer() {
    let f = fx(&mixed());
    put_cache(
        &f.path,
        &[("t-page-type", "Success"), ("title", "Success")],
        7,
    );
    let src = blank_crawl(&f.root.join("q"), "q.ospider", 13);
    put_cache(&src, &[("other", "Success")], 8);
    set_meta(
        &f.path,
        &[
            ("owner_kind", "cli".into()),
            ("owner_pid", FOREIGN_PID.into()),
            ("heartbeat_at", now_minus(0)),
        ],
    );
    open_in(&f.app, &f.path);
    let errors = assert_writes_refused(&f, &src, "err-ai-run-foreign", "fremder Writer").await;
    for j in errors {
        assert_eq!(j["code"], "Busy", "{j}");
        assert_eq!(j["args"]["kind"], "cli", "{j}");
        assert_eq!(j["args"]["pid"], FOREIGN_PID, "{j}");
    }
}

// spec: AI-015 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// Unterbrochener Crawl (gespeichert `Running`, Besitzer gesetzt, Heartbeat 11 s alt): Cache leeren und übernehmen sind
// gesperrt mit „Crawl ist unterbrochen – zuerst fortsetzen oder stoppen“ (en „Crawl was interrupted – resume or stop it
// first“), kein `busy`; die Datei bleibt byte-gleich.
#[tokio::test]
async fn clear_and_import_are_locked_for_an_interrupted_crawl() {
    let f = fx(&mixed());
    put_cache(
        &f.path,
        &[("t-page-type", "Success"), ("title", "Success")],
        9,
    );
    let src = blank_crawl(&f.root.join("q"), "q.ospider", 14);
    put_cache(&src, &[("other", "Success")], 10);
    set_meta(
        &f.path,
        &[
            ("state", "Running".into()),
            ("owner_kind", "app".into()),
            ("owner_pid", FOREIGN_PID.into()),
            ("heartbeat_at", now_minus(11_000)),
        ],
    );
    open_in(&f.app, &f.path);
    let errors =
        assert_writes_refused(&f, &src, "err-ai-run-interrupted", "unterbrochener Crawl").await;
    for j in errors {
        assert_ne!(j["code"], "Busy", "kein busy: {j}");
        let text = j.to_string();
        assert!(
            text.contains("Crawl was interrupted – resume or stop it first")
                || text.contains("Crawl ist unterbrochen – zuerst fortsetzen oder stoppen"),
            "Meldung aus AI-020: {j}"
        );
    }
}

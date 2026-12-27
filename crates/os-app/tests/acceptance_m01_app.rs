//! Unabhängige Abnahme M4-M01, Teil 3: der Maßnahmenplan über die Commands der App, vom Crawl bis zur Datei.
//!
//! Soll nur aus `docs/spec/08-ai.md` AI-106, AI-107, AI-013, AI-018, AI-020, AI-021. Der Anbieter ist ein lokaler Server auf
//! `127.0.0.1`, die Website eine Fixture mit fremden Zeichen in Titeln und Adressen.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_e_support;
#[path = "../../os-ai/tests/acceptance_p01_support/mod.rs"]
mod p01;

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use acceptance_e_support::{at, call, config, outcome, page, settings, start, try_call, url};
use acceptance_e_support::{Bench, Site};
use os_analyze::issues::{catalog, CatalogEntry};
use os_app::dto::CmdError;
use os_model::budget::MicroUsd;
use os_model::config::{ModelChoice, TaskModelConfig};
use os_model::{CrawlConfig, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp};
use p01::{Reply, Seen, Server};
use serde_json::{json, Value};

const TASK: &str = "audit-summary";
const REMOVED: &str = "[Zahl entfernt]";

// ---------------------------------------------------------------------------------------------------------------
// Anbieter

/// Antwort je Anfrage: Issue-IDs der Anfrage und ihre laufende Nummer.
type Answer = dyn Fn(&[String], usize) -> Reply + Send + Sync;

/// OpenAI Responses: fertige Antwort mit Text.
fn responses(text: &str) -> Reply {
    Reply::json(
        200,
        json!({
            "id": "resp_m01", "object": "response", "status": "completed", "model": "gpt-6-luna",
            "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text}]}],
            "usage": {"input_tokens": 1_000, "output_tokens": 500,
                      "input_tokens_details": {"cached_tokens": 0}, "output_tokens_details": {"reasoning_tokens": 0}},
        }),
    )
}

/// OpenAI Responses: Abbruch an der Ausgabegrenze (AI-020, Nachtrag Q00).
fn cut_off() -> Reply {
    Reply::json(
        200,
        json!({
            "id": "resp_m01", "object": "response", "status": "incomplete", "model": "gpt-6-luna",
            "incomplete_details": {"reason": "max_output_tokens"},
            "output": [{"type": "reasoning", "summary": []}],
            "usage": {"input_tokens": 1_000, "output_tokens": 500,
                      "input_tokens_details": {"cached_tokens": 0}, "output_tokens_details": {"reasoning_tokens": 500}},
        }),
    )
}

/// Kennungen des Issue-Katalogs, die in der Anfrage stehen.
fn issues_of(seen: &Seen) -> Vec<String> {
    catalog()
        .iter()
        .filter(|e| seen.body.contains(&format!("\\\"{}\\\"", e.id)))
        .map(|e| e.id.clone())
        .collect()
}

fn is_run(seen: &Seen) -> bool {
    seen.method == "POST" && seen.target.contains("/responses")
}

#[derive(Clone)]
struct Script(Arc<Mutex<Arc<Answer>>>);

impl Script {
    fn set(&self, answer: impl Fn(&[String], usize) -> Reply + Send + Sync + 'static) {
        *self.0.lock().unwrap() = Arc::new(answer);
    }
}

async fn provider() -> (Server, Script) {
    let script = Script(Arc::new(Mutex::new(Arc::new(|ids: &[String], _| {
        responses(&plain(ids).to_string())
    }))));
    let (own, count) = (script.clone(), AtomicUsize::new(0));
    let server = Server::start(move |seen, _| {
        if !is_run(seen) {
            return Reply::json(200, json!({"object": "list", "data": []}));
        }
        let answer = own.0.lock().unwrap().clone();
        let n = count.fetch_add(1, Ordering::SeqCst);
        answer(&issues_of(seen), n)
    })
    .await;
    (server, script)
}

fn runs(server: &Server) -> Vec<Seen> {
    server.seen().into_iter().filter(is_run).collect()
}

fn action(id: &str) -> Value {
    json!({
        "issue_ids": [id],
        "title": format!("TITEL<{id}>"),
        "rationale": format!("BETROFFEN<{id}>{{{{count:{id}}}}};ANTEIL{{{{pct:{id}}}}};"),
        "steps": ["Vorlage anpassen", "Seiten prüfen"],
        "effort": "M",
    })
}

fn answer(actions: Vec<Value>) -> Value {
    json!({"summary": "FAZITMARKE", "actions": actions})
}

fn plain(ids: &[String]) -> Value {
    answer(ids.iter().map(|id| action(id)).collect())
}

// ---------------------------------------------------------------------------------------------------------------
// Website und App

/// Interne Adressen mit Sonderzeichen; es gibt sie nicht (404), sie sind damit Beispieladressen eines Issues.
const HOSTILE_PATHS: &[&str] = &[
    "/kaputt|a|b.html",
    "/kaputt](https://evil.example/x).html",
    "/kaputt?q=<script>alert(1)</script>",
    "/kaputt'onmouseover='alert(1).html",
    "/kaputt*_`x`_*.html",
];

/// Sechs Seiten mit gemischten Befunden, darunter fremde Zeichen im Title, und sieben tote Links.
fn pages() -> Vec<acceptance_e_support::Page> {
    let dead: Vec<&str> = HOSTILE_PATHS
        .iter()
        .copied()
        .chain(["/tot-1.html", "/tot-2.html"])
        .collect();
    vec![
        page("/a.html", "MARKTEXT eins")
            .title("&lt;script&gt;alert('MARKTITEL')&lt;/script&gt; | a | b")
            .links(&dead),
        page("/b.html", "MARKTEXT zwei").title(""),
        page("/c.html", "MARKTEXT drei").title("MARKTITEL"),
        page("/blog/d.html", "MARKTEXT vier").title("MARKTITEL"),
        page("/blog/e.html", "MARKTEXT fünf").noindex(),
        page("/f.html", "MARKTEXT sechs").title(&"MARKTITEL lang ".repeat(12)),
    ]
}

fn profile(site: &Site) -> CrawlConfig {
    let mut c = config(site);
    c.embeddings.enabled = false;
    c.ai.tasks.insert(
        TASK.into(),
        TaskModelConfig {
            model: Some(ModelChoice {
                provider: "openai".into(),
                model: "gpt-6-luna".into(),
                endpoint: "responses".into(),
            }),
            ..TaskModelConfig::default()
        },
    );
    c.segments.list = vec![SegmentConfig {
        name: "Blog".into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: "/blog/".into(),
            }],
        }],
    }];
    c
}

struct Setup {
    server: Server,
    script: Script,
    _site: Site,
    bench: Bench,
}

async fn setup_with(change: impl FnOnce(&mut CrawlConfig)) -> Setup {
    let (server, script) = provider().await;
    let site = Site::new(&pages()).await;
    let bench = start(&settings(|s| at(s, "openai", server.base())), &["openai"]);
    let mut c = profile(&site);
    change(&mut c);
    bench.crawl(&c).await;
    Setup {
        server,
        script,
        _site: site,
        bench,
    }
}

async fn setup() -> Setup {
    setup_with(|_| {}).await
}

fn options(change: Value) -> Value {
    let mut out = json!({
        "language": "de", "scope": "all", "audience": "implementation", "segment": null, "examples": true,
    });
    for (k, v) in change.as_object().unwrap() {
        out[k] = v.clone();
    }
    out
}

fn status(result: &Value) -> Vec<String> {
    result["statuses"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

impl Setup {
    /// Dialog „Datenfluss bestätigen“: seine offenen Zeilen für diese Aufgabe.
    async fn open_consents(&self, options: &Value) -> Vec<Value> {
        call(&self.bench.app, "ai.auditPlan", options.clone()).await;
        let view = call(&self.bench.app, "ai.consentStatus", Value::Null).await;
        view["requests"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["row"]["key"]["task"] == TASK)
            .cloned()
            .collect()
    }

    async fn consent(&self, options: &Value) {
        let open = self.open_consents(options).await;
        assert_eq!(open.len(), 1, "der Dialog fragt genau einmal: {open:?}");
        call(
            &self.bench.app,
            "ai.consentGrant",
            json!({"grant": [open[0]["row"]["key"]]}),
        )
        .await;
    }

    async fn run(&self, options: &Value) -> Value {
        call(&self.bench.app, "ai.auditPlan", options.clone()).await;
        outcome(&self.bench.app, "ai.auditRun", json!({"confirmed": true}))
            .await
            .unwrap_or_else(|e| panic!("ai.auditRun: {e:?}"))
    }

    /// Mit Einwilligung; der Plan entsteht.
    async fn plan(&self, options: &Value) -> Value {
        if !self.open_consents(options).await.is_empty() {
            self.consent(options).await;
        }
        let r = self.run(options).await;
        assert_eq!(
            (r["end"].as_str(), r["created"].as_bool()),
            (Some("Completed"), Some(true)),
            "{r}"
        );
        r
    }

    async fn try_export(&self, format: &str, change: Value) -> (Result<Value, CmdError>, PathBuf) {
        let path = self.bench.home.path().join(format!("plan-export.{format}"));
        let _ = std::fs::remove_file(&path);
        let mut args = json!({"format": format, "path": path});
        for (k, v) in change.as_object().unwrap() {
            args[k] = v.clone();
        }
        (
            try_call(&self.bench.app, "ai.auditExport", args).await,
            path,
        )
    }

    async fn export(&self, format: &str) -> Vec<u8> {
        let (result, path) = self.try_export(format, json!({})).await;
        result.unwrap_or_else(|e| panic!("{format}: {e:?}"));
        std::fs::read(path).unwrap()
    }

    async fn facts(&self) -> Value {
        serde_json::from_slice(&self.export("facts").await).unwrap()
    }

    /// Sichtbarer Text je Format.
    async fn texts(&self) -> Vec<(&'static str, String)> {
        vec![
            ("html", tags_removed(&self.export_text("html").await)),
            ("markdown", unmasked(&self.export_text("markdown").await)),
            ("docx", docx(&self.export("docx").await)),
        ]
    }

    async fn export_text(&self, format: &str) -> String {
        String::from_utf8(self.export(format).await).unwrap()
    }

    /// Issues des Tabs „Issues“ mit Treffern: Katalogeintrag, Anzahl, Anteil.
    async fn issues(&self) -> Vec<(&'static CatalogEntry, u64, Option<f64>)> {
        let rows = call(&self.bench.app, "sidebar.issues", json!({})).await;
        rows.as_array()
            .unwrap()
            .iter()
            .filter(|r| r["count"].as_u64() > Some(0))
            .map(|r| {
                let entry = catalog()
                    .iter()
                    .find(|e| r["tab"] == e.tab.as_str() && r["filter"] == e.filter.as_str())
                    .unwrap_or_else(|| panic!("nicht im Katalog: {r}"));
                (entry, r["count"].as_u64().unwrap(), r["pct"].as_f64())
            })
            .collect()
    }

    /// (Status, Fehlerangaben) der Protokollzeilen.
    fn log(&self) -> Vec<Vec<String>> {
        let file = self.bench.file();
        let mut stmt = file
            .conn()
            .prepare(
                "SELECT status, coalesce(error_code, ''), coalesce(error_message, ''), cost_microusd \
                 FROM ai_requests WHERE task = 'audit-summary' ORDER BY id",
            )
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok(vec![
                    r.get::<_, String>(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get::<_, i64>(3)?.to_string(),
                ])
            })
            .unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Lesen der Dateien

fn entities(text: &str) -> String {
    let mut out = text.to_string();
    for (from, to) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&#x27;", "'"),
        ("&apos;", "'"),
        ("&nbsp;", "\u{a0}"),
        ("&amp;", "&"),
    ] {
        out = out.replace(from, to);
    }
    out
}

fn tags_removed(html: &str) -> String {
    let body = &html[html.find("<body").expect("body")..];
    let mut out = String::new();
    let mut inside = false;
    for c in body.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => {
                inside = false;
                out.push('\n');
            }
            c if !inside => out.push(c),
            _ => {}
        }
    }
    entities(&out)
}

/// Markdown ohne Maskierung (`\x` → `x`).
fn unmasked(markdown: &str) -> String {
    let mut out = String::new();
    let mut chars = markdown.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation) {
            continue;
        }
        out.push(c);
    }
    entities(&out)
}

fn docx(bytes: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("DOCX ist ein ZIP");
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .expect("word/document.xml")
        .read_to_string(&mut xml)
        .unwrap();
    // Text steht nur in w:t; ein Absatzende trennt.
    let mut out = String::new();
    let mut rest = xml.replace("</w:p>", "<w:t>\n</w:t>");
    while let Some(i) = rest.find("<w:t") {
        let after = &rest[i + 4..];
        let open = after.find('>').unwrap();
        // `<w:tbl>`, `<w:tc>` … beginnen gleich, sind aber keine Texte.
        if after.starts_with('>') || after.starts_with(' ') {
            let end = after.find("</w:t>").unwrap();
            out.push_str(&after[open + 1..end]);
            rest = after[end + 6..].to_string();
        } else {
            rest = after[open + 1..].to_string();
        }
    }
    entities(&out)
}

/// Issue-IDs der Maßnahmen in der Reihenfolge ihrer Titel.
fn order(text: &str) -> Vec<String> {
    text.split("TITEL<")
        .skip(1)
        .map(|t| t[..t.find('>').unwrap()].to_string())
        .collect()
}

/// Wert zwischen `from` und dem nächsten `;`, als Zahl (deutsche Schreibweise).
fn number_after(text: &str, from: &str) -> Option<f64> {
    let rest = &text[text.find(from).unwrap_or_else(|| panic!("{from} fehlt")) + from.len()..];
    let value: String = rest[..rest.find(';').unwrap()]
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == ',')
        .collect();
    value.replace(',', ".").parse().ok()
}

/// Jeder Text einer Anfrage, auch aus JSON in Texten.
fn strings(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(inner) if inner.is_object() || inner.is_array() => strings(&inner, out),
            _ => {}
        },
        Value::Array(a) => {
            out.push(v.clone());
            a.iter().for_each(|x| strings(x, out));
        }
        Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

/// Listen von Adressen in einer Anfrage.
fn address_lists(seen: &Seen) -> Vec<Vec<String>> {
    let mut lists = Vec::new();
    strings(&seen.json(), &mut lists);
    lists
        .iter()
        .map(|l| {
            l.as_array()
                .unwrap()
                .iter()
                .filter_map(|x| x.as_str())
                .filter(|s| s.starts_with("http"))
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter(|l| !l.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Zahlen und Reihenfolge aus dem Crawl

// spec: AI-106
// Faktendatei = Tab „Issues“ = gerenderte Platzhalter, in jedem Format; Reihenfolge nach Priorität, betroffenen
// indexierbaren URLs, Issue-ID.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn numbers_and_order_come_from_the_crawl() {
    let s = setup().await;
    s.plan(&options(json!({}))).await;
    let issues = s.issues().await;
    assert!(
        issues.len() >= 8,
        "Fixture mit vielen Issues: {}",
        issues.len()
    );
    let facts = s.facts().await;
    let ids: Vec<&String> = facts["issues"].as_object().unwrap().keys().collect();
    let mut expected: Vec<&String> = issues.iter().map(|(e, ..)| &e.id).collect();
    expected.sort();
    assert_eq!(ids, expected);
    for (e, count, pct) in &issues {
        let fact = &facts["issues"][&e.id];
        assert_eq!(fact["count"].as_u64(), Some(*count), "{}", e.id);
        assert_eq!(fact["pct"].as_f64(), *pct, "{}", e.id);
        assert!(fact["indexable_count"].as_u64() <= Some(*count), "{}", e.id);
    }
    // Tote Links sind nie indexierbar.
    let dead = &facts["issues"]["response-codes-internal-client-error-4xx"];
    assert_eq!(dead["count"], json!(HOSTILE_PATHS.len() + 2));
    assert_eq!(dead["indexable_count"], json!(0));

    let mut sorted: Vec<_> = issues.iter().map(|(e, ..)| *e).collect();
    sorted.sort_by_key(|e| {
        let rank = ["High", "Medium", "Low"]
            .iter()
            .position(|p| *p == e.priority.as_str());
        let n = facts["issues"][&e.id]["indexable_count"].as_u64().unwrap();
        (rank, std::cmp::Reverse(n), e.id.clone())
    });
    let sorted: Vec<String> = sorted.iter().map(|e| e.id.clone()).collect();
    for (format, text) in s.texts().await {
        assert_eq!(order(&text), sorted, "{format}");
        for (e, count, pct) in &issues {
            let mark = format!("BETROFFEN<{}>", e.id);
            assert_eq!(
                number_after(&text, &mark),
                Some(*count as f64),
                "{format} {mark}"
            );
            let at = text.find(&mark).unwrap();
            let shown = number_after(&text[at..], "ANTEIL");
            match pct {
                Some(p) => assert!(
                    (shown.expect("Anteil") - p).abs() < 0.006,
                    "{format} {}: {shown:?} statt {p}",
                    e.id
                ),
                None => assert_eq!(shown, None, "{format} {}", e.id),
            }
        }
        assert!(!text.contains("{{"), "{format}");
    }
}

// spec: AI-106
// spec: OUT-080
// Kennzahlen der Faktendatei = Report „Crawl Overview“.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn key_figures_equal_the_crawl_overview() {
    let s = setup().await;
    // Der Report setzt eine gelaufene Crawl-Analyse voraus; sie läuft vor dem Plan, damit beide denselben Stand zählen.
    outcome(&s.bench.app, "analysis.start", json!({"steps": null}))
        .await
        .unwrap_or_else(|e| panic!("analysis.start: {e:?}"));
    s.plan(&options(json!({}))).await;
    let facts = s.facts().await;
    let dir = tempfile::tempdir().unwrap();
    let r = outcome(
        &s.bench.app,
        "export.report",
        json!({"name": "Crawl Overview", "dir": dir.path(), "format": "csv", "singleWorkbook": false}),
    )
    .await
    .unwrap_or_else(|e| panic!("Crawl Overview: {e:?}"));
    let (header, rows) =
        acceptance_e_support::table(&std::fs::read_to_string(r["path"].as_str().unwrap()).unwrap());
    assert_eq!(header[..4], ["Section", "Item", "URLs", "% of Total"]);
    let report: BTreeMap<(String, String), (String, String)> = rows
        .into_iter()
        .map(|r| ((r[0].clone(), r[1].clone()), (r[2].clone(), r[3].clone())))
        .collect();
    let overview = facts["overview"].as_array().unwrap();
    assert!(overview.len() > 20, "{}", overview.len());
    for f in overview {
        let key = (
            f["section"].as_str().unwrap().to_string(),
            f["item"].as_str().unwrap().to_string(),
        );
        let (urls, pct) = &report[&key];
        assert_eq!(f["urls"].as_f64(), urls.parse().ok(), "{key:?}");
        assert_eq!(f["pct"].as_f64(), pct.parse().ok(), "{key:?}");
    }
    assert!(overview.iter().any(|f| f["item"] == "Total URLs Crawled"));
}

// spec: AI-106
// Die Ansicht markiert datengebundene Zahlen mit ihrem Schlüssel der Faktendatei; jede steht dort mit demselben Wert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_marked_number_stands_in_the_facts() {
    fn collect(v: &Value, out: &mut Vec<(String, String)>) {
        if let (Some(key), Some(text)) = (v["number"]["key"].as_str(), v["number"]["text"].as_str())
        {
            out.push((key.into(), text.into()));
        }
        match v {
            Value::Array(a) => a.iter().for_each(|x| collect(x, out)),
            Value::Object(o) => o.values().for_each(|x| collect(x, out)),
            _ => {}
        }
    }
    let s = setup().await;
    s.plan(&options(json!({}))).await;
    let facts = s.facts().await;
    let view = call(&s.bench.app, "ai.auditGet", Value::Null).await;
    let mut numbers = Vec::new();
    collect(&view["plan"]["blocks"], &mut numbers);
    let mut compared = 0;
    for (key, text) in &numbers {
        let Some((id, name)) = key.strip_prefix("issues.").and_then(|k| k.rsplit_once('.')) else {
            continue;
        };
        let fact = facts["issues"][id][name]
            .as_f64()
            .unwrap_or_else(|| panic!("{key} fehlt in der Faktendatei"));
        let shown = number_after(&format!("#{text};"), "#").unwrap();
        assert!((shown - fact).abs() < 0.006, "{key}: {text} statt {fact}");
        compared += 1;
    }
    // Je Maßnahme mindestens Anzahl in der Tabelle und in der Begründung.
    assert!(
        compared >= 2 * facts["issues"].as_object().unwrap().len(),
        "{compared} von {}",
        numbers.len()
    );
}

// spec: AI-106
// Zwei verschiedene Antworten zur selben Datenlage: gleiche Reihenfolge, gleiche Zahlen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_different_answer_keeps_order_and_numbers() {
    let s = setup().await;
    s.plan(&options(json!({}))).await;
    let (first, facts) = (s.texts().await, s.facts().await);
    s.script.set(|ids, _| {
        let mut actions: Vec<Value> = ids.iter().rev().map(|id| action(id)).collect();
        actions
            .iter_mut()
            .for_each(|a| a["steps"] = json!(["Priorität High: zuerst erledigen"]));
        responses(&answer(actions).to_string())
    });
    // Andere Zielgruppe, damit der Cache nicht antwortet (AI-015).
    s.plan(&options(json!({"audience": "management"}))).await;
    assert_eq!(
        runs(&s.server).len() % 2,
        0,
        "beide Läufe fragen gleich oft"
    );
    assert_eq!(s.facts().await, facts);
    for ((format, a), (_, b)) in first.iter().zip(s.texts().await) {
        assert!(!order(a).is_empty());
        assert_eq!(order(a), order(&b), "{format}");
    }
}

// spec: AI-106
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_scope_limits_the_plan_to_the_most_important_issues() {
    let s = setup().await;
    s.plan(&options(json!({}))).await;
    let all = order(&s.texts().await[0].1);
    assert!(all.len() > 10, "Fixture mit mehr als 10 Issues: {all:?}");
    s.plan(&options(json!({"scope": "top10"}))).await;
    assert_eq!(order(&s.texts().await[0].1), all[..10]);
}

// spec: AI-106
// Mit Segment zählen nur dessen URLs; der Bericht nennt es.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_segment_plan_counts_only_its_urls() {
    let s = setup().await;
    s.plan(&options(json!({"segment": "Blog"}))).await;
    let facts = s.facts().await;
    let issues = facts["issues"].as_object().unwrap();
    assert!(!issues.is_empty());
    assert!(
        issues.values().all(|f| f["count"].as_u64() <= Some(2)),
        "das Segment hat zwei URLs: {issues:?}"
    );
    assert!(!issues.contains_key("response-codes-internal-client-error-4xx"));
    for (format, text) in s.texts().await {
        assert!(text.contains("Blog"), "{format}");
    }
    let bad = try_call(
        &s.bench.app,
        "ai.auditPlan",
        options(json!({"segment": "gibt-es-nicht"})),
    )
    .await;
    assert!(bad.is_err());
}

// ---------------------------------------------------------------------------------------------------------------
// Falsche, fehlende und kaputte Antworten

// spec: AI-106
// Erfundene Zahlen in Fazit, Titel, Begründung und Schritten: ersetzt, markiert, im Protokoll vermerkt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invented_numbers_never_reach_a_file() {
    let s = setup().await;
    s.plan(&options(json!({"scope": "top10"}))).await;
    let clean = s.log();
    for (format, text) in s.texts().await {
        assert!(!text.contains("Text geprüft"), "{format} ohne Eingriff");
    }
    s.script.set(|ids, _| {
        let mut actions: Vec<Value> = ids.iter().map(|id| action(id)).collect();
        actions[0]["title"] = json!(format!("TITEL<{}> für 98.761 Seiten", ids[0]));
        actions[0]["rationale"] =
            json!("Betrifft 98.762 URLs, rund 87,63 % davon. Status 404 bleibt.");
        actions[0]["steps"] = json!([
            "Prüfen Sie 98.764 Links",
            "Setzen Sie eine 301-Weiterleitung"
        ]);
        let mut out = answer(actions);
        out["summary"] = json!("Es gibt 98.765 Fehler seit 2024.");
        responses(&out.to_string())
    });
    let r = s
        .plan(&options(
            json!({"scope": "top10", "audience": "management"}),
        ))
        .await;
    assert_eq!(r["removedNumbers"], json!(5), "{r}");
    for (format, text) in s.texts().await {
        for n in ["98.76", "87,63"] {
            assert!(!text.contains(n), "{format}: {n}");
        }
        assert_eq!(text.matches(REMOVED).count(), 5, "{format}");
        assert!(text.contains("Text geprüft"), "{format}");
        for kept in ["Status 404 bleibt", "301-Weiterleitung", "seit 2024"] {
            assert!(text.contains(kept), "{format}: {kept}");
        }
    }
    let log = s.log();
    assert_eq!(log.len(), 2 * clean.len());
    assert_ne!(
        log[clean.len()..]
            .iter()
            .map(|r| &r[..3])
            .collect::<Vec<_>>(),
        clean.iter().map(|r| &r[..3]).collect::<Vec<_>>(),
        "das Protokoll vermerkt den Eingriff"
    );
}

// spec: AI-106
// Verweise auf unbekannte IDs entfallen, auch als Platzhalter; keine Maßnahme ohne echtes Issue.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_issue_ids_never_reach_a_file() {
    let s = setup().await;
    s.script.set(|ids, _| {
        let mut actions: Vec<Value> = ids.iter().map(|id| action(id)).collect();
        actions[0]["issue_ids"] = json!([ids[0], "erfundene-kennung"]);
        actions[0]["steps"] =
            json!(["Anzahl {{count:erfundene-kennung}} und {{pct:erfundene-kennung}}"]);
        let mut invented = action("erfundene-kennung");
        invented["rationale"] = json!("NURERFUNDEN");
        actions.insert(0, invented);
        responses(&answer(actions).to_string())
    });
    s.plan(&options(json!({}))).await;
    let mut known: Vec<String> = s
        .issues()
        .await
        .iter()
        .map(|(e, ..)| e.id.clone())
        .collect();
    known.sort();
    for (format, text) in s.texts().await {
        assert!(!text.contains("erfundene-kennung"), "{format}");
        assert!(!text.contains("NURERFUNDEN"), "{format}");
        assert!(!text.contains("{{"), "{format}");
        let mut ids = order(&text);
        ids.sort();
        assert_eq!(ids, known, "{format}");
    }
}

// spec: AI-106
// Das Modell lässt Maßnahmen weg: „alle Issues“ bleiben im Plan, in der Reihenfolge und mit den Zahlen des Crawls.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_actions_do_not_hide_issues() {
    let s = setup().await;
    s.plan(&options(json!({}))).await;
    let facts = s.facts().await;
    let actions = |view: &Value| {
        let blocks = view["plan"]["blocks"].as_array().unwrap();
        blocks
            .iter()
            .filter(|b| b.get("subsection").is_some())
            .count()
    };
    let full = actions(&call(&s.bench.app, "ai.auditGet", Value::Null).await);
    assert_eq!(full, facts["issues"].as_object().unwrap().len());
    s.script.set(|ids, _| {
        let last = ids.last().unwrap();
        responses(&answer(vec![action(last)]).to_string())
    });
    s.plan(&options(json!({"audience": "management"}))).await;
    assert_eq!(s.facts().await, facts);
    assert_eq!(
        actions(&call(&s.bench.app, "ai.auditGet", Value::Null).await),
        full
    );
    for (format, text) in s.texts().await {
        assert!(
            !order(&text).is_empty(),
            "{format}: die gelieferte Maßnahme fehlt"
        );
    }
}

// spec: AI-021
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_broken_answer_is_repaired_once() {
    let s = setup().await;
    s.script.set(|ids, n| match n {
        0 => responses("{\"summary\": \"abgebro"),
        _ => responses(&plain(ids).to_string()),
    });
    s.plan(&options(json!({"scope": "top10"}))).await;
    assert_eq!(runs(&s.server).len(), 2);
    assert_eq!(s.log().len(), 2, "beide Anfragen stehen im Protokoll");
    assert_eq!(order(&s.texts().await[0].1).len(), 10);
}

// spec: AI-021
// spec: AI-020
// Dauerhaft kein JSON, falscher Aufbau oder fremde Felder: zwei Anfragen, kein Plan, keine Datei.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unusable_answers_create_no_plan() {
    let s = setup().await;
    s.consent(&options(json!({}))).await;
    for (i, scope) in ["top10", "top20"].into_iter().enumerate() {
        s.script.set(move |ids, _| match i {
            0 => responses("Hier ist Ihr Plan: 1.234 Seiten"),
            _ => {
                let mut out = plain(ids);
                out["actions"][0]["effort"] = json!("XL");
                out["zusatz"] = json!(1);
                responses(&out.to_string())
            }
        });
        let before = runs(&s.server).len();
        let r = s.run(&options(json!({"scope": scope}))).await;
        assert_eq!(runs(&s.server).len() - before, 2, "{r}");
        assert_eq!(r["created"], json!(false), "{r}");
        assert_eq!(status(&r), ["Error: Invalid output"], "{r}");
        let view = call(&s.bench.app, "ai.auditGet", Value::Null).await;
        assert_eq!(view["plan"], Value::Null);
        for format in ["html", "markdown", "docx", "facts"] {
            let (result, path) = s.try_export(format, json!({})).await;
            assert!(result.is_err(), "{format}");
            assert!(!path.exists(), "{format}");
        }
    }
}

// spec: AI-020
// spec: AI-021
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_cut_at_the_output_limit_is_not_repaired() {
    let s = setup().await;
    s.script.set(|_, _| cut_off());
    s.consent(&options(json!({}))).await;
    let r = s.run(&options(json!({"scope": "top10"}))).await;
    assert_eq!(runs(&s.server).len(), 1, "{r}");
    assert_eq!(r["created"], json!(false), "{r}");
    assert_eq!(status(&r), ["Error: Output limit reached"], "{r}");
}

// ---------------------------------------------------------------------------------------------------------------
// Einwilligung, gesendete Daten, Budget

// spec: AI-018
// spec: AI-020
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_consent_nothing_is_sent() {
    let s = setup().await;
    let with = options(json!({}));
    let without = options(json!({"examples": false}));
    let r = s.run(&without).await;
    assert_eq!(status(&r), ["Pending (consent)"], "{r}");
    assert!(runs(&s.server).is_empty());

    // Einwilligung ohne Adressen; mit Adressen kommt ein Feld hinzu: neue Frage vor dem Senden.
    s.consent(&without).await;
    assert!(s.open_consents(&without).await.is_empty());
    let open = s.open_consents(&with).await;
    assert_eq!(open.len(), 1);
    assert!(!open[0]["addedFields"].as_array().unwrap().is_empty());
    let r = s.run(&with).await;
    assert_eq!(status(&r), ["Pending (consent)"], "{r}");
    assert!(runs(&s.server).is_empty());

    s.plan(&with).await;
    let sent = runs(&s.server).len();
    assert!(sent > 0);
    // Widerruf stoppt wieder.
    call(
        &s.bench.app,
        "ai.consentGrant",
        json!({"revokeProvider": "openai"}),
    )
    .await;
    let r = s.run(&options(json!({"audience": "management"}))).await;
    assert_eq!(status(&r), ["Pending (consent)"], "{r}");
    assert_eq!(runs(&s.server).len(), sent);
}

// spec: AI-106
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_example_addresses_no_url_of_the_crawl_is_sent() {
    let s = setup().await;
    s.plan(&options(json!({"examples": false}))).await;
    let sent = runs(&s.server);
    assert!(!sent.is_empty());
    for r in &sent {
        for part in ["e.test", "kaputt", "tot-1", "a.html", "/blog/"] {
            assert!(!r.body.contains(part), "{part} gesendet");
        }
        assert!(address_lists(r).is_empty());
    }
}

// spec: AI-106
// spec: AI-018
// Höchstens fünf Adressen je Issue (es gibt sieben tote Links), nie Seitentext oder Title; `store: false` (AI-018, Q00).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn at_most_five_addresses_per_issue_and_no_page_content_are_sent() {
    let s = setup().await;
    s.plan(&options(json!({}))).await;
    let sent = runs(&s.server);
    let lists: Vec<Vec<String>> = sent.iter().flat_map(address_lists).collect();
    assert!(lists.iter().any(|l| l.len() == 5), "{lists:?}");
    assert!(lists.iter().all(|l| l.len() <= 5), "{lists:?}");
    for r in &sent {
        assert!(!r.body.contains("MARKTEXT"), "Seitentext gesendet");
        assert!(!r.body.contains("MARKTITEL"), "Title gesendet");
        assert_eq!(r.json()["store"], json!(false));
    }
}

// spec: AI-013
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_budget_of_zero_sends_nothing() {
    let s = setup_with(|c| c.ai.budget.crawl = MicroUsd(0)).await;
    s.consent(&options(json!({}))).await;
    let r = s.run(&options(json!({}))).await;
    assert_eq!(status(&r), ["Budget exceeded"], "{r}");
    assert_eq!(r["created"], json!(false), "{r}");
    assert!(runs(&s.server).is_empty());
}

// spec: AI-013
// spec: AI-014
// Ein Teilbudget der Aufgabe unter dem Preis einer Anfrage sperrt sie; sonst zählt die Antwort zum Verbrauch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_task_budget_applies_and_costs_are_logged() {
    let s = setup_with(|c| {
        c.ai.budget
            .tasks
            .entry("ai".into())
            .or_default()
            .insert(TASK.into(), MicroUsd(1));
    })
    .await;
    s.consent(&options(json!({}))).await;
    let r = s.run(&options(json!({}))).await;
    assert_eq!(status(&r), ["Budget exceeded"], "{r}");
    assert!(runs(&s.server).is_empty());

    let s = setup().await;
    s.plan(&options(json!({"scope": "top10"}))).await;
    // 1.000 × 0,10 + 500 × 0,50 USD je 1 Mio. Tokens (AI-010) = 350 µUSD.
    let log = s.log();
    assert_eq!(log.len(), 1);
    assert_eq!((log[0][0].as_str(), log[0][3].as_str()), ("Success", "350"));
    let cost = call(&s.bench.app, "ai.costBudget", Value::Null).await;
    assert_eq!(cost["spentMicroUsd"], json!(350), "{cost}");
}

// spec: AI-106
// „Modell (Aufgabe `audit-summary`)“ gehört zur Konfiguration: Die Modellwahl muss die Aufgabe anbieten.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_model_choice_offers_the_task() {
    let s = setup().await;
    let view = call(&s.bench.app, "ai.settingsGet", Value::Null).await;
    fn find(v: &Value) -> Option<Value> {
        match v {
            Value::Object(o) if v["task"] == TASK && o.contains_key("offered") => Some(v.clone()),
            Value::Object(o) => o.values().find_map(find),
            Value::Array(a) => a.iter().find_map(find),
            _ => None,
        }
    }
    let row = find(&view).unwrap_or_else(|| panic!("Zeile {TASK} fehlt: {view}"));
    assert_eq!(row["offered"], json!(true), "{row}");
}

// ---------------------------------------------------------------------------------------------------------------
// Dateien

// spec: AI-107
// spec: AI-106
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hostile_urls_and_answers_stay_text_in_the_files() {
    let s = setup().await;
    s.script.set(|ids, _| {
        let mut actions: Vec<Value> = ids.iter().map(|id| action(id)).collect();
        actions[0]["title"] = json!(format!("TITEL<{}> </h2><script>alert(1)</script>", ids[0]));
        actions[0]["rationale"] =
            json!("[Klick](https://evil.example/) ![x](https://evil.example/p.png) | a | b |");
        actions[0]["steps"] = json!(["\u{1b}[31mrot\u{0}\u{8}", "<img src=x onerror=alert(1)>"]);
        responses(&answer(actions).to_string())
    });
    s.plan(&options(json!({}))).await;
    let html = s.export_text("html").await;
    let lower = html.to_lowercase();
    for bad in [
        "<script",
        "<img",
        "<iframe",
        "href=\"javascript:",
        "src=\"http",
        "href=\"https://evil",
    ] {
        assert!(!lower.contains(bad), "{bad}");
    }
    let markdown = s.export_text("markdown").await;
    for bad in ["[Klick](https", "![x](https"] {
        assert!(!markdown.contains(bad), "{bad}");
    }
    for (i, _) in markdown.match_indices('<') {
        // Rohes `<` nur maskiert oder als Verweis auf die Website selbst.
        assert!(
            markdown[..i].ends_with('\\') || markdown[i + 1..].starts_with(&url("/")),
            "{}",
            &markdown[i..]
        );
    }
    for text in [&html, &markdown] {
        assert!(!text
            .chars()
            .any(|c| c.is_control() && !"\n\r\t".contains(c)));
    }
    for (format, text) in s.texts().await {
        // Der tote Link mit Tabellenzeichen steht als Beispieladresse vollständig im Bericht.
        assert!(
            text.contains("/kaputt"),
            "{format}: Beispieladressen fehlen"
        );
        assert!(text.contains("alert(1)"), "{format}: Text verloren");
        assert!(!text.contains('\u{1b}'), "{format}");
    }
}

// spec: AI-106
// spec: AI-107
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_english_plan_has_english_fixed_texts_in_every_file() {
    let s = setup().await;
    s.plan(&options(json!({"language": "en", "examples": false})))
        .await;
    // Die Mock-Antwort selbst ist deutsch; ihre Texte zählen nicht.
    for (format, text) in s.texts().await {
        for word in [
            "Kurzfazit",
            "Kennzahlen",
            "Maßnahmen",
            "Priorität",
            "Aufwand",
            "Anhang",
            "Schritte",
        ] {
            assert!(!text.contains(word), "{format}: {word}");
        }
        assert!(text.contains("English"), "{format}");
        assert!(text.contains("gpt-6-luna"), "{format}");
    }
}

// spec: AI-107
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn logo_and_colour_are_checked_before_writing() {
    let s = setup().await;
    s.plan(&options(json!({"scope": "top10"}))).await;
    let logo = s.bench.home.path().join("logo.png");
    std::fs::write(&logo, "<script>alert(1)</script>").unwrap();
    for change in [
        json!({"logoPath": logo}),
        json!({"logoPath": s.bench.home.path().join("fehlt.png")}),
        json!({"headingColor": "red;}</style><script>"}),
    ] {
        for format in ["html", "docx"] {
            let (result, path) = s.try_export(format, change.clone()).await;
            assert!(result.is_err(), "{format} {change}");
            assert!(!path.exists(), "{format} {change}");
        }
    }
    let (result, path) = s
        .try_export("html", json!({"headingColor": "#12ab9f"}))
        .await;
    result.unwrap();
    let html = std::fs::read_to_string(path).unwrap();
    assert!(html.to_lowercase().contains("#12ab9f"));
}

/// Text eines PDF; ein unlesbares oder leeres PDF ist ein Fehler.
fn pdf_text(bytes: &[u8]) -> String {
    let mut cfg = CrawlConfig::default();
    cfg.pdf.store = true;
    let r = os_parse::pdf::parse(bytes, &os_parse::ParseConfig::from_crawl_config(&cfg));
    assert_eq!(r.error, None);
    for link in &r.links {
        assert!(link.href_raw.starts_with(&url("/")), "{}", link.href_raw);
    }
    r.text.expect("durchsuchbarer Text")
}

/// Titel der Lesezeichen (`/Title` als Klartext oder UTF-16).
fn bookmarks(bytes: &[u8]) -> Vec<String> {
    let raw: String = bytes.iter().map(|b| *b as char).collect();
    raw.split("/Title")
        .skip(1)
        .filter_map(|t| {
            let t = t.trim_start();
            if let Some(hex) = t.strip_prefix('<') {
                let units: Vec<u16> = hex.as_bytes()[..hex.find('>')?]
                    .chunks(4)
                    .filter_map(|c| u16::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
                    .filter(|u| *u != 0xfeff)
                    .collect();
                return Some(String::from_utf16_lossy(&units));
            }
            let t = t.strip_prefix('(')?;
            Some(t[..t.find(')')?].to_string())
        })
        .collect()
}

// spec: AI-107
// Rendering-Test mit echtem Chromium; ohne Chromium schlägt er fehl.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_pdf_has_searchable_text_and_bookmarks() {
    let s = setup().await;
    // Je Anfrage (höchstens 20 Issues) trägt eine Maßnahme fremdes Markup statt der Marke BETROFFEN.
    let replaced = Arc::new(Mutex::new(Vec::new()));
    let log = replaced.clone();
    s.script.set(move |ids, _| {
        log.lock().unwrap().push(ids[0].clone());
        let mut actions: Vec<Value> = ids.iter().map(|id| action(id)).collect();
        actions[0]["rationale"] =
            json!("<script>document.title='LIEF'</script><a href=\"https://evil.example/\">x</a>");
        responses(&answer(actions).to_string())
    });
    s.plan(&options(json!({}))).await;
    let bytes = s.export("pdf").await;
    assert!(bytes.starts_with(b"%PDF-"));
    let dense = |t: &str| -> String { t.chars().filter(|c| !c.is_whitespace()).collect() };
    let text = dense(&pdf_text(&bytes));
    let html = dense(&s.texts().await[0].1);
    assert_eq!(order(&text), order(&html));
    let replaced = replaced.lock().unwrap().clone();
    let markup = "document.title='LIEF'";
    assert_eq!(html.matches(markup).count(), replaced.len(), "{replaced:?}");
    assert_eq!(text.matches(markup).count(), replaced.len(), "{replaced:?}");
    for (e, count, _) in s.issues().await {
        let mark = format!("BETROFFEN<{}>", e.id);
        let expected = !replaced.contains(&e.id);
        assert_eq!(html.contains(&mark), expected, "HTML: {mark}");
        assert_eq!(
            text.contains(&mark),
            expected,
            "PDF, im HTML richtig: {mark}"
        );
        if expected {
            assert_eq!(number_after(&text, &mark), Some(count as f64), "{mark}");
        }
    }
    assert!(text.contains("FAZITMARKE"));
    let marks = bookmarks(&bytes);
    for section in ["Kurzfazit", "Kennzahlen", "Maßnahmen", "Anhang"] {
        assert!(marks.iter().any(|m| m == section), "{section}: {marks:?}");
    }
    assert!(!marks.iter().any(|m| m.contains("LIEF")), "{marks:?}");
}

// spec: AI-107
// Ohne Chromium: klare Meldung statt einer leeren Datei; die übrigen Formate bleiben.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_chromium_only_the_pdf_fails() {
    let missing: &Path = Path::new("fehlt/chromium");
    let s = setup_with(|c| c.rendering.chromium_path = Some(missing.display().to_string())).await;
    s.plan(&options(json!({"scope": "top10"}))).await;
    let (result, path) = s.try_export("pdf", json!({})).await;
    let error = result.expect_err("ohne Chromium kein PDF");
    assert!(error.message_key.contains("chromium"), "{error:?}");
    assert!(!path.exists());
    for format in ["html", "markdown", "docx"] {
        assert!(!s.export(format).await.is_empty(), "{format}");
    }
}

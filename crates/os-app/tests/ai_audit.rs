//! Maßnahmenplan in der App vom Crawl bis zu den Exportdateien (08 AI-106, AI-107): Fixture-Site `ai/site`, Antwort des
//! ai-mock `m01-plan` (`mock-answers.d/m01.json`), gewählt über den Namen eines Segments.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::io::Read;

use os_app::dto::{ErrorCode, OpState};
use os_app::App;
use os_model::{CrawlConfig, SegmentCondition, SegmentConfig, SegmentGroup, SegmentOp};
use serde_json::{json, Value};
use support::*;

const SEGMENT: &str = "MOCK-ID:m01-plan";

struct Bench {
    dir: tempfile::TempDir,
    mock: Mock,
    app: App,
}

async fn bench() -> Bench {
    bench_with(|_| ()).await
}

async fn bench_with(change: impl FnOnce(&mut CrawlConfig)) -> Bench {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    // Kein installiertes Chromium: Der PDF-Export muss es melden.
    cfg.rendering.chromium_path = Some(dir.path().join("kein-chromium").display().to_string());
    cfg.segments.list = vec![SegmentConfig {
        name: SEGMENT.into(),
        color: "#336699".into(),
        groups: vec![SegmentGroup {
            conditions: vec![SegmentCondition {
                field: "Address".into(),
                op: SegmentOp::Contains,
                value: "ai.test".into(),
            }],
        }],
    }];
    change(&mut cfg);
    let path = crawled(dir.path(), &cfg).await;
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    open_in(&app, &path);
    Bench { dir, mock, app }
}

impl Bench {
    async fn call(&self, name: &str, args: Value) -> Value {
        call(&self.app, name, args)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }
    /// Stimmt allem zu, was die Datenflussübersicht nennt (wie der Dialog).
    async fn grant(&self) {
        let status = self.call("ai.consentStatus", Value::Null).await;
        let keys: Vec<Value> = status["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["row"]["key"].clone())
            .collect();
        assert!(!keys.is_empty(), "{status}");
        self.call("ai.consentGrant", json!({ "grant": keys })).await;
    }
    async fn run(&self) -> Value {
        let handle = self.call("ai.auditRun", json!({"confirmed": true})).await;
        let op = wait_op(&self.app, &handle).await;
        assert_eq!(op.state, OpState::Done, "{op:?}");
        serde_json::to_value(op.result).unwrap()
    }
    fn file(&self, name: &str) -> std::path::PathBuf {
        self.dir.path().join(name)
    }
}

// spec: AI-106, AI-107, AI-012, AI-018, OUT-008
#[tokio::test]
async fn a_crawl_becomes_a_plan_and_every_file_shows_the_same_actions() {
    let b = bench().await;
    let empty = b.call("ai.auditGet", Value::Null).await;
    assert_eq!(empty, json!({"segments": [SEGMENT], "plan": null}));
    let options = json!({"language": "de", "scope": "all", "segment": SEGMENT, "examples": false});
    b.call("ai.auditPlan", options).await;

    // Ohne Einwilligung geht nichts hinaus.
    let refused = b.run().await;
    assert_eq!(
        (&refused["created"], b.mock.log().len()),
        (&json!(false), 0)
    );
    b.grant().await;
    let estimate = b
        .call("ai.costEstimate", json!({"tasks": ["audit-summary"]}))
        .await;
    assert_eq!(b.mock.log().len(), 0, "{estimate}");
    let result = b.run().await;
    assert_eq!(
        (&result["end"], &result["created"]),
        (&json!("Completed"), &json!(true)),
        "{result}"
    );
    assert!(result["removedNumbers"].as_u64().unwrap() >= 1, "{result}");
    let log = b.mock.log();
    assert_eq!(log.len() as u64, result["requests"].as_u64().unwrap());
    assert!(
        log.iter().all(|r| !r.body.contains("http://ai.test")),
        "Beispieladressen sind aus"
    );

    let state = b.call("ai.auditGet", Value::Null).await;
    let plan = &state["plan"];
    assert_eq!(plan["title"], "Maßnahmenplan");
    assert!(plan["fileName"]
        .as_str()
        .unwrap()
        .starts_with("ai_action_plan"));
    let headings: Vec<String> = plan["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["subsection"].as_array())
        .map(|line| line.iter().filter_map(|p| p["text"].as_str()).collect())
        .collect();
    assert!(
        headings.len() > 1 && headings[0].starts_with("1. "),
        "{headings:?}"
    );

    for (format, name) in [
        ("markdown", "p.md"),
        ("html", "p.html"),
        ("docx", "p.docx"),
        ("facts", "f.json"),
    ] {
        let path = b.file(name);
        let args = json!({"format": format, "path": path, "headingColor": "#1A2B3C"});
        assert_eq!(b.call("ai.auditExport", args).await["path"], json!(path));
    }
    let read = |name: &str| std::fs::read_to_string(b.file(name)).unwrap();
    assert_eq!(read("p.md").matches("\n### ").count(), headings.len());
    assert_eq!(read("p.html").matches("<h3>").count(), headings.len());
    for text in [read("p.md"), read("p.html")] {
        assert!(!text.contains("4711"), "{text}");
    }
    let facts: Value = serde_json::from_str(&read("f.json")).unwrap();
    assert!(facts["issues"].as_object().unwrap().len() >= headings.len());
    let mut zip = zip::ZipArchive::new(std::fs::File::open(b.file("p.docx")).unwrap()).unwrap();
    let mut document = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut document)
        .unwrap();
    assert_eq!(document.matches("\"Heading2\"").count(), headings.len());
}

// spec: AI-107, AI-106
#[tokio::test]
async fn wrong_settings_and_missing_parts_are_named() {
    let b = bench().await;
    let fail = |name: &'static str, args: Value| {
        let app = &b.app;
        async move { call(app, name, args).await.unwrap_err() }
    };
    let unknown = fail("ai.auditPlan", json!({"segment": "fehlt"})).await;
    assert_eq!(unknown.message_key, "err-ai-audit-segment");
    let args = |format: &str| json!({"format": format, "path": b.file("x")});
    assert_eq!(
        fail("ai.auditExport", args("html")).await.message_key,
        "err-ai-audit-no-plan"
    );

    b.call("ai.auditPlan", json!({"segment": SEGMENT})).await;
    b.grant().await;
    b.run().await;
    let pdf = fail("ai.auditExport", args("pdf")).await;
    assert_eq!(
        (pdf.code, &*pdf.message_key),
        (ErrorCode::Unsupported, "err-ai-audit-pdf-chromium")
    );
    let mut color = args("html");
    color["headingColor"] = json!("rot");
    assert_eq!(
        fail("ai.auditExport", color).await.message_key,
        "err-ai-audit-color"
    );
    std::fs::write(b.file("logo.png"), "kein Bild").unwrap();
    let mut logo = args("html");
    logo["logoPath"] = json!(b.file("logo.png"));
    assert_eq!(
        fail("ai.auditExport", logo).await.message_key,
        "err-ai-audit-logo"
    );
    assert!(!b.file("x").exists());
}

// spec: AI-106, CRAWL-134
#[tokio::test]
async fn segments_waiting_for_the_analysis_are_named_instead_of_counted_as_zero() {
    let b = bench_with(|cfg| {
        let mut waiting = cfg.segments.list[0].clone();
        waiting.name = "Wartet".into();
        waiting.groups[0].conditions[0] = SegmentCondition {
            field: "Link Score".into(),
            op: SegmentOp::GreaterThan,
            value: "0".into(),
        };
        cfg.segments.list.push(waiting);
    })
    .await;
    b.call("ai.auditPlan", json!({"segment": SEGMENT})).await;
    b.grant().await;
    let result = b.run().await;
    assert_eq!(result["pendingSegments"], json!(["Wartet"]), "{result}");
    let sent = b.mock.log().len();

    b.call("ai.auditPlan", json!({"segment": "Wartet"})).await;
    let handle = b.call("ai.auditRun", json!({"confirmed": true})).await;
    let op = wait_op(&b.app, &handle).await;
    assert_eq!(
        op.error.unwrap().message_key,
        "err-ai-audit-segment-pending"
    );
    assert_eq!(b.mock.log().len(), sent);
}

//! Redirect-Mapping in der App vom Crawl bis zur Exportdatei (08 AI-080 bis AI-084): alter Shop mit 60 Seiten, neuer Shop mit
//! 45 Seiten (`tests/fixtures/ai/relaunch`), Vektoren und Antworten aus `mock-answers.d/r01.json`.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "ai_run_support.rs"]
mod support;

use std::path::{Path, PathBuf};

use os_app::dto::OpState;
use os_app::App;
use os_engine::testing::{crawl_fixture_with, test_deps};
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::*;

const OLD: &str = "http://www.alt.test";
const NEW: &str = "http://www.neu.test";

async fn site(dir: &Path, name: &str, cfg: CrawlConfig) -> PathBuf {
    let fx = crawl_fixture_with(
        &format!("ai/relaunch/{name}"),
        &format!(
            "http://www.{}.test/",
            if name == "old" { "alt" } else { "neu" }
        ),
        cfg,
        test_deps(),
    )
    .await;
    fx.file.checkpoint_and_truncate().unwrap();
    drop(fx.file);
    let target = dir.join(format!("{name}.ospider"));
    std::fs::copy(fx.dir.path().join("crawl.ospider"), &target).unwrap();
    target
}

struct Bench {
    dir: tempfile::TempDir,
    mock: Mock,
    app: App,
    old: PathBuf,
    new: PathBuf,
}

/// Beide Crawls, der neue ist geöffnet; mit `embeddings` haben seine Seiten Vektoren.
async fn bench(embeddings: bool) -> Bench {
    let dir = tempfile::tempdir().unwrap();
    let mock = Mock::start().await;
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.ai.enabled = true;
    if embeddings {
        // Decisions-API; die Vorgabe der Aufgabe (Responses) prüft `the_default_model_confirms_with_a_structured_answer`.
        let model = os_model::config::ModelChoice {
            provider: "openai".into(),
            model: "gpt-6-luna".into(),
            endpoint: "decisions".into(),
        };
        let task = cfg.ai.tasks.entry("redirect-confirm".into()).or_default();
        task.model = Some(model);
    }
    let old = site(dir.path(), "old", cfg.clone()).await;
    cfg.embeddings.enabled = embeddings;
    let new = site(dir.path(), "new", cfg).await;
    let app = app_with(&dir.path().join("home"), &mock, true, NO_CONFIRMATION);
    open_in(&app, &new);
    let bench = Bench {
        dir,
        mock,
        app,
        old,
        new,
    };
    if embeddings {
        bench.grant().await;
        let args = json!({"tasks": ["embedding"], "confirmed": true});
        let handle = call(&bench.app, "ai.semanticRun", args).await.unwrap();
        let op = wait_op(&bench.app, &handle).await;
        assert_eq!(op.state, OpState::Done, "{op:?}");
    }
    bench
}

impl Bench {
    /// Stimmt allem zu, was die Datenflussübersicht nennt (wie der Dialog).
    async fn grant(&self) {
        // Wie die Oberfläche: Der erste Aufruf meldet die Quellen des Datenflusses an.
        self.call("ai.costBudget", Value::Null).await;
        let status = self.call("ai.consentStatus", Value::Null).await;
        let keys: Vec<Value> = status["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["row"]["key"].clone())
            .collect();
        self.call("ai.consentGrant", json!({ "grant": keys })).await;
    }
    async fn call(&self, name: &str, args: Value) -> Value {
        call(&self.app, name, args)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }
    fn settings(&self) -> Value {
        json!({
            "source": {"kind": "crawl", "path": self.old},
            "hostRewrites": [{"from": "www.alt.test", "to": "www.neu.test"}],
            // Vektoren des Mocks ohne eigene Vorgabe ähneln sich untereinander mit rund 0,75.
            "minSimilarity": 0.8,
        })
    }
    async fn run(&self, args: Value) -> Value {
        let handle = self.call("ai.redirectsRun", args).await;
        let op = wait_op(&self.app, &handle).await;
        assert_eq!(op.state, OpState::Done, "{op:?}");
        serde_json::to_value(op.result).unwrap()
    }
    async fn mapped(&self, settings: Value, args: Value) -> Value {
        self.call("ai.redirectsPlan", settings).await;
        self.run(args).await
    }
    async fn list(&self) -> Value {
        self.call("ai.redirectsList", json!({"limit": 1000})).await
    }
    fn requests(&self) -> usize {
        self.mock.log().len()
    }
}

fn row<'a>(list: &'a Value, path: &str) -> &'a Value {
    let rows = list["rows"].as_array().unwrap();
    let address = format!("{OLD}{path}");
    let hits: Vec<&Value> = rows
        .iter()
        .filter(|r| r["oldAddress"] == *address)
        .collect();
    assert_eq!(hits.len(), 1, "{address}");
    hits[0]
}

fn summary(list: &Value, path: &str) -> (Value, Value, Value, Value) {
    let r = row(list, path);
    let short = r["newAddress"]
        .as_str()
        .map_or(Value::Null, |a| a.trim_start_matches(NEW).into());
    (
        short,
        r["method"].clone(),
        r["confidence"].clone(),
        r["mappingStatus"].clone(),
    )
}

// spec: AI-080, AI-081, AI-082, AI-083, AI-015, AI-018
#[tokio::test]
async fn a_relaunch_is_mapped_with_one_request_per_unclear_page_and_none_on_the_second_run() {
    let b = bench(true).await;
    b.call("ai.redirectsPlan", b.settings()).await;
    b.grant().await;
    let before = b.requests();
    let estimate = b
        .call("ai.costEstimate", json!({"tasks": ["redirect-confirm"]}))
        .await;
    assert_eq!(
        b.requests(),
        before,
        "Voranschlag sendet nichts: {estimate}"
    );
    let result = b
        .run(json!({"tasks": ["redirect-confirm"], "confirmed": true}))
        .await;
    assert_eq!(result["end"], "Completed", "{result}");
    let list = b.list().await;
    assert_eq!(list["total"], 60);
    assert_eq!(
        list["counts"],
        json!({"Mapped": 31, "Review": 2, "Unmapped": 19, "Still Live": 8, "Excluded": 0}),
        "{result} {:#}",
        row(&list, "/info/a1.html")
    );
    for (path, target, method, confidence, status) in [
        ("/", None, None, None, "Still Live"),
        ("/kontakt.html", None, None, None, "Still Live"),
        (
            "/produkte/Regenjacke.html",
            Some("/shop/regenjacke.html"),
            Some("slug"),
            Some(0.95),
            "Mapped",
        ),
        (
            "/produkte/Rucksack_20L.html",
            Some("/shop/rucksack-20l.html"),
            Some("slug"),
            Some(0.95),
            "Mapped",
        ),
        (
            "/p/1001.html",
            Some("/ratgeber/zelt-aufbauen.html"),
            Some("title"),
            Some(0.9),
            "Mapped",
        ),
        (
            "/info/a1.html",
            Some("/themen/thema-1.html"),
            Some("llm"),
            Some(0.97),
            "Mapped",
        ),
        (
            "/info/a2.html",
            Some("/themen/thema-3.html"),
            Some("llm"),
            Some(0.9),
            "Mapped",
        ),
        (
            "/info/a3.html",
            Some("/themen/thema-3.html"),
            Some("llm"),
            Some(0.7),
            "Review",
        ),
        ("/info/a4.html", None, Some("llm"), Some(0.95), "Unmapped"),
        ("/info/a5.html", None, None, None, "Review"),
        (
            "/mode/sneaker.html",
            Some("/herren/sneaker.html"),
            Some("llm"),
            Some(0.92),
            "Mapped",
        ),
        ("/archiv/n1.html", None, None, None, "Unmapped"),
    ] {
        assert_eq!(
            summary(&list, path),
            (
                json!(target),
                json!(method),
                json!(confidence),
                json!(status)
            ),
            "{path}: {}",
            row(&list, path)
        );
    }
    assert_eq!(row(&list, "/info/a5.html")["hint"]["kind"], "refusal");
    assert_eq!(row(&list, "/info/a4.html")["hint"]["kind"], "none-fits");
    assert_eq!(row(&list, "/info/a1.html")["oldStatusCode"], 200);
    let second = row(&list, "/info/a2.html");
    let candidates = second["candidates"].as_array().unwrap();
    assert_eq!(
        candidates[0]["address"],
        format!("{NEW}/themen/thema-2.html")
    );
    assert!((candidates[1]["similarity"].as_f64().unwrap() - 0.85).abs() < 1e-4);
    assert!((second["similarity"].as_f64().unwrap() - 0.85).abs() < 1e-4);

    // Genau eine Entscheidung je unklarer Adresse, Kandidaten als c1 … ck in der Reihenfolge der Ansicht.
    let log = b.mock.log();
    let decisions: Vec<Value> = log[before..]
        .iter()
        .filter(|r| r.path == DECISIONS)
        .map(|r| serde_json::from_str(&r.body).unwrap())
        .collect();
    assert_eq!(decisions.len(), 6);
    let a2 = decisions
        .iter()
        .find(|d| d["input"].to_string().contains("r01-old-2"))
        .unwrap();
    let choices = a2.pointer("/questions/0/choices").unwrap();
    let values: Vec<_> = choices
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["value"])
        .collect();
    assert_eq!(values, ["c1", "c2", "none"]);
    for (i, c) in candidates.iter().enumerate() {
        let text = choices[i]["description"].as_str().unwrap();
        assert!(text.contains(c["address"].as_str().unwrap()), "{text}");
    }

    let sent = b.requests();
    let again = b
        .run(json!({"tasks": ["redirect-confirm"], "confirmed": true}))
        .await;
    assert_eq!((again["requests"].clone(), b.requests()), (json!(0), sent));
    assert_eq!(b.list().await["rows"], list["rows"]);
}

// spec: AI-081, AI-082, AI-034
#[tokio::test]
async fn the_default_model_confirms_with_a_structured_answer_without_embeddings() {
    let b = bench(false).await;
    b.call("ai.redirectsPlan", b.settings()).await;
    b.grant().await;
    let result = b
        .run(json!({"tasks": ["redirect-confirm"], "confirmed": true}))
        .await;
    assert_eq!(
        (&result["end"], &result["requests"]),
        (&json!("Completed"), &json!(1))
    );
    let list = b.list().await;
    let sneaker = row(&list, "/mode/sneaker.html");
    assert_eq!(sneaker["newAddress"], format!("{NEW}/herren/sneaker.html"));
    assert_eq!(sneaker["probabilitySource"], "self-reported");
    assert_eq!(
        (&sneaker["confidence"], &sneaker["mappingStatus"]),
        (&json!(0.8), &json!("Review"))
    );
    assert_eq!(list["notes"]["noEmbeddings"], true);
    assert_eq!(row(&list, "/info/a1.html")["hint"]["kind"], "no-embeddings");
}

// spec: AI-083
#[tokio::test]
async fn manual_targets_survive_a_new_run_and_thresholds_need_no_request() {
    let b = bench(false).await;
    let result = b
        .mapped(b.settings(), json!({"tasks": [], "withoutAi": true}))
        .await;
    assert_eq!(
        (&result["end"], &result["requests"]),
        (&json!("Completed"), &json!(0))
    );
    let source = format!("{OLD}/archiv/n1.html");
    let target = format!("{NEW}/ratgeber/packliste.html");
    b.call(
        "ai.redirectsSet",
        json!({"manual": {"source": source, "target": target}}),
    )
    .await;
    b.run(json!({"tasks": [], "withoutAi": true})).await;
    let manual = (
        json!("/ratgeber/packliste.html"),
        json!("manual"),
        json!(1.0),
        json!("Mapped"),
    );
    assert_eq!(summary(&b.list().await, "/archiv/n1.html"), manual);

    b.call(
        "ai.redirectsSet",
        json!({"thresholds": {"accept": 0.96, "review": 0.92, "fallback": "parent", "defaultPage": format!("{NEW}/")}}),
    )
    .await;
    let list = b.list().await;
    assert_eq!(summary(&list, "/produkte/schal.html").3, "Review");
    assert_eq!(
        summary(&list, "/alt/schuhe/sneaker-x.html"),
        (
            json!("/schuhe/"),
            json!("fallback-parent"),
            Value::Null,
            json!("Unmapped")
        )
    );
    assert_eq!(
        summary(&list, "/archiv/n2.html"),
        (
            json!("/"),
            json!("fallback-default"),
            Value::Null,
            json!("Unmapped")
        )
    );
    assert_eq!(summary(&list, "/archiv/n1.html"), manual);
    // Der nächste Lauf behält die geänderten Schwellen.
    b.run(json!({"tasks": [], "withoutAi": true})).await;
    assert_eq!(summary(&b.list().await, "/produkte/schal.html").3, "Review");
    b.call(
        "ai.redirectsSet",
        json!({"manual": {"source": source, "target": null}}),
    )
    .await;
    assert_eq!(
        summary(&b.list().await, "/archiv/n1.html").1,
        "fallback-default"
    );
    assert_eq!(b.requests(), 0);
}

/// Schreibt auf einer zweiten Verbindung im Wechsel: 20 ms mit Schreibsperre, 20 ms Pause, bis `stop` gesetzt ist. Eine
/// einzige lange Sperre genügt nicht, denn darauf wartet schon das Öffnen der Datei.
fn busy_writer(
    path: &Path,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::thread::JoinHandle<()> {
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let pause = std::time::Duration::from_millis(20);
        let file = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
        while !stop.load(std::sync::atomic::Ordering::SeqCst) {
            let lock = os_store::owner::immediate(file.conn()).unwrap();
            os_store::meta::set_meta(&lock, "test.writer", "1").unwrap();
            std::thread::sleep(pause);
            lock.commit().unwrap();
            std::thread::sleep(pause);
        }
    })
}

// spec: AI-081, AI-083
// Schreibt gerade jemand anderes in die Datei, warten Lauf und Änderung, statt mit „database is locked“ abzubrechen.
#[tokio::test]
async fn runs_and_changes_wait_for_another_writer() {
    let b = bench(false).await;
    b.mapped(b.settings(), json!({"tasks": [], "withoutAi": true}))
        .await;
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let writer = busy_writer(&b.new, stop.clone());
    let source = format!("{OLD}/archiv/n1.html");
    for page in ["/ratgeber/packliste.html", "/schuhe/"].repeat(10) {
        let target = format!("{NEW}{page}");
        b.call(
            "ai.redirectsSet",
            json!({"manual": {"source": source, "target": target}}),
        )
        .await;
    }
    for _ in 0..5 {
        let result = b.run(json!({"tasks": [], "withoutAi": true})).await;
        assert_eq!(result["end"], "Completed");
    }
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    writer.join().unwrap();
    let (address, method, ..) = summary(&b.list().await, "/archiv/n1.html");
    assert_eq!((address, method), (json!("/schuhe/"), json!("manual")));
}

// spec: AI-080, AI-081
#[tokio::test]
async fn a_url_list_is_merged_and_the_view_says_that_only_addresses_count() {
    let b = bench(false).await;
    let mut settings = b.settings();
    let list_file = repo("tests/fixtures/ai/relaunch/old-urls.csv");
    settings["source"] = json!({"kind": "list", "path": list_file});
    settings["sourceRegex"] = json!("^(?!.*/jobs)");
    b.mapped(settings, json!({"tasks": [], "withoutAi": true}))
        .await;
    let list = b.list().await;
    assert_eq!(list["total"], 60);
    assert_eq!(list["notes"]["urlFeaturesOnly"], true);
    assert_eq!(list["notes"]["duplicates"], 2);
    assert_eq!(list["notes"]["invalidLines"], json!([64]));
    assert_eq!(list["counts"]["Excluded"], 1);
    assert_eq!(list["counts"]["Mapped"], 20, "ohne Title nur Slugs");
    assert_eq!(
        row(&list, "/archiv/n1.html")["hint"]["kind"],
        "no-embeddings"
    );
    // Mit Inhaltsspalten zählt der Title.
    let mut settings = b.settings();
    settings["source"] =
        json!({"kind": "list", "path": repo("tests/fixtures/ai/relaunch/old-urls-content.csv")});
    b.mapped(settings, json!({"tasks": [], "withoutAi": true}))
        .await;
    let list = b.list().await;
    assert_eq!(list["notes"]["urlFeaturesOnly"], false);
    assert_eq!(summary(&list, "/p/1001.html").1, "title");
}

// spec: AI-081
#[tokio::test]
async fn same_paths_on_another_host_are_certain_without_a_rewrite() {
    let b = bench(false).await;
    let settings = json!({"source": {"kind": "crawl", "path": b.old}});
    b.mapped(settings, json!({"tasks": [], "withoutAi": true}))
        .await;
    assert_eq!(
        summary(&b.list().await, "/kontakt.html"),
        (
            json!("/kontakt.html"),
            json!("exact-path"),
            json!(1.0),
            json!("Mapped")
        )
    );
}

// spec: AI-084
#[tokio::test]
async fn exports_contain_the_chosen_rows_and_report_issues() {
    let b = bench(false).await;
    b.mapped(b.settings(), json!({"tasks": [], "withoutAi": true}))
        .await;
    let options = |format: &str| json!({"format": format, "statusCode": 308, "relative": true});
    let check = b.call("ai.redirectsCheck", options("csv")).await;
    assert_eq!(check, json!({"issues": [], "written": 28}));
    let export = |format: &'static str| {
        let mut args = options(format);
        let path = b.dir.path().join(format);
        args["path"] = json!(path);
        args["reportPath"] = json!(b.dir.path().join("report.csv"));
        let b = &b;
        async move {
            b.call("ai.redirectsExport", args).await;
            std::fs::read_to_string(path).unwrap()
        }
    };
    let csv = export("csv").await;
    assert_eq!(csv.lines().next(), Some("Source,Target,Status Code"));
    assert_eq!(csv.lines().count(), 29);
    let htaccess = export("htaccess").await;
    assert!(htaccess.contains("Redirect 308"), "{htaccess}");
    assert!(htaccess.contains("/shop/schal.html"));
    assert!(export("nginx").await.contains("location = "));

    // Ziel ist selbst Quelle: Kette im Bericht; Ziel außerhalb des Crawls: nicht indexierbar.
    let manual = |from: &str, to: String| json!({"manual": {"source": format!("{OLD}{from}"), "target": to}});
    b.call(
        "ai.redirectsSet",
        manual("/archiv/n1.html", format!("{OLD}/archiv/n2.html")),
    )
    .await;
    b.call(
        "ai.redirectsSet",
        manual("/archiv/n2.html", format!("{NEW}/fehlt")),
    )
    .await;
    export("csv").await;
    let report = std::fs::read_to_string(b.dir.path().join("report.csv")).unwrap();
    assert!(report.contains("chain"), "{report}");
    assert!(report.contains("target-not-indexable"), "{report}");
}

// spec: AI-080, AI-084
#[tokio::test]
async fn wrong_settings_and_missing_files_are_refused_before_a_run() {
    let b = bench(false).await;
    let key = |r: Result<Value, os_app::CmdError>| r.unwrap_err().message_key;
    assert_eq!(
        key(call(&b.app, "ai.redirectsRun", json!({"tasks": []})).await),
        "err-ai-redirects-no-source"
    );
    let mut wrong = b.settings();
    wrong["maxCandidates"] = json!(11);
    assert_eq!(
        key(call(&b.app, "ai.redirectsPlan", wrong).await),
        "err-ai-redirects-setting"
    );
    let missing = json!({"source": {"kind": "crawl", "path": b.dir.path().join("fehlt.ospider")}});
    assert_eq!(
        key(call(&b.app, "ai.redirectsPlan", missing).await),
        "err-file-not-found"
    );
    assert_eq!(
        key(call(&b.app, "ai.redirectsCheck", json!({"format": "csv"})).await),
        "err-ai-redirects-no-mapping"
    );
    assert_eq!(
        b.call("ai.redirectsList", Value::Null).await["settings"],
        Value::Null
    );
    assert!(b.new.exists());
}

/// Kopie der Archivdatei mit Schema `version` (`tests/fixtures/migrations`): eine Seite mit 200, eine mit 404.
fn archived(dir: &Path, version: u32) -> PathBuf {
    let to = dir.join(format!("alt-v{version}.ospider"));
    let from = format!("tests/fixtures/migrations/schema-v{version}/crawl.ospider");
    std::fs::copy(repo(&from), &to).unwrap();
    to
}

// spec: AI-080, CRAWL-127
#[tokio::test]
async fn crawl_files_of_older_versions_are_a_source_and_stay_unchanged() {
    let b = bench(false).await;
    let rewrite = json!([{"from": "compat.test", "to": "www.neu.test"}]);
    for version in [5, 6, 9] {
        let old = archived(b.dir.path(), version);
        let before = std::fs::read(&old).unwrap();
        let settings = json!({"source": {"kind": "crawl", "path": old}, "hostRewrites": rewrite});
        let result = b
            .mapped(settings, json!({"tasks": [], "withoutAi": true}))
            .await;
        assert_eq!(result["end"], "Completed", "Schema {version}: {result}");
        let list = b.list().await;
        let rows = list["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "Schema {version}");
        assert_eq!(rows[0]["oldAddress"], "https://compat.test/");
        assert_eq!(rows[0]["oldTitle"], "Archiv – Start");
        // https → http: gleiche Seite, andere Adresse.
        assert_eq!(rows[0]["newAddress"], format!("{NEW}/"));
        assert_eq!(rows[0]["mappingStatus"], "Mapped");
        assert_eq!(std::fs::read(&old).unwrap(), before, "Schema {version}");
        let name = format!("alt-v{version}.v{version}.bak.ospider");
        assert!(!b.dir.path().join(name).exists());
    }
}

// spec: AI-080, AI-082, CRAWL-127
#[tokio::test]
async fn an_older_file_also_serves_as_target_and_for_the_ai_step() {
    let b = bench(true).await;
    let (old, target) = (archived(b.dir.path(), 5), archived(b.dir.path(), 6));
    let settings = json!({
        "source": {"kind": "crawl", "path": old},
        "target": target,
        "hostRewrites": [{"from": "compat.test", "to": "www.anders.test"}],
        // Ohne sichere Verfahren bleibt die Zeile offen; dann liest der Lauf Texte und Vektoren beider Dateien.
        "methods": {"exactPath": false, "slug": false, "title": false, "embedding": true},
    });
    b.call("ai.redirectsPlan", settings).await;
    b.grant().await;
    let args = json!({"tasks": ["redirect-confirm"]});
    b.call("ai.costEstimate", args).await;
    let run = json!({"tasks": ["redirect-confirm"], "confirmed": true});
    assert_eq!(b.run(run).await["end"], "Completed");
    let list = b.list().await;
    assert_eq!(list["total"], 1, "{list}");
    assert_eq!(list["rows"][0]["mappingStatus"], "Unmapped", "{list}");
}

// spec: AI-080, CRAWL-127
#[tokio::test]
async fn an_unreadable_source_is_named_with_its_reason() {
    let b = bench(false).await;
    let dir = b.dir.path();
    let damaged = archived(dir, 5);
    let mut bytes = std::fs::read(&damaged).unwrap();
    bytes[4096..].fill(0xA5);
    std::fs::write(&damaged, bytes).unwrap();
    let newer = archived(dir, 12);
    let mut bytes = std::fs::read(&newer).unwrap();
    // `user_version` im Dateikopf (Versatz 60, 4 Byte, Big Endian).
    bytes[60..64].copy_from_slice(&999u32.to_be_bytes());
    std::fs::write(&newer, bytes).unwrap();
    let foreign = dir.join("notiz.ospider");
    std::fs::write(&foreign, "keine Crawl-Datei").unwrap();
    for (path, key) in [
        (&damaged, "err-crawl-corrupt"),
        (&newer, "err-crawl-newer-version"),
        (&foreign, "err-not-a-crawl-file"),
    ] {
        let settings = json!({"source": {"kind": "crawl", "path": path}});
        let e = call(&b.app, "ai.redirectsPlan", settings)
            .await
            .unwrap_err();
        assert_eq!(e.message_key, key, "{e:?}");
        assert_eq!(e.args["path"], json!(path), "{e:?}");
    }
    // Auch eine erst nach dem Vormerken beschädigte Datei wird vor dem Lauf benannt.
    let later = archived(dir, 9);
    let settings = json!({"source": {"kind": "crawl", "path": later}});
    b.call("ai.redirectsPlan", settings).await;
    std::fs::copy(&foreign, &later).unwrap();
    let args = json!({"tasks": [], "withoutAi": true});
    let e = call(&b.app, "ai.redirectsRun", args).await.unwrap_err();
    assert_eq!(e.message_key, "err-not-a-crawl-file", "{e:?}");
}

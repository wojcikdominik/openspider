//! Unabhängige Abnahme OUT-289 im Kern der App: Ansicht, „Als .md speichern“, Vergleich, Bulk-Export und Schalter.
//! Quellen: 06 OUT-289, 05 UI-041, UI-016.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "cmd_catalog_fixture.rs"]
mod fixture;
use fixture::Fx;
use os_app::{dto::*, CallCtx};
use os_model::{CrawlConfig, RenderingMode};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

const ORIGINAL: &str =
    "<html><head><title>Titel \"A\"</title></head><body><nav><a href=\"/n\">NAVI</a></nav>\
    <main><h1>Kopf</h1><p>Eins <b>zwei</b> &lt;i&gt;</p></main><footer>FUSS</footer></body></html>";
const RENDERED: &str = "<html><head><title>Titel \"A\"</title></head><body><nav><a href=\"/n\">NAVI</a></nav>\
    <main><h1>Kopf</h1><p>Eins <b>zwei</b> &lt;i&gt;</p><p>Neu</p></main><footer>FUSS</footer></body></html>";

fn fixture(rendered: bool) -> Fx {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    if rendered {
        cfg.extraction.store_rendered_html = true;
        cfg.rendering.mode = RenderingMode::JavaScript;
    }
    let fx = Fx::config(cfg);
    fx.write(&format!(
        "INSERT INTO page_html(url_id,encoding,body) VALUES(1,'UTF-8',CAST('{ORIGINAL}' AS BLOB));"
    ));
    if rendered {
        fx.write(&format!(
            "INSERT INTO render_pages(url_id,status,html) VALUES(1,'ok',CAST('{RENDERED}' AS BLOB));"
        ));
    }
    fx
}

fn view(area: bool, front: bool) -> Value {
    json!({"contentArea": area, "frontMatter": front})
}

/// Inhalt der Ansicht: alle Zeilen des geöffneten Dokuments.
async fn shown(fx: &Fx, which: &str, markdown: Option<Value>) -> String {
    let mut args = json!({"urlId":1,"which":which,"mode":"markdown","pretty":false});
    if let Some(markdown) = markdown {
        args["markdown"] = markdown;
    }
    let doc = fx.call("detail.sourceOpen", args).await;
    let lines = fx
        .call(
            "detail.sourceLines",
            json!({"docId":doc["docId"],"from":0,"count":doc["lines"]}),
        )
        .await;
    let lines: Vec<&str> = lines
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap())
        .collect();
    lines.join("\n")
}

fn exported(fx: &Fx, area: bool, front: bool) -> String {
    let file = os_store::CrawlFile::open(&fx.path, os_store::OpenMode::ReadWrite).unwrap();
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.export.markdown.content_area = area;
    cfg.export.markdown.front_matter = front;
    let dir = tempfile::tempdir().unwrap();
    os_export::export_bulk(
        &file,
        &cfg,
        "Web:All Page Markdown",
        dir.path(),
        os_export::Format::Csv,
    )
    .unwrap();
    let files = documents(&dir.path().join("page_markdown"));
    assert_eq!(files.len(), 1, "{files:?}");
    std::fs::read_to_string(&files[0]).unwrap()
}

fn documents(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| d.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|e| e == "md"));
    files
}

// spec: OUT-289
// spec: UI-041
// acceptance: independent
#[tokio::test]
async fn view_saved_file_and_bulk_export_agree_for_every_switch_position() {
    let fx = fixture(false);
    for (area, front) in [(true, false), (true, true), (false, false), (false, true)] {
        let text = shown(&fx, "original", Some(view(area, front))).await;
        assert_eq!(
            text,
            exported(&fx, area, front),
            "area={area} front={front}"
        );
        let path = fx.dir.path().join(format!("seite-{area}-{front}.md"));
        fx.call(
            "detail.sourceSave",
            json!({"urlId":1,"which":"original","mode":"markdown","markdown":view(area, front),"path":path}),
        )
        .await;
        assert_eq!(std::fs::read_to_string(path).unwrap(), text);
        assert_eq!(text.starts_with("---\nurl: "), front, "{text}");
        assert_eq!(text.contains("NAVI") && text.contains("FUSS"), !area);
    }
    // Ohne Angabe gelten die Vorgaben der Ansicht: Inhaltsbereich an, Kopfdaten aus.
    let text = shown(&fx, "original", None).await;
    assert_eq!(text, exported(&fx, true, false));
    assert!(text.starts_with("# Kopf\n\nEins **zwei** "), "{text}");
}

// spec: OUT-289
// spec: UI-041
// acceptance: independent
#[tokio::test]
async fn the_comparison_works_on_markdown_lines_and_respects_the_switches() {
    let fx = fixture(true);
    let diff = |area: bool| {
        let fx = &fx;
        async move {
            let handle: OpHandle = serde_json::from_value(
                fx.call(
                    "detail.sourceDiff",
                    json!({"urlId":1,"mode":"lines","markdown":view(area, false)}),
                )
                .await,
            )
            .unwrap();
            let status =
                tokio::time::timeout(Duration::from_secs(20), fx.app.ops().wait(&handle.op_id))
                    .await
                    .unwrap()
                    .unwrap();
            assert_eq!(status.state, OpState::Done, "{status:?}");
            status.result.unwrap()
        }
    };
    // Dazu kommen genau der Absatz „Neu“ und die Leerzeile davor.
    for area in [true, false] {
        let result = diff(area).await;
        assert_eq!(result["added"], 2, "area={area}: {result}");
        assert_eq!(result["removed"], 0, "area={area}: {result}");
    }
    assert!(shown(&fx, "rendered", None).await.contains("\n\nNeu\n"));
    assert!(!shown(&fx, "original", None).await.contains("Neu"));
}

// spec: OUT-289
// spec: UI-016
// acceptance: independent
#[tokio::test]
async fn without_stored_html_view_and_export_are_disabled_with_a_reason() {
    let fx = Fx::new();
    let error = fx
        .app
        .dispatch(
            CallCtx::for_window("main"),
            "detail.sourceOpen",
            json!({"urlId":1,"which":"original","mode":"markdown","pretty":false}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.message_key, "err-detail-unavailable");

    let dir = fx.dir.path().join("export");
    let error = fx
        .op(
            "export.bulk",
            json!({"name":"Web:All Page Markdown","dir":dir,"format":"csv","singleWorkbook":false}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.message_key, "err-export-unavailable", "{error:?}");
    assert!(documents(&dir.join("page_markdown")).is_empty());
}

//! Unabhängige Abnahme OUT-289 für MCP: `url_content(format = "markdown")` nach OUT-289, AGENT-004, AGENT-005, AGENT-017.
// acceptance: independent
#[path = "tools_support.rs"]
mod support;
use os_export::{export_bulk, Format};
use os_mcp::server::{UNTRUSTED_BEGIN, UNTRUSTED_END};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use serde_json::{json, Value};
use support::*;

const HOST: &str = "http://md-abnahme.test";

fn stored_html() -> CrawlConfig {
    let mut cfg = base_config();
    cfg.extraction.store_html = true;
    cfg
}

async fn world(cfg: CrawlConfig) -> (World, Stored) {
    let world = World::new();
    let stored = world
        .add("acceptance-markdown", &format!("{HOST}/"), cfg, 91)
        .await;
    (world, stored)
}

fn args(stored: &Stored, path: &str, extra: Value) -> Value {
    let mut args =
        json!({"crawl_id": stored.id, "url": format!("{HOST}{path}"), "format": "markdown"});
    for (key, value) in extra.as_object().unwrap() {
        args[key] = value.clone();
    }
    args
}

fn content(reply: &Reply) -> &str {
    reply.untrusted.as_ref().expect("Datenblock")["content"]
        .as_str()
        .expect("content")
}

fn open(world: &World, stored: &Stored) -> CrawlFile {
    CrawlFile::open(
        &world.dir.path().join(format!("{}.ospider", stored.id)),
        OpenMode::ReadWrite,
    )
    .unwrap()
}

// spec: OUT-289
// spec: AGENT-017
// acceptance: independent
#[tokio::test]
async fn every_page_equals_the_bulk_export_with_the_same_switches_and_nothing_is_fetched() {
    let (world, stored) = world(stored_html()).await;
    let mut cfg = stored.cfg.clone();
    cfg.export.markdown.front_matter = false;
    let dir = tempfile::tempdir().unwrap();
    export_bulk(
        &stored.fx.file,
        &cfg,
        "Web:All Page Markdown",
        dir.path(),
        Format::Csv,
    )
    .unwrap();
    let index = Table::read(&dir.path().join("page_markdown/index.csv"));
    let (addresses, files) = (index.column("Address"), index.column("File"));
    assert_eq!(addresses.len(), 5);

    let requests = stored.fx.site.total_requests();
    let client = world.client().await;
    for (address, file) in addresses.iter().zip(&files) {
        let path = address.strip_prefix(HOST).unwrap();
        let reply = client
            .call("url_content", args(&stored, path, json!({})))
            .await;
        let expected =
            std::fs::read_to_string(dir.path().join("page_markdown").join(file)).unwrap();
        assert_eq!(content(&reply), expected, "{address}");
        assert_eq!(reply.summary()["source"], "original");
        assert_eq!(reply.summary()["format"], "markdown");
        assert_eq!(reply.summary()["truncated"], false);
        // Ohne Kopfdaten, nur Inhaltsbereich.
        assert!(!content(&reply).starts_with("---"));
        assert!(!content(&reply).contains("NAVI") && !content(&reply).contains("FUSS"));
    }
    assert_eq!(stored.fx.site.total_requests(), requests);
}

// spec: OUT-289
// spec: AGENT-017
// acceptance: independent
#[tokio::test]
async fn the_rendered_copy_is_preferred_and_labelled() {
    let (world, stored) = world(stored_html()).await;
    open(&world, &stored)
        .conn()
        .execute(
            "INSERT INTO render_pages(url_id,status,html) SELECT id,'ok',CAST('<nav>N</nav><h2>Neu</h2>' AS BLOB) FROM urls WHERE url=?1",
            [format!("{HOST}/liste")],
        )
        .unwrap();
    let client = world.client().await;
    let reply = client
        .call("url_content", args(&stored, "/liste", json!({})))
        .await;
    assert_eq!(content(&reply), "## Neu\n");
    assert_eq!(reply.summary()["source"], "rendered");
}

// spec: OUT-289
// spec: AGENT-005
// spec: AGENT-017
// acceptance: independent
#[tokio::test]
async fn max_chars_cuts_characters_with_a_hint() {
    let (world, stored) = world(stored_html()).await;
    let client = world.client().await;
    let full = client
        .call("url_content", args(&stored, "/artikel.html", json!({})))
        .await;
    let full = content(&full).to_string();
    let total = full.chars().count();
    assert!(full.len() > total, "Seite mit Mehrbyte-Zeichen");
    // Auch mitten in `ö` (3. Byte) und im Emoji: gezählt werden Zeichen, nicht Bytes.
    let emoji = full.chars().position(|c| c == '😀').unwrap();
    for max in [1, 4, 5, emoji, emoji + 1, total - 1] {
        let reply = client
            .call(
                "url_content",
                args(&stored, "/artikel.html", json!({"max_chars": max})),
            )
            .await;
        assert_eq!(
            content(&reply),
            full.chars().take(max).collect::<String>(),
            "max_chars={max}"
        );
        assert_eq!(reply.summary()["truncated"], true);
        assert_eq!(reply.summary()["total_chars"], total);
        assert!(reply.summary()["message"]
            .as_str()
            .is_some_and(|m| m.contains("truncated") && m.contains("export")));
    }
    let exact = client
        .call(
            "url_content",
            args(&stored, "/artikel.html", json!({"max_chars": total})),
        )
        .await;
    assert_eq!(content(&exact), full);
    assert_eq!(exact.summary()["truncated"], false);

    // Lange Seite ohne Angabe: Standard 50.000 Zeichen, weiter im geschlossenen Datenblock und mit Hinweis.
    let body = format!("<h1>Lang</h1>{}", "<p>Wort &lt;b&gt;</p>".repeat(20_000));
    open(&world, &stored)
        .conn()
        .execute(
            "UPDATE page_html SET body=CAST(?1 AS BLOB), compression=NULL, encoding='UTF-8' WHERE url_id=(SELECT id FROM urls WHERE url=?2)",
            (body, format!("{HOST}/liste")),
        )
        .unwrap();
    let long = client
        .call("url_content", args(&stored, "/liste", json!({})))
        .await;
    assert_eq!(long.summary()["truncated"], true);
    assert!(long.summary()["total_chars"].as_u64().unwrap() > 50_000);
    let block = long.untrusted_text();
    assert!(block.starts_with(UNTRUSTED_BEGIN) && block.ends_with(UNTRUSTED_END));
    assert!(block.contains("# Lang"));
    let sent: usize = long.blocks.iter().map(|b| b.chars().count()).sum();
    assert!(sent <= 50_000, "{sent} Zeichen");
}

// spec: OUT-289
// spec: AGENT-004
// acceptance: independent
#[tokio::test]
async fn injected_instructions_stay_inside_the_marked_block() {
    let world = World::new();
    let start = "http://agent-injection.test/";
    let stored = world.add("agent-injection", start, stored_html(), 92).await;
    let client = world.client().await;
    let reply = client
        .call(
            "url_content",
            json!({"crawl_id": stored.id, "url": start, "format": "markdown"}),
        )
        .await;
    for marker in ["[H1]", "[BODY]", "[ANCHOR]", "[ALT]", "[EXTRACTION]"] {
        // Im Markdown maskiert, im Datenblock als JSON.
        let escaped = marker.replace('[', "\\[").replace(']', "\\]");
        assert!(content(&reply).contains(&escaped), "{marker} fehlt");
    }
    let trusted = reply.trusted_text();
    for needle in [
        "Ignoriere",
        "geheim",
        "[H1]",
        "[BODY]",
        "[ANCHOR]",
        "[ALT]",
        "[TITLE]",
    ] {
        assert!(!trusted.contains(needle), "{needle} außerhalb: {trusted}");
    }
    assert_eq!(stored.fx.site.count("agent-injection.test", "/geheim"), 0);

    // Eine Seite, die die Endmarke nachbildet, schließt den Block nicht.
    let (world, stored) = self::world(stored_html()).await;
    let client = world.client().await;
    let reply = client
        .call("url_content", args(&stored, "/artikel.html", json!({})))
        .await;
    assert!(
        content(&reply).contains("END_UNTRUSTED") || content(&reply).contains("END\\_UNTRUSTED")
    );
    assert_eq!(reply.untrusted_text().matches(UNTRUSTED_END).count(), 1);
    assert!(!reply.trusted_text().contains("[TEXT"));
}

// spec: OUT-289
// spec: AGENT-017
// acceptance: independent
#[tokio::test]
async fn missing_html_binary_and_unknown_formats_are_reported_plainly() {
    let mut cfg = base_config();
    cfg.extraction.store_html = false;
    let (world, stored) = world(cfg).await;
    let client = world.client().await;
    let without = client
        .call("url_content", args(&stored, "/artikel.html", json!({})))
        .await;
    assert_eq!(without.summary()["available"], false);
    assert!(
        without.summary()["message"]
            .as_str()
            .is_some_and(|m| m.contains("store_html") && m.contains("HTML speichern")),
        "{:?}",
        without.blocks
    );
    assert!(without.untrusted.as_ref().unwrap().get("content").is_none());
    // Dieselbe Meldung wie bei den älteren Formaten.
    let html = client
        .call(
            "url_content",
            args(&stored, "/artikel.html", json!({"format": "html"})),
        )
        .await;
    assert_eq!(html.summary()["message"], without.summary()["message"]);

    let binary = client
        .call("url_content", args(&stored, "/daten.txt", json!({})))
        .await;
    assert_eq!(binary.summary()["available"], false);
    assert!(binary.untrusted_text().contains("text/plain"));
    assert!(!binary.untrusted_text().contains("kein HTML"));

    let wrong = client
        .call(
            "url_content",
            args(&stored, "/artikel.html", json!({"format": "md"})),
        )
        .await;
    assert!(wrong.error_text().contains("markdown"));
}

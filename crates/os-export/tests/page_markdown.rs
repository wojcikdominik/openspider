//! Seiten als Markdown (OUT-289): Rundreise durch einen CommonMark/GFM-Parser und Bulk-Export `Web:All Page Markdown`
//! gegen die Fixture `out-markdown`.
use std::path::{Path, PathBuf};

use os_engine::testing::FixtureCrawl;
use os_export::catalog::bulk_web::{self, MARKDOWN};
use os_export::catalog::page_markdown::{convert, Options};
use os_export::{export_bulk, ExportFileInfo, Format};
use os_model::{CrawlConfig, UrlId};
use pulldown_cmark::{Event, HeadingLevel, Options as Cm, Parser, Tag, TagEnd};

const PAGES: [&str; 7] = ["index", "text", "lists", "links", "tables", "code", "area"];
const VIEW: Options = Options {
    content_area: true,
    front_matter: false,
};

fn expected(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/out-markdown")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.extraction.store_html = true;
    cfg.spider.external.crawl = false;
    cfg
}

async fn crawl(cfg: CrawlConfig) -> FixtureCrawl {
    os_engine::testing::crawl_fixture_from("out-markdown", "http://markdown.test/index.html", cfg)
        .await
}

fn export(fx: &FixtureCrawl, cfg: &CrawlConfig, dir: &Path) -> Vec<ExportFileInfo> {
    export_bulk(&fx.file, cfg, MARKDOWN, dir, Format::Csv).unwrap()
}

/// Zeilen der `index.csv` ohne Kopfzeile.
fn index(files: &[ExportFileInfo]) -> Vec<Vec<String>> {
    let text = std::fs::read_to_string(&files.last().unwrap().path).unwrap();
    let mut rows = text.trim_start_matches('\u{feff}').lines().map(|l| {
        l.split(',')
            .map(|c| c.trim_matches('"').to_string())
            .collect()
    });
    let header: Vec<String> = rows.next().unwrap();
    assert_eq!(header, ["Address", "File", "Source Type"]);
    rows.collect()
}

fn markdown_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(dir.join("page_markdown"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    files.sort();
    files
}

#[derive(Debug, Default, PartialEq)]
struct Outline {
    headings: Vec<(HeadingLevel, String)>,
    links: Vec<String>,
    images: Vec<String>,
}

fn outline(markdown: &str) -> Outline {
    let mut out = Outline::default();
    let mut heading: Option<String> = None;
    for event in Parser::new_ext(markdown, Cm::ENABLE_TABLES | Cm::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Start(Tag::Heading { .. }) => heading = Some(String::new()),
            Event::End(TagEnd::Heading(level)) => {
                out.headings.push((level, heading.take().unwrap()));
            }
            Event::Start(Tag::Link { dest_url, .. }) => out.links.push(dest_url.into_string()),
            Event::Start(Tag::Image { dest_url, .. }) => out.images.push(dest_url.into_string()),
            Event::Text(t) | Event::Code(t) => {
                if let Some(h) = &mut heading {
                    h.push_str(&t);
                }
            }
            Event::Html(h) | Event::InlineHtml(h) => panic!("HTML im Markdown: {h}"),
            _ => {}
        }
    }
    out
}

/// Von Hand aus den HTML-Dateien gelesen: Überschriften, Linkziele und Bilder in Dokumentreihenfolge.
fn from_html(name: &str) -> Outline {
    use HeadingLevel::*;
    type Fixture = (
        &'static [(HeadingLevel, &'static str)],
        &'static [&'static str],
        &'static [&'static str],
    );
    let (headings, links, images): Fixture = match name {
        "index" => (
            &[(H1, "Übersicht")],
            &[
                "/text.html",
                "/lists.html",
                "/links.html",
                "/tables.html",
                "/code.html",
                "/area.html",
            ],
            &[],
        ),
        "text" => (
            &[
                (H1, "Ein langer Titel"),
                (H4, "Ende mit #"),
                (H5, "1. Kapitel"),
                (H6, "C#"),
            ],
            &[],
            &[],
        ),
        "lists" => (&[(H2, "Titel im Punkt")], &[], &[]),
        "links" => (
            &[(H1, "Links"), (H2, "Karte"), (H2, "Bilder")],
            &[
                "/ziel.html",
                "/hoch?a=1&b=2",
                "https://www.example.com/x_(y)",
                "mailto:info@example.com",
                "/leer",
                "/start",
                "/daten",
                "/symbol",
                "#abschnitt",
                "#oben",
                "/text.html#unten",
                "/a",
                "/b",
                "/fett",
                "/f2",
                "/c",
                "/karte",
            ],
            &["/logo.png", "/a.png", "/b%20c.png", "/d.png", "/figur.jpg"],
        ),
        "tables" => (&[], &["/zelt"], &[]),
        "code" => (&[], &["/api"], &[]),
        "area" => (&[(H1, "Inhalt")], &[], &[]),
        other => panic!("{other}"),
    };
    let absolute = |urls: &[&str]| {
        urls.iter()
            .map(|u| {
                if u.starts_with('/') {
                    format!("http://markdown.test{u}")
                } else {
                    (*u).to_string()
                }
            })
            .collect()
    };
    Outline {
        headings: headings
            .iter()
            .map(|(l, t)| (*l, (*t).to_string()))
            .collect(),
        links: absolute(links),
        images: absolute(images),
    }
}

// spec: OUT-289
#[tokio::test]
async fn a_markdown_parser_reads_back_headings_links_and_images_in_html_order() {
    let cfg = config();
    let fx = crawl(cfg.clone()).await;
    for name in PAGES {
        let url = format!("http://markdown.test/{name}.html");
        let row = os_store::queries::url_by_address(fx.file.conn(), &url)
            .unwrap()
            .unwrap_or_else(|| panic!("{url} fehlt"));
        let html = os_store::queries::stored_html(&fx.file, row.id)
            .unwrap()
            .unwrap();
        let html = String::from_utf8(html.bytes).unwrap();
        let text = convert(&fx.file, &cfg, row.id, &html, "original", VIEW).unwrap();
        assert_eq!(text, expected(&format!("{name}.md")), "{name}");
        assert_eq!(outline(&text), from_html(name), "{name}");
    }
}

// spec: OUT-289
// spec: OUT-045
#[tokio::test]
async fn bulk_export_writes_one_file_per_internal_html_page_with_front_matter_and_index() {
    let cfg = config();
    let fx = crawl(cfg.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    let files = export(&fx, &cfg, dir.path());
    let pages: u64 = fx
        .file
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM urls WHERE is_internal=1 AND in_tables=1 AND content_class='HTML' AND status_code=200",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(pages, PAGES.len() as u64);
    assert_eq!(
        files.last().unwrap().path,
        dir.path().join("page_markdown").join("index.csv")
    );
    assert_eq!(files.last().unwrap().rows, pages);
    let rows = index(&files);
    assert_eq!(rows.len() as u64, pages);
    assert_eq!(markdown_files(dir.path()).len() as u64, pages);
    for row in &rows {
        let text = std::fs::read_to_string(dir.path().join("page_markdown").join(&row[1])).unwrap();
        let name = row[0].rsplit('/').next().unwrap().trim_end_matches(".html");
        assert_eq!(row[2], "Original");
        let id = row[1].strip_suffix("-original.md").unwrap();
        assert!(id.bytes().all(|b| b.is_ascii_digit()), "{}", row[1]);
        let (head, body) = text.split_once("\n---\n\n").unwrap();
        let lines: Vec<_> = head.lines().collect();
        assert_eq!(lines[0], "---");
        assert_eq!(lines[1], format!("url: \"{}\"", row[0]));
        assert!(lines[2].starts_with("title: \""), "{}", lines[2]);
        assert_eq!(lines[3], "status_code: 200");
        assert!(lines[4].starts_with("crawled_at: \"2"), "{}", lines[4]);
        assert_eq!(lines[5], "source: original");
        assert_eq!(lines.len(), 6);
        assert_eq!(body, expected(&format!("{name}.md")), "{name}");
    }
    let text = rows.iter().find(|r| r[0].ends_with("/text.html")).unwrap();
    let text = std::fs::read_to_string(dir.path().join("page_markdown").join(&text[1])).unwrap();
    assert!(text.contains("title: \"Text & \\\"Zitat\\\"\"\n"), "{text}");
    // Zweiter Lauf: byte-gleich.
    let again = tempfile::tempdir().unwrap();
    export(&fx, &cfg, again.path());
    for (a, b) in markdown_files(dir.path())
        .iter()
        .zip(markdown_files(again.path()))
    {
        assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
    }
}

// spec: OUT-289
#[tokio::test]
async fn bulk_export_follows_its_two_settings_and_prefers_the_rendered_page() {
    let mut cfg = config();
    let fx = crawl(cfg.clone()).await;
    let row = |path: &str| {
        os_store::queries::url_by_address(fx.file.conn(), &format!("http://markdown.test/{path}"))
            .unwrap()
            .unwrap()
            .id
    };
    let (area, code): (UrlId, UrlId) = (row("area.html"), row("code.html"));
    fx.file
        .conn()
        .execute(
            "INSERT INTO render_pages(url_id,status,html) VALUES(?1,'success',?2)",
            (code.0, "<body><h1>Gerendert</h1></body>".as_bytes()),
        )
        .unwrap();
    cfg.export.markdown.content_area = false;
    cfg.export.markdown.front_matter = false;
    let dir = tempfile::tempdir().unwrap();
    let rows = index(&export(&fx, &cfg, dir.path()));
    let read = |name: String| std::fs::read_to_string(dir.path().join("page_markdown").join(name));
    assert_eq!(
        read(format!("{}-original.md", area.0)).unwrap(),
        expected("area.body.md")
    );
    assert_eq!(
        read(format!("{}-rendered.md", code.0)).unwrap(),
        "# Gerendert\n"
    );
    assert!(read(format!("{}-original.md", code.0)).is_err());
    let rendered: Vec<_> = rows.iter().filter(|r| r[2] == "Rendered").collect();
    assert_eq!(rendered.len(), 1);
    assert_eq!(rendered[0][0], "http://markdown.test/code.html");
}

// spec: OUT-289
// spec: UI-016
#[tokio::test]
async fn export_is_disabled_without_stored_html_and_pages_without_html_are_left_out() {
    let mut cfg = config();
    let fx = crawl(cfg.clone()).await;
    let entry = bulk_web::entries()
        .iter()
        .find(|e| e.name == MARKDOWN)
        .unwrap();
    let state = |cfg: &CrawlConfig| {
        os_export::reports::prereq::availability(entry.name, entry.requires, &fx.file, cfg)
    };
    // Es zählt die Crawl-Datei, nicht die heutige Einstellung.
    cfg.extraction.store_html = false;
    assert!(state(&cfg).enabled);
    fx.file
        .conn()
        .execute(
            "DELETE FROM page_html WHERE url_id=(SELECT id FROM urls WHERE address='http://markdown.test/code.html')",
            [],
        )
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let rows = index(&export(&fx, &cfg, dir.path()));
    assert_eq!(rows.len(), PAGES.len() - 1);
    assert_eq!(markdown_files(dir.path()).len(), PAGES.len() - 1);
    assert!(rows.iter().all(|r| !r[0].ends_with("/code.html")));
    fx.file.conn().execute("DELETE FROM page_html", []).unwrap();
    assert!(!state(&cfg).enabled);
}

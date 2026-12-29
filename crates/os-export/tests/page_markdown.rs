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

// --- Hervorhebungen -----------------------------------------------------------------------------------------------------

/// Sichtbares Zeichen mit seinen Auszeichnungen: fett, kursiv, durchgestrichen.
type Styled = (char, [bool; 3]);

/// Was der Leser sieht, ohne Leerraum.
fn visible(markdown: &str) -> Vec<Styled> {
    let mut depth = [0usize; 3];
    let mut out = Vec::new();
    for event in Parser::new_ext(markdown, Cm::ENABLE_TABLES | Cm::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Start(Tag::Strong) => depth[0] += 1,
            Event::End(TagEnd::Strong) => depth[0] -= 1,
            Event::Start(Tag::Emphasis) => depth[1] += 1,
            Event::End(TagEnd::Emphasis) => depth[1] -= 1,
            Event::Start(Tag::Strikethrough) => depth[2] += 1,
            Event::End(TagEnd::Strikethrough) => depth[2] -= 1,
            Event::Text(t) | Event::Code(t) => out.extend(
                t.chars()
                    .filter(|c| !c.is_whitespace())
                    .map(|c| (c, depth.map(|d| d > 0))),
            ),
            _ => {}
        }
    }
    out
}

fn to_markdown(html: &str) -> String {
    os_parse::markdown::convert(
        &os_parse::dom::Document::parse(html),
        &url::Url::parse("http://markdown.test/").unwrap(),
        None,
    )
}

/// Zufällige, aber wiederholbare Hervorhebungen; `html` und `text` beschreiben denselben Inhalt.
struct Random {
    state: u64,
    html: String,
    text: Vec<Styled>,
}

impl Random {
    fn next(&mut self, below: u64) -> usize {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        usize::try_from((self.state >> 20) % below).unwrap()
    }

    fn word(&mut self, style: [bool; 3]) {
        const WORDS: [&str; 23] = [
            "a", "wort", "10", "Preis:", "(neu)", ".", "!", "„x“", "€", "ä", "*", "~", "_b_", "\\",
            " ", "x y", "&", "lt;", "#", "35;", "<", "b>", "\u{a0}",
        ];
        let word = WORDS[self.next(23)];
        self.html
            .push_str(&word.replace('&', "&amp;").replace('<', "&lt;"));
        self.push(word, style);
    }

    fn push(&mut self, word: &str, style: [bool; 3]) {
        let shown = word.chars().filter(|c| !c.is_whitespace());
        self.text.extend(shown.map(|c| (c, style)));
    }

    fn content(&mut self, style: [bool; 3], link: bool, level: usize) {
        for _ in 0..=self.next(4) {
            match self.next(if level < 4 { 10 } else { 4 }) {
                0..=3 => self.word(style),
                4 if !link => {
                    self.html.push_str("<a href=/z>");
                    let before = self.text.len();
                    self.content(style, true, level + 1);
                    if self.text.len() == before {
                        self.html.push('l');
                        self.push("l", style);
                    }
                    self.html.push_str("</a>");
                }
                5 => {
                    self.html.push_str("<code>c</code>");
                    self.push("c", style);
                }
                6 => {
                    self.html.push_str("<img src=/i alt=i>");
                    self.push("i", style);
                }
                n => {
                    let mark = n % 3;
                    let name = ["b", "i", "del"][mark];
                    let mut inner = style;
                    inner[mark] = true;
                    self.html.push_str(&format!("<{name}>"));
                    self.content(inner, link, level + 1);
                    self.html.push_str(&format!("</{name}>"));
                }
            }
        }
    }
}

// spec: OUT-289
#[test]
fn a_reader_never_shows_the_characters_of_an_emphasis() {
    let mut random = Random {
        state: 0x9e37_79b9_7f4a_7c15,
        html: String::new(),
        text: Vec::new(),
    };
    let (mut wrong, mut wanted, mut read) = (Vec::new(), 0, 0);
    for round in 0..40_000 {
        random.html.clear();
        random.text.clear();
        random.content([false; 3], false, 0);
        let (open, close) = [
            ("<p>", "</p>"),
            ("<h2>", "</h2>"),
            ("<ul><li>", "</li></ul>"),
            ("<table><tr><td>", "</td><td></td></tr></table>"),
        ][round % 4];
        let html = format!("{open}{}{close}", random.html);
        let markdown = to_markdown(&html);
        let seen = visible(&markdown);
        // Derselbe Text; ausgezeichnet ist nur, was es auch in der Seite war.
        let same = seen.len() == random.text.len()
            && seen.iter().zip(&random.text).all(|((a, x), (b, y))| {
                a == b && x.iter().zip(y).all(|(shown, meant)| *meant || !shown)
            });
        if !same {
            wrong.push(format!("{html}\n    {markdown}"));
        }
        let count = |t: &[Styled]| t.iter().flat_map(|(_, s)| s).filter(|s| **s).count();
        wanted += count(&random.text);
        read += count(&seen);
    }
    wrong.sort_by_key(String::len);
    assert!(
        wrong.is_empty(),
        "{} von 40000 falsch gelesen, die kürzesten:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(12)].join("\n")
    );
    println!("Hervorhebungen: {read} von {wanted} Zeichen erhalten");
    // Weglassen ist die Ausnahme: Zwischen Leerzeichen bleibt jede Hervorhebung.
    let clean = to_markdown("<p>ein <b>(fettes)</b> <i>Wort:</i> <del>„alt“</del> hier</p>");
    assert_eq!(clean, "ein **(fettes)** *Wort:* ~~„alt“~~ hier\n");
}

// spec: OUT-289
#[test]
fn the_reader_shows_the_note_of_a_cut_page_as_its_own_paragraph() {
    let markdown = to_markdown(&format!(
        "<base href='http://markdown.test/{}/'><ul>{}</ul>",
        "a".repeat(200_000),
        "<li><a href=x>y</a></li>".repeat(400)
    ));
    let events: Vec<_> = Parser::new_ext(&markdown, Cm::ENABLE_TABLES).collect();
    let end = events
        .iter()
        .rposition(|e| *e == Event::End(TagEnd::List(false)))
        .unwrap();
    assert_eq!(events[end + 1], Event::Start(Tag::Paragraph));
    let text: String = events[end + 1..]
        .iter()
        .map(|e| {
            if let Event::Text(t) = e {
                t.as_ref()
            } else {
                ""
            }
        })
        .collect();
    assert_eq!(text, "[Ausgabe gekürzt]");
}

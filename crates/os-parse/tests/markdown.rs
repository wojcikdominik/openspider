//! Umwandlung in Markdown (OUT-289): erwartete Dateien der Fixture `out-markdown`, Inhaltsbereich und Verhalten bei
//! kaputten, tiefen und aufgeblähten Seiten. Die Rundreise durch einen Markdown-Parser prüft `os-export`.

use std::path::{Path, PathBuf};

use os_model::ContentAreaConfig;
use os_parse::dom::Document;
use os_parse::markdown::{convert, MAX_NESTING, MAX_OUTPUT_BYTES};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/out-markdown")
        .join(name)
}

fn page(name: &str) -> String {
    std::fs::read_to_string(fixture(name)).unwrap()
}

fn md_at(html: &str, url: &str, area: Option<&ContentAreaConfig>) -> String {
    convert(&Document::parse(html), &url::Url::parse(url).unwrap(), area)
}

/// Ganzer `<body>` auf `http://markdown.test/`.
fn md(html: &str) -> String {
    md_at(html, "http://markdown.test/", None)
}

// spec: OUT-289
#[test]
fn fixture_pages_give_exactly_the_expected_markdown() {
    let area = ContentAreaConfig::default();
    for name in ["index", "text", "lists", "links", "tables", "code", "area"] {
        let html = page(&format!("{name}.html"));
        let url = format!("http://markdown.test/{name}.html");
        let text = md_at(&html, &url, Some(&area));
        assert_eq!(text, page(&format!("{name}.md")), "{name}");
        assert_eq!(text, md_at(&html, &url, Some(&area)), "{name}: wiederholt");
        assert!(text.ends_with('\n') && !text.contains('\r') && !text.starts_with('\u{feff}'));
    }
}

// spec: OUT-289
#[test]
fn content_area_removes_nav_and_footer_and_whole_body_keeps_them() {
    let html = page("area.html");
    let url = "http://markdown.test/area.html";
    let inner = md_at(&html, url, Some(&ContentAreaConfig::default()));
    let whole = md_at(&html, url, None);
    for text in ["Navigation", "Fußbereich"] {
        assert!(!inner.contains(text) && whole.contains(text), "{text}");
    }
    assert_eq!(whole, page("area.body.md"));
    // Einschlussregeln (ONPAGE-140): nur Inhalte innerhalb passender Elemente.
    let area = ContentAreaConfig {
        include_elements: vec!["main".into()],
        ..Default::default()
    };
    assert_eq!(md_at(&html, url, Some(&area)), page("area.md"));
}

// spec: OUT-289, TECH-002
#[test]
fn links_resolve_against_the_base_element() {
    let html = r##"<base href="/de/"><p><a href="a">x</a> <a href="#f">y</a> <a href="/seite?q=1#f">z</a> <a href="">leer</a> <img src="b.png" alt="B"></p>"##;
    assert_eq!(
        md_at(html, "http://markdown.test/seite?q=1", None),
        "[x](http://markdown.test/de/a) [y](http://markdown.test/de/#f) [z](#f) [leer](http://markdown.test/de/) \
         ![B](http://markdown.test/de/b.png)\n"
    );
}

// spec: OUT-289
#[test]
fn page_text_never_becomes_markup_or_html() {
    assert_eq!(
        md("<p>&lt;script&gt;alert(1)&lt;/script&gt; ![x](y) &amp;lt;b&amp;gt;</p>"),
        "\\<script>alert(1)\\</script> !\\[x\\](y) \\&lt;b\\&gt;\n"
    );
    // Über Elementgrenzen hinweg zusammengesetzte Zeilenanfänge.
    assert_eq!(md("<p><span>1</span><span>. x</span></p>"), "1\\. x\n");
    assert_eq!(md("<p><span></span>#<span> x</span></p>"), "\\# x\n");
    // Ein Titel und ein Alt-Text können ihre Klammern nicht verlassen.
    assert_eq!(
        md("<p><a href=x title='a\" b) [c](d)'>t</a><img src=y alt='](z)'></p>"),
        "[t](http://markdown.test/x \"a\\\" b) [c](d)\")![\\](z)](http://markdown.test/y)\n"
    );
}

// spec: OUT-289
#[test]
fn broken_markup_and_empty_pages_stay_stable() {
    assert_eq!(md(""), "\n");
    assert_eq!(
        md("<p> &nbsp; </p><b></b><ul><li></ul><table></table>"),
        "\n"
    );
    assert_eq!(md("<b><i>x</b>y</i>"), "***x****y*\n");
    assert_eq!(md("<li>ohne Liste<td>Zelle"), "- ohne ListeZelle\n");
    assert_eq!(md("<p>a<b> </b>b<b></b>c</p>"), "a bc\n");
    assert_eq!(md("<b>a</b><b>b</b>"), "**ab**\n");
    assert_eq!(md("<frameset><frame src=a></frameset>"), "\n");
    // Zeile mit `th` erst in der zweiten Zeile: sie ist die Kopfzeile, die Zeile davor steht als Absatz.
    assert_eq!(
        md("<table><tr><td colspan=2>Stand</td></tr><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>"),
        "Stand\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n"
    );
}

// spec: OUT-289
#[test]
fn deep_nesting_neither_overflows_the_stack_nor_blows_up_the_output() {
    // Der HTML-Parser selbst braucht für tiefe Verschachtelung quadratisch viel Zeit; der Umwandler nicht.
    let n = 8_000;
    let deep = md(&format!("{}Text{}", "<div>".repeat(n), "</div>".repeat(n)));
    assert_eq!(deep, "Text\n");
    let quotes = md(&format!("{}Text", "<blockquote>".repeat(n)));
    assert_eq!(quotes, format!("{}Text\n", "> ".repeat(MAX_NESTING)));
    let lists = md(&"<ul><li>x".repeat(3_000));
    assert_eq!(lists.matches('x').count(), 3_000);
    assert!(lists.len() < 3_000 * (2 * MAX_NESTING + 4));
    let marks = md(&format!("{}Text", "<b><i>".repeat(n)));
    assert_eq!(marks, "***Text***\n");
}

// spec: OUT-289
#[test]
fn table_spans_and_long_base_addresses_are_bounded() {
    let cells = "<td colspan=1000 rowspan=65534>x</td><td>y</td>";
    let rows = format!("<tr>{cells}</tr>").repeat(3_000);
    let text = md(&format!("<table>{rows}</table>"));
    assert_eq!(text.matches('x').count(), 3_000);
    assert_eq!(text.matches('y').count(), 3_000);
    assert!(text.len() < 16 * 1024 * 1024, "{}", text.len());

    let html = format!(
        "<base href='http://markdown.test/{}/'>{}",
        "a".repeat(200_000),
        "<p><a href=x>y</a></p>".repeat(2_000)
    );
    let text = md(&html);
    assert!(
        text.len() < MAX_OUTPUT_BYTES + 1024 * 1024,
        "{}",
        text.len()
    );
}

/// Zeitmessung ohne parallele Last: serieller Lauf über `scripts/ci/zeitbudget-release.sh`.
mod zeitbudget {
    use super::*;

    // spec: OUT-289
    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "Benchmark: 5-MB-Seite, Grenze gilt für den Release-Build auf der Referenzhardware"
    )]
    fn a_5_mb_page_converts_within_one_second() {
        let block = "<h2>Titel</h2><p>Ein <b>fetter</b> Absatz mit <a href=\"/ziel?a=1#b\">Link</a> und Text, der umbricht.</p>\
             <ul><li>Eins</li><li>Zwei</li></ul><table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>";
        let html = block.repeat(5 * 1024 * 1024 / block.len() + 1);
        assert!(html.len() >= 5 * 1024 * 1024);
        let start = std::time::Instant::now();
        let text = md(&html);
        let elapsed = start.elapsed();
        assert!(text.len() > 1024 * 1024);
        println!("5-MB-Seite: {elapsed:?}");
        assert!(elapsed.as_secs_f64() <= 1.0, "{elapsed:?}");
    }
}

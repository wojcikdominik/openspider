//! Umwandlung in Markdown (OUT-289): erwartete Dateien der Fixture `out-markdown`, Inhaltsbereich und Verhalten bei
//! kaputten, tiefen und aufgeblähten Seiten. Die Rundreise durch einen Markdown-Parser prüft `os-export`.

use std::path::{Path, PathBuf};

use os_model::ContentAreaConfig;
use os_parse::dom::Document;
use os_parse::markdown::{convert, MAX_NESTING, MAX_OUTPUT_BYTES, TRUNCATED};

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
fn data_links_become_text_and_code_keeps_its_blank_lines() {
    assert_eq!(
        md("<p><a href='data:text/html,x'>a</a> <a href=' DATA:,x'><img src=/i.png alt=B></a><a href='data:,x'></a></p>"),
        "a ![B](http://markdown.test/i.png)\n"
    );
    assert_eq!(
        md("<pre>\n\na\n\n\nb\n\n</pre><p>c</p>"),
        "```\n\na\n\n\nb\n\n```\n\nc\n"
    );
}

// spec: OUT-289
#[test]
fn text_is_escaped_across_element_borders() {
    for (html, expected) in [
        ("&amp;<span>lt;</span>", "\\&lt;"),
        ("&amp;<span>#</span>3<i>5</i>; a", "\\&#3*5*; a"),
        ("<b>&amp;</b>amp<i>;</i>", "\\&amp;"),
        ("&amp;a &amp;<b>b</b> c;", "&a &**b** c;"),
        ("&lt;<span>b&gt;</span>", "\\<b>"),
        ("!<span>[x](y)</span>", "!\\[x\\](y)"),
        ("<span>*</span>a<span>*</span>", "\\*a\\*"),
        ("<span>#</span><span> x</span>", "\\# x"),
        ("<span>12</span><span>.</span> x", "12\\. x"),
        ("a<br><span>-</span><span> x</span>", "a\\\n\\- x"),
    ] {
        assert_eq!(
            md(&format!("<p>{html}</p>")),
            format!("{expected}\n"),
            "{html}"
        );
    }
}

// spec: OUT-289
#[test]
fn protected_spaces_are_no_html_space_and_stay() {
    for (html, expected) in [
        (
            "<p>x</p>&nbsp;&nbsp;&nbsp;&nbsp;y",
            "x\n\n\u{a0}\u{a0}\u{a0}\u{a0}y\n",
        ),
        ("<p> &nbsp; x &nbsp; </p>", "\u{a0} x \u{a0}\n"),
        ("<p>a&nbsp; <br> &nbsp;b<br> </p>", "a\u{a0}\\\n\u{a0}b\n"),
        ("<h2>&nbsp;x</h2>", "## \u{a0}x\n"),
        ("<p><b>&nbsp;x&nbsp;</b>y</p>", "\u{a0}**x**\u{a0}y\n"),
        // Ohne sichtbares Zeichen entsteht weiterhin kein Absatz.
        ("<p>&nbsp;<br>&nbsp;</p>", "\n"),
    ] {
        assert_eq!(md(html), expected, "{html}");
    }
}

// spec: OUT-289
#[test]
fn output_never_starts_with_a_byte_order_mark() {
    assert_eq!(md("&#xFEFF;Hallo"), "Hallo\n");
    assert_eq!(md("<p>&#xFEFF;<b>&#xFEFF;# x</b></p>"), "**# x**\n");
    assert_eq!(md("<p>&#xFEFF;# x</p>"), "\\# x\n");
    assert_eq!(md("<p>&#xFEFF;</p>a&#xFEFF;b"), "a\u{feff}b\n");
}

// spec: OUT-289
#[test]
fn an_image_in_a_code_block_leaves_its_alt_text() {
    assert_eq!(
        md("<pre>siehe <a href=/x>hier</a> <img src=/b.png alt=Bild></pre>"),
        "```\nsiehe hier Bild\n```\n"
    );
    assert_eq!(md("<pre>a<img src=/b.png>b</pre>"), "```\nab\n```\n");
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

    assert!(!text.contains("gekürzt"));

    let base = format!(
        "<base href='http://markdown.test/{}/'>",
        "a".repeat(200_000)
    );
    let text = md(&format!("{base}{}", "<p><a href=x>y</a></p>".repeat(2_000)));
    assert!(
        text.len() < MAX_OUTPUT_BYTES + 1024 * 1024,
        "{}",
        text.len()
    );
}

// spec: OUT-289
#[test]
fn output_cut_at_the_limit_ends_with_its_own_paragraph() {
    let base = format!(
        "<base href='http://markdown.test/{}/'>",
        "a".repeat(200_000)
    );
    let end = format!("\n\n{TRUNCATED}\n");
    assert_eq!(TRUNCATED, "[Ausgabe gekürzt]");
    for (open, item, close) in [
        ("", "<p><a href=x>y</a></p>", ""),
        ("<p>", "<a href=x>y</a> ", "</p>"),
        (
            "<ul>",
            "<li><blockquote><a href=x>y</a></blockquote></li>",
            "</ul>",
        ),
        (
            "<table>",
            "<tr><td>1</td><td><a href=x>y</a></td></tr>",
            "</table>",
        ),
    ] {
        let text = md(&format!(
            "{base}{open}{}{close}<p>Schluss</p>",
            item.repeat(400)
        ));
        assert!(text.ends_with(&end), "{open}{item}");
        assert!(!text.contains("Schluss"), "{open}{item}");
        assert_eq!(text.matches("gekürzt").count(), 1, "{open}{item}");
    }
    // Endet die Seite an der Grenze, fehlt nichts.
    let text = md(&format!(
        "{base}<p>{}</p> <script>x</script>",
        "<a href=x>y</a> ".repeat(336)
    ));
    assert!(text.len() > MAX_OUTPUT_BYTES && !text.contains("gekürzt"));
}

// spec: OUT-289
#[test]
fn emphasis_is_left_out_where_a_reader_would_show_its_characters() {
    for (html, expected) in [
        ("<b>Preis:</b>10", "Preis:10"),
        ("<b>Preis:</b> 10", "**Preis:** 10"),
        ("<b>Preis</b>:10", "**Preis**:10"),
        ("x<b>(neu)</b>", "x(neu)"),
        ("x <b>(neu)</b>", "x **(neu)**"),
        ("<del>alt.</del>neu", "alt.neu"),
        ("<em>a</em><strong>b</strong>", "*a***b**"),
        ("<strong>Preis:</strong><em>neu</em>", "Preis:*neu*"),
        ("<em>x</em><strong>(y)</strong>", "*x*(y)"),
        ("<del><b>x</b></del>y", "**x**y"),
        ("x<b><a href=/z>y</a></b>", "x[y](http://markdown.test/z)"),
        // Symbole zählen je nach Leser als Satzzeichen.
        ("<b>10€</b>x", "10€x"),
        // Eine weggelassene Auszeichnung schadet ihren Nachbarn nicht.
        ("<b>gut</b> <b>a:</b>b <i>auch</i>", "**gut** a:b *auch*"),
        (
            "<b>a</b> <b>b</b> <code>c</code> <code>d</code>",
            "**a** **b** `c` `d`",
        ),
        // Codespannen, die sich nach dem Weglassen berühren, werden eine.
        ("a<b><code>c</code></b><code>d</code>", "a`cd`"),
        // Ohne Auszeichnung dazwischen träfe `!` auf den Link.
        (
            "Ja!<b><a href=/z>y</a></b>x",
            "Ja\\![y](http://markdown.test/z)x",
        ),
        (
            "<i>Ja!</i><a href=/z>y</a>",
            "*Ja\\!*[y](http://markdown.test/z)",
        ),
        // Zeilenanfänge gelten nach dem Weglassen.
        ("<b>- a:</b>b", "\\- a:b"),
    ] {
        assert_eq!(
            md(&format!("<p>{html}</p>")),
            format!("{expected}\n"),
            "{html}"
        );
    }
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
        measure(BLOCK);
    }

    // spec: OUT-289
    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "Benchmark: 5-MB-Seite, Grenze gilt für den Release-Build auf der Referenzhardware"
    )]
    fn a_5_mb_page_of_unreadable_emphasis_converts_within_one_second() {
        // Ohne Blockgrenzen: ein einziger Absatz mit vielen, teils weggelassenen Hervorhebungen.
        measure("<b>Preis:</b>10<i>x</i><b>(neu)</b><del><i>a</i></del>b ");
    }

    const BLOCK: &str = "<h2>Titel</h2><p>Ein <b>fetter</b> Absatz mit <a href=\"/ziel?a=1#b\">Link</a> und Text, der umbricht.</p>\
             <ul><li>Eins</li><li>Zwei</li></ul><table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>";

    fn measure(block: &str) {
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

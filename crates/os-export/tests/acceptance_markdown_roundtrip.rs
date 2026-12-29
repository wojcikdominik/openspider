//! Unabhängige Abnahme OUT-289: Rundreise durch einen CommonMark/GFM-Leser. Zahl und Reihenfolge der Überschriften, Links und
//! Bilder, lesbare Hervorhebungen, Seitentext ohne Wirkung, bösartige Seiten und Obergrenzen.
// acceptance: independent
#[path = "acceptance_markdown_support/mod.rs"]
mod support;
use support::*;

fn collapse(text: &str) -> String {
    text.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

/// Texte, die Markdown oder HTML deuten würde, stünden sie unmaskiert in der Ausgabe.
const HOSTILE: &[&str] = &[
    "<script>alert(1)</script>",
    "<img src=x onerror=alert(1)>",
    "</div>",
    "<!-- x -->",
    "<?php x ?>",
    "<![CDATA[x]]>",
    "[x](javascript:alert(1))",
    "![x](http://evil.test/p.png)",
    "[x][y]",
    "[x]",
    "[x]: https://evil.test",
    "[^1]",
    "[^1]: Notiz",
    "[ ] offen",
    "[!NOTE]",
    "<https://evil.test>",
    "<a@b.test>",
    "&lt;b&gt;",
    "&amp;",
    "&#60;b&#62;",
    "&copy;",
    "a & b",
    "a*b*c",
    "**fett**",
    "*",
    "_kursiv_",
    "__init__",
    "`code`",
    "``",
    "~~weg~~",
    "~weg~",
    "# Titel",
    "#",
    "Titel #",
    "> Zitat",
    ">",
    "- Punkt",
    "-",
    "+ Punkt",
    "* Punkt",
    "1. Punkt",
    "1.",
    "1) Punkt",
    "2026. Jahr",
    "---",
    "- - -",
    "***",
    "___",
    "===",
    "```js",
    "~~~",
    "| a | b |",
    "\\",
    "\\*",
    "ende\\",
    "wow!",
    "![",
    "](",
    "a < b > c",
];

// spec: OUT-289
// acceptance: independent
#[test]
fn page_text_never_becomes_markup_wherever_it_stands() {
    let places = [
        ("<p>{}</p>", "<p>{}</p>"),
        ("<p>a {} b</p>", "<p>a {} b</p>"),
        ("<p>a<br>{}</p>", "<p>a<br>{}</p>"),
        ("<p>a<br>{}<br>b</p>", "<p>a<br>{}<br>b</p>"),
        ("<h2>{}</h2>", "<h2>{}</h2>"),
        ("<ul><li>{}</li></ul>", "<ul><li>{}</li></ul>"),
        ("<blockquote>{}</blockquote>", "<quote><p>{}</p></quote>"),
        (
            "<table><tr><th>A</th><th>B</th></tr><tr><td>{}</td><td>x</td></tr></table>",
            "<table><tr><c>A</c><c>B</c></tr><tr><c>{}</c><c>x</c></tr></table>",
        ),
        ("<a href=/x>{}</a>", "<p><a https://a.test/x|>{}</a></p>"),
        (
            "<img src=/x alt=\"{}\">",
            "<p><img https://a.test/x|{}></p>",
        ),
        (
            "<a href=/x title=\"{}\">T</a>",
            "<p><a https://a.test/x|{}>T</a></p>",
        ),
        ("<p>a <b>{}</b> b</p>", "<p>a <strong>{}</strong> b</p>"),
    ];
    let mut wrong = Vec::new();
    for text in HOSTILE {
        for (html, expected) in places {
            let source = html.replace("{}", &html_escape(text));
            // Der Titel eines Links ist im Umriss Attribut, kein Text.
            let shown = if html.contains("title=") {
                (*text).to_string()
            } else {
                plain(text)
            };
            let expected = expected.replace("{}", &shown);
            let markdown = md(&source);
            let got = outline(&markdown);
            if got != expected || !parts(&markdown).html.is_empty() {
                wrong.push(format!("{source}\n  {markdown:?}\n  {got}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} Abweichungen:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

// spec: OUT-289
// acceptance: independent
#[test]
fn text_on_neighbouring_lines_never_forms_a_block() {
    check(&[
        // Unterstreichung einer Setext-Überschrift, Trennzeile einer Tabelle, Fortsetzung eines Zitats.
        ("<p>a<br>===</p>", "<p>a<br>===</p>"),
        ("<p>a<br>---</p>", "<p>a<br>---</p>"),
        ("<p>a | b<br>--- | ---</p>", "<p>a | b<br>--- | ---</p>"),
        ("<p>a | b<br>:-- | --:</p>", "<p>a | b<br>:-- | --:</p>"),
        ("<p>| a |<br>| - |</p>", "<p>| a |<br>| - |</p>"),
        // Auszeichnung am Zeilenanfang ändert daran nichts.
        ("<p><span>#</span> a</p>", "<p># a</p>"),
        ("<p>1<span>.</span> a</p>", "<p>1. a</p>"),
        (
            "<p>!<a href=/x>T</a></p>",
            "<p>!<a https://a.test/x|>T</a></p>",
        ),
        (
            "<p>&lt;<b>script</b>&gt;</p>",
            "<p>‹<strong>script</strong>></p>",
        ),
        (
            "<p>[<i>x</i>](javascript:y)</p>",
            "<p>[<em>x</em>](javascript:y)</p>",
        ),
        ("<p>&amp;<span>lt;</span></p>", "<p>&lt;</p>"),
        (
            "<p>[x]<a href=/y>T</a></p>",
            "<p>[x]<a https://a.test/y|>T</a></p>",
        ),
        (
            "<p>x</p>&nbsp;&nbsp;&nbsp;&nbsp;y",
            "<p>x</p><p>\u{a0}\u{a0}\u{a0}\u{a0}y</p>",
        ),
    ]);
}

// spec: OUT-289
// acceptance: independent
#[test]
fn emphasis_is_readable_or_dropped_but_never_shows_asterisks() {
    let left = ["", "a", "a ", "(", ".", "„", "*", "_", "\\", "€", "ß"];
    let right = ["", "b", " b", ")", ".", "“", "*", "_", "1", "€", "ß"];
    let inner = [
        "x", "x y", "x:", "(x)", "„x“", "*", "_x_", " x ", "x ", " x", "\\", "`", "~", "!", "&",
        "€5", "x.",
    ];
    let mut wrong = Vec::new();
    for tag in ["b", "strong", "i", "em", "del", "s"] {
        for l in left {
            for r in right {
                for c in inner {
                    let html = format!(
                        "<p>{}<{tag}>{}</{tag}>{}</p>",
                        html_escape(l),
                        html_escape(c),
                        html_escape(r)
                    );
                    let markdown = md(&html);
                    let found = parts(&markdown);
                    let text = collapse(&format!("{l}{c}{r}"));
                    let mut bad = found.text != text;
                    // Zwischen Leerraum bzw. Zeilenrändern ist jede Hervorhebung mit Sternchen ausdrückbar.
                    let free = ["", "a "].contains(&l) && ["", " b"].contains(&r);
                    let mark = match tag {
                        "b" | "strong" => "<strong>",
                        _ => "<em>",
                    };
                    if free && !["del", "s"].contains(&tag) {
                        bad |= !outline(&markdown).contains(mark);
                    }
                    if bad {
                        wrong.push(format!("{html} → {markdown:?}"));
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} Abweichungen, die ersten:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(40)].join("\n")
    );
}

// spec: OUT-289
// acceptance: independent
#[test]
fn neighbouring_and_nested_emphasis_stays_readable() {
    let tags = ["b", "i", "s", "code"];
    let mut wrong = Vec::new();
    for a in tags {
        for b in tags {
            for (html, text) in [
                (format!("<p><{a}>x</{a}><{b}>y</{b}></p>"), "xy"),
                (format!("<p>m<{a}>x</{a}><{b}>y</{b}>n</p>"), "mxyn"),
                (format!("<p><{a}><{b}>x</{b}></{a}></p>"), "x"),
                (format!("<p>m<{a}>x<{b}>y</{b}></{a}>n</p>"), "mxyn"),
                (format!("<p><{a}><{b}>x</{b}>y</{a}> z</p>"), "xy z"),
                (format!("<p><{a}>x:</{a}><{b}>y!</{b}>z</p>"), "x:y!z"),
                (format!("<p><{a}>x<br>y</{a}> <{b}>z</{b}></p>"), "x y z"),
                (format!("<p>q<{a}></{a}><{b}> </{b}>z</p>"), "q z"),
            ] {
                // Was ein Umbruch in `code` ergibt, legt die Spec nicht fest.
                if html.contains("<code>x<br>") {
                    continue;
                }
                let markdown = md(&html);
                if parts(&markdown).text != text {
                    wrong.push(format!("{html} → {markdown:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    check(&[
        (
            "<p><b>Preis:</b> 10</p>",
            "<p><strong>Preis:</strong> 10</p>",
        ),
        ("<p><b>Preis:</b>10</p>", "<p>Preis:10</p>"),
        (
            "<p>vor<b>mit</b>nach</p>",
            "<p>vor<strong>mit</strong>nach</p>",
        ),
        (
            "<p><b>a <i>b</i> c</b></p>",
            "<p><strong>a <em>b</em> c</strong></p>",
        ),
        // Hervorhebung über Absatzgrenzen: in jedem Absatz lesbar, kein Sternchen im Text.
        (
            "<b><p>a</p><p>b</p></b>",
            "<p><strong>a</strong></p><p><strong>b</strong></p>",
        ),
    ]);
}

// spec: OUT-289
// acceptance: independent
#[test]
fn headings_links_and_images_match_the_html_in_number_and_order() {
    // Eigener Bauplan statt eines zweiten HTML-Lesers: Die Seite und die Erwartung entstehen aus derselben Liste.
    let mut html = String::from("<body><h1>Start</h1>");
    let mut headings = vec![(1, "Start".to_string())];
    let mut links = Vec::new();
    let mut images = Vec::new();
    for n in 0..60u32 {
        let level = 2 + (n % 5) as u8;
        headings.push((level, format!("Teil {n}")));
        links.push((format!("https://a.test/l{n}"), format!("Link_{n}*")));
        images.push((format!("https://a.test/b{n}.png"), format!("Bild [{n}]")));
        let link = format!("<a href=/l{n}>Link_{n}*</a>");
        let image = format!("<img src=/b{n}.png alt='Bild [{n}]'>");
        html.push_str(&format!("<h{level}>Teil {n}</h{level}>"));
        html.push_str(&match n % 6 {
            0 => format!("<p>Vor {link} und {image} nach.</p>"),
            1 => format!("<ul><li>{link}<ul><li>{image}</li></ul></li></ul>"),
            2 => format!("<table><tr><th>{link}</th><th>{image}</th></tr><tr><td>1</td><td>2</td></tr></table>"),
            3 => format!("<blockquote><p>{link}</p><figure>{image}</figure></blockquote>"),
            4 => format!("<div><b>{link}</b>:<i>{image}</i></div>"),
            _ => format!("<dl><dt>{link}</dt><dd>{image}</dd></dl>"),
        });
    }
    let found = parts(&md(&html));
    assert_eq!(found.headings, headings);
    assert_eq!(found.links, links);
    assert_eq!(found.images, images);
    assert!(found.html.is_empty());
}

const CUT: &str = "[Ausgabe gekürzt]";

/// Der Text ist ganz da, oder die Ausgabe sagt, dass sie gekürzt ist.
fn kept_or_marked(markdown: &str, word: &str) {
    assert!(
        markdown.contains(word) || markdown.ends_with(&format!("\n\n{CUT}\n")),
        "{word:?} fehlt ohne Hinweis: {:?}",
        tail(markdown)
    );
}

// spec: OUT-289
// acceptance: independent
#[test]
fn very_deep_nesting_neither_crashes_nor_loses_text_silently() {
    for (open, close, depth) in [
        ("<div>", "</div>", 20_000),
        ("<blockquote>", "</blockquote>", 5_000),
        ("<ul><li>x", "</li></ul>", 3_000),
        ("<ol><li>", "</li></ol>", 3_000),
        ("<b>", "</b>", 2_000),
        ("<span>", "</span>", 20_000),
        ("<table><tr><td>a</td><td>", "</td></tr></table>", 400),
        ("<dl><dd>", "</dd></dl>", 3_000),
    ] {
        let html = format!(
            "{}TIEF{}<p>ENDE</p>",
            open.repeat(depth),
            close.repeat(depth)
        );
        let out = md(&html);
        assert!(
            out.len() < html.len() * 200,
            "{open}: {} Bytes aus {}",
            out.len(),
            html.len()
        );
        kept_or_marked(&out, "TIEF");
        kept_or_marked(&out, "ENDE");
    }
    // Die ersten 64 Ebenen behalten ihre Struktur.
    let html = format!(
        "{}TIEF{}",
        "<blockquote>".repeat(64),
        "</blockquote>".repeat(64)
    );
    assert_eq!(outline(&md(&html)).matches("<quote>").count(), 64);
}

// spec: OUT-289
// acceptance: independent
#[test]
fn huge_spans_give_bounded_output() {
    for table in [
        "<tr><td colspan=4294967295 rowspan=4294967295>a</td><td>b</td></tr>".to_string(),
        "<tr><td colspan=99999999999999999999>a</td><td rowspan=-5>b</td></tr><tr><td colspan=0>c</td><td>d</td></tr>".into(),
        "<tr><td colspan=1000 rowspan=65534>a</td><td>b</td></tr>".repeat(300),
        format!("<tr>{}</tr>", "<td colspan=1000>a</td>".repeat(300)) + &"<tr><td>b</td></tr>".repeat(3_000),
    ] {
        let out = md(&format!("<table>{table}</table><p>ENDE</p>"));
        assert!(out.len() < 66 * 1024 * 1024, "{} Bytes", out.len());
        kept_or_marked(&out, "ENDE");
        assert!(out.contains('a') && out.contains('b'));
    }
}

/// Seite, deren Links aus wenigen Bytes je 8 KB Ausgabe machen: `count` Stück ergeben ohne Grenze 8 KB × `count`.
fn amplified(count: usize, open: &str, item: &str, close: &str) -> String {
    format!(
        "<head><base href='https://a.test/{}/'></head><body>{open}{}{close}<p>ENDE</p></body>",
        "v".repeat(8_000),
        item.repeat(count)
    )
}

// spec: OUT-289
// acceptance: independent
#[test]
fn output_stops_near_64_mib_and_says_so_in_its_own_paragraph() {
    use os_parse::{dom::Document, markdown::convert};
    let url = url::Url::parse(PAGE).unwrap();
    // 20.000 × 8 KB = 160 MB ohne Grenze; je einmal als viele Blöcke, als ein Absatz, in Liste und Zitat, als Tabelle.
    for (name, open, item, close) in [
        ("Absätze", "", "<p><a href=x>T</a></p>", ""),
        ("ein Absatz", "<p>", "<a href=x>T</a> ", "</p>"),
        (
            "Liste im Zitat",
            "<blockquote><ul>",
            "<li><a href=x>T</a></li>",
            "</ul></blockquote>",
        ),
        (
            "Tabelle",
            "<table><tr><th>A</th><th>B</th></tr>",
            "<tr><td><a href=x>T</a></td><td>b</td></tr>",
            "</table>",
        ),
    ] {
        let doc = Document::parse(&amplified(20_000, open, item, close));
        let out = convert(&doc, &url, None);
        assert!(
            out.len() < 72 * 1024 * 1024,
            "{name}: {} MiB",
            out.len() >> 20
        );
        assert!(out.len() > 32 * 1024 * 1024, "{name}: zu früh gekürzt");
        assert!(
            out.ends_with(&format!("\n\n{CUT}\n")),
            "{name}: Hinweis fehlt, Ende {:?}",
            tail(&out)
        );
        // Eigener Absatz auf oberster Ebene, nicht Teil von Zitat, Liste oder Tabelle.
        assert!(
            outline(&out).ends_with(&format!("<p>{CUT}</p>")),
            "{name}: Hinweis steht nicht in einem eigenen Absatz"
        );
    }
    // Unter der Grenze: vollständig und ohne Hinweis.
    let out = convert(
        &Document::parse(&amplified(4_000, "", "<p><a href=x>T</a></p>", "")),
        &url,
        None,
    );
    assert!(out.ends_with("\n\nENDE\n"), "{:?}", tail(&out));
    assert_eq!(out.matches("[T](").count(), 4_000);
}

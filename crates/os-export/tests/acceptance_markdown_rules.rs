//! Unabhängige Abnahme OUT-289: jede Umwandlungsregel an eigenen Seiten, Erwartungen von Hand aus
//! `docs/spec/06-output-ops.md` OUT-289 (samt Klarstellung 29.12.2026), ONPAGE-140 und TECH-002.
// acceptance: independent
#[path = "acceptance_markdown_support/mod.rs"]
mod support;
use os_model::ContentAreaConfig;
use support::*;

// spec: OUT-289
// acceptance: independent
#[test]
fn a_page_of_fully_specified_constructs_is_converted_byte_for_byte() {
    let html = r##"<!doctype html>
<html lang="de"><head><title>Nicht im Text</title><style>p{color:red}</style></head>
<body>
<!-- Kommentar -->
<h1>  Fahrrad
  mieten </h1>
<p>Ein <strong>gutes</strong> Rad,
   ein <em>leichtes</em> Rad und <del>kein</del> <code>Auto</code>.<br>Zweite Zeile.</p>
<h2>Weiter</h2><h3></h3>
<p><a href="../preise?tag=1&amp;ort=k" title="Alle Preise">Preise</a> und <a href="#kontakt">Kontakt</a></p>
<img src="/bild.png" alt="Rotes Rad">
<hr>
<blockquote>Sehr gut.</blockquote>
<pre><code class="language-rust">fn main() {
    println!("*");
}
</code></pre>
<dl><dt>Rahmen</dt><dd>Aus Stahl.</dd></dl>
<h6>Ende</h6>
</body></html>"##;
    let expected = r#"# Fahrrad mieten

Ein **gutes** Rad, ein *leichtes* Rad und ~~kein~~ `Auto`.\
Zweite Zeile.

## Weiter

[Preise](https://a.test/preise?tag=1&ort=k "Alle Preise") und [Kontakt](#kontakt)

![Rotes Rad](https://a.test/bild.png)

---

> Sehr gut.

```rust
fn main() {
    println!("*");
}
```

**Rahmen**

Aus Stahl.

###### Ende
"#;
    assert_eq!(md(html), expected);
}

// spec: OUT-289
// acceptance: independent
#[test]
fn removed_elements_take_their_content_along() {
    for removed in [
        "<script>WEG</script>",
        "<style>WEG</style>",
        "<noscript><p>WEG</p><img src=weg.png></noscript>",
        "<template><p>WEG</p></template>",
        "<iframe src=weg.html>WEG</iframe>",
        "<object data=weg.swf><p>WEG</p></object>",
        "<embed src=weg.swf>",
        "<canvas>WEG</canvas>",
        "<svg><title>WEG</title><text>WEG</text><a href=weg.html>WEG</a></svg>",
        "<input value=WEG placeholder=WEG>",
        "<select><option>WEG</option></select>",
        "<button>WEG</button>",
        "<textarea>WEG</textarea>",
        "<!-- WEG -->",
        "<p hidden>WEG</p>",
        "<div hidden=''><a href=weg.html>WEG</a><h2>WEG</h2></div>",
    ] {
        let out = md(&format!("<p>vor</p>{removed}<p>nach</p>"));
        assert_eq!(out, "vor\n\nnach\n", "{removed}");
    }
    assert_eq!(
        seen("<form action=/suche><p>Suche</p><label>Wort <input name=q></label><button>Los</button></form>"),
        "<p>Suche</p><p>Wort</p>"
    );
    assert_eq!(seen("<p>a<!-- x -->b<script>1</script>c</p>"), "<p>abc</p>");
}

// spec: OUT-289
// acceptance: independent
#[test]
fn headings_are_atx_single_line_and_empty_ones_vanish() {
    for level in 1..=6 {
        assert_eq!(
            md(&format!("<h{level}>Titel</h{level}>")),
            format!("{} Titel\n", "#".repeat(level))
        );
    }
    check(&[
        ("<h2>a<br>b</h2>", "<h2>a b</h2>"),
        ("<h2>a<br></h2><p>c</p>", "<h2>a</h2><p>c</p>"),
        ("<h2><div>a</div><div>b</div></h2>", "<h2>a b</h2>"),
        ("<h2> \n </h2><p>c</p>", "<p>c</p>"),
        ("<h2><span></span></h2><h3>&#32;</h3><p>c</p>", "<p>c</p>"),
        // Das schließende # gehört zum Text, nicht zur ATX-Überschrift.
        ("<h2>Platz #</h2>", "<h2>Platz #</h2>"),
        ("<h2>C ##</h2>", "<h2>C ##</h2>"),
        ("<h2>#</h2>", "<h2>#</h2>"),
        ("<h2>1. Teil</h2>", "<h2>1. Teil</h2>"),
        (
            "<h1><a href=/start><img src=/logo.png alt=Firma></a></h1>",
            "<h1><a https://a.test/start|><img https://a.test/logo.png|Firma></a></h1>",
        ),
    ]);
}

// spec: OUT-289
// acceptance: independent
#[test]
fn paragraphs_breaks_and_white_space_follow_html() {
    check(&[
        ("<p>a</p><p>b</p>", "<p>a</p><p>b</p>"),
        (
            "<div>a</div><section>b</section>c",
            "<p>a</p><p>b</p><p>c</p>",
        ),
        ("<div>a<div>b</div>c</div>", "<p>a</p><p>b</p><p>c</p>"),
        ("<p>  a \n\t b  </p>", "<p>a b</p>"),
        ("<p>a <span> b </span> c</p>", "<p>a b c</p>"),
        ("<p>a</p><p> </p><div></div><p>b</p>", "<p>a</p><p>b</p>"),
        ("<p>a<br>b</p>", "<p>a<br>b</p>"),
        ("<p>a <br> b</p>", "<p>a<br>b</p>"),
        // Ein Umbruch am Rand eines Absatzes darf keinen sichtbaren Backslash hinterlassen.
        ("<p>a<br></p><p>b</p>", "<p>a</p><p>b</p>"),
        ("<p>a<br>\n</p>", "<p>a</p>"),
        (
            "<ul><li>a<br></li><li>b</li></ul>",
            "<ul><li>a</li><li>b</li></ul>",
        ),
        ("<p>a<b>b<br></b></p>", "<p>a<strong>b</strong></p>"),
    ]);
    assert_eq!(md("<p>a<br>b</p>"), "a\\\nb\n");
}

// spec: OUT-289
// acceptance: independent
#[test]
fn code_keeps_its_text_and_picks_a_long_enough_fence() {
    check(&[
        ("<p><code>a*b_c</code></p>", "<p><code>a*b_c</code></p>"),
        ("<p><code>a`b</code></p>", "<p><code>a`b</code></p>"),
        ("<p><code>`</code></p>", "<p><code>`</code></p>"),
        ("<p><code>a``b`c</code></p>", "<p><code>a``b`c</code></p>"),
        ("<p><code>`a`</code></p>", "<p><code>`a`</code></p>"),
        ("<p><code>\\</code></p>", "<p><code>\\</code></p>"),
        (
            "<p><code>&lt;script&gt;</code></p>",
            "<p><code>‹script></code></p>",
        ),
        ("<p>a<code></code>b</p>", "<p>ab</p>"),
        (
            "<pre><code class='language-js'>a\n  b</code></pre>",
            "<pre js>a\n  b\n</pre>",
        ),
        ("<pre class='x lang-py'>a</pre>", "<pre py>a\n</pre>"),
        ("<pre>a</pre>", "<pre>a\n</pre>"),
        // Leerzeilen im Codeblock bleiben wie im Original.
        ("<pre>a\n\n\n\nb</pre>", "<pre>a\n\n\n\nb\n</pre>"),
        (
            "<pre>```\nx\n````\n</pre><p>c</p>",
            "<pre>```\nx\n````\n</pre><p>c</p>",
        ),
        (
            "<pre># kein Titel\n[x](y)\n&lt;b&gt;</pre>",
            "<pre># kein Titel\n[x](y)\n‹b>\n</pre>",
        ),
        // Links und Bilder in Codeblöcken entfallen, ihr Text bleibt.
        (
            "<pre>siehe <a href=/x>hier</a> <img src=/b.png alt=Bild></pre>",
            "<pre>siehe hier Bild\n</pre>",
        ),
        (
            "<ul><li>Punkt<pre>a\n\n  b</pre></li></ul>",
            "<ul><li>Punkt<pre>a\n\n  b\n</pre></li></ul>",
        ),
        (
            "<blockquote><pre>a\n\nb</pre></blockquote>",
            "<quote><pre>a\n\nb\n</pre></quote>",
        ),
    ]);
    // Eine Klasse kann den Codeblock nicht sprengen.
    let out = seen("<pre><code class='language-a`b'>x</code></pre><p>c</p>");
    assert!(
        out.starts_with("<pre") && out.ends_with(">x\n</pre><p>c</p>"),
        "{out}"
    );
    // Wagenrücklauf aus Zeichenreferenzen: die Ausgabe kennt nur LF.
    md("<pre>a&#13;&#10;b&#13;c</pre>");
    md("<p>a&#13;b</p>");
    // Text, der mit U+FEFF beginnt, ergibt keine Datei mit BOM.
    md("<p>&#65279;Hallo</p>");
}

// spec: OUT-289
// acceptance: independent
#[test]
fn lists_keep_numbering_nesting_and_block_content() {
    assert_eq!(
        md("<ol start=99><li>a</li><li>b<ul><li>c</li></ul></li></ol>")
            .lines()
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>(),
        // Einrückung um die Breite des Listenzeichens `100. `.
        ["99. a", "100. b", "     - c"]
    );
    assert_eq!(
        md("<ul><li>a<ol><li>b</li></ol></li></ul>")
            .lines()
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>(),
        ["- a", "  1. b"]
    );
    check(&[
        (
            "<ul><li>a</li><li>b</li></ul>",
            "<ul><li>a</li><li>b</li></ul>",
        ),
        (
            "<ol><li>a</li><li>b</li></ol>",
            "<ol 1><li>a</li><li>b</li></ol>",
        ),
        ("<ol start=0><li>a</li></ol>", "<ol 0><li>a</li></ol>"),
        ("<ol start=x><li>a</li></ol>", "<ol 1><li>a</li></ol>"),
        (
            "<ul><li>a<ul><li>b<ul><li>c</li></ul></li></ul></li><li>d</li></ul>",
            "<ul><li>a<ul><li>b<ul><li>c</li></ul></li></ul></li><li>d</li></ul>",
        ),
        (
            "<ul><li>a</li><li></li><li> </li><li>b</li></ul>",
            "<ul><li>a</li><li>b</li></ul>",
        ),
        (
            "<ul><li><p>a</p><p>b</p></li><li>c</li></ul>",
            "<ul><li>a b</li><li>c</li></ul>",
        ),
        (
            "<ul><li><h3>T</h3><p>x</p></li></ul>",
            "<ul><li><h3>T</h3>x</li></ul>",
        ),
        (
            "<ul><li>a</li></ul><p>danach</p>",
            "<ul><li>a</li></ul><p>danach</p>",
        ),
        (
            "<blockquote><ul><li>a</li></ul><p>b</p></blockquote>",
            "<quote><ul><li>a</li></ul><p>b</p></quote>",
        ),
        (
            "<ul><li>- a</li><li>1. b</li><li>[ ] c</li></ul>",
            "<ul><li>- a</li><li>1. b</li><li>[ ] c</li></ul>",
        ),
        (
            "<dl><dt>A</dt><dd>eins</dd><dd>zwei</dd><dt>B</dt><dd>drei</dd></dl>",
            "<p><strong>A</strong></p><p>eins</p><p>zwei</p><p><strong>B</strong></p><p>drei</p>",
        ),
        // Bereits fetter Begriff: keine doppelten Sternchen.
        (
            "<dl><dt><b>A</b></dt><dd>x</dd></dl>",
            "<p><strong>A</strong></p><p>x</p>",
        ),
    ]);
    // Nummern, die Markdown nicht kennt, verlieren weder Text noch Absatz.
    for start in ["-3", "9999999999", "999999999"] {
        let out = parts(&md(&format!(
            "<ol start={start}><li>eins</li><li>zwei</li></ol><p>drei</p>"
        )));
        for word in ["eins", "zwei", "drei"] {
            assert_eq!(out.text.matches(word).count(), 1, "start={start}: {out:?}");
        }
    }
}

// spec: OUT-289
// spec: TECH-002
// acceptance: independent
#[test]
fn links_are_absolute_and_degenerate_ones_follow_the_rules() {
    check(&[
        (
            "<a href=x.html>T</a>",
            "<p><a https://a.test/shop/x.html|>T</a></p>",
        ),
        (
            "<a href=//b.test/x>T</a>",
            "<p><a https://b.test/x|>T</a></p>",
        ),
        ("<a href=' /x '>T</a>", "<p><a https://a.test/x|>T</a></p>"),
        (
            "<a href=''>T</a>",
            "<p><a https://a.test/shop/seite.html|>T</a></p>",
        ),
        (
            "<a href=mailto:a@b.test>T</a>",
            "<p><a mailto:a@b.test|>T</a></p>",
        ),
        ("<a href=#abschnitt>T</a>", "<p><a #abschnitt|>T</a></p>"),
        ("<a>T</a>", "<p>T</p>"),
        ("<a name=x>T</a>", "<p>T</p>"),
        ("<a href=javascript:alert(1)>T</a>", "<p>T</p>"),
        ("<a href='JaVaScRiPt:alert(1)'>T</a>", "<p>T</p>"),
        ("<a href='data:text/html,x'>T</a>", "<p>T</p>"),
        ("<a href=' DATA:text/html,x'>T</a>", "<p>T</p>"),
        ("<a href='&#1; javascript:alert(1)'>T</a>", "<p>T</p>"),
        ("<a href='java&#10;scr&#9;ipt:alert(1)'>T</a>", "<p>T</p>"),
        (
            "<a href=/x title='Sag &quot;Hallo&quot; \\ (a)'>T</a>",
            "<p><a https://a.test/x|Sag \"Hallo\" \\ (a)>T</a></p>",
        ),
        (
            "<a href=/x title=''>T</a>",
            "<p><a https://a.test/x|>T</a></p>",
        ),
        // Leerer Linktext: die Adresse als Autolink.
        (
            "<a href=/x></a>",
            "<p><a https://a.test/x|>https://a.test/x</a></p>",
        ),
        (
            "<a href=/x> <span></span> </a>",
            "<p><a https://a.test/x|>https://a.test/x</a></p>",
        ),
        // Nur Bilder: Bild im Link. Entfällt das Bild (data:), steht sein Alt-Text, sonst die Adresse.
        (
            "<a href=/x><img src=/b.png alt=Bild></a>",
            "<p><a https://a.test/x|><img https://a.test/b.png|Bild></a></p>",
        ),
        (
            "<a href=/x><img src=/b.png></a>",
            "<p><a https://a.test/x|><img https://a.test/b.png|></a></p>",
        ),
        (
            "<a href=/x><img src=data:image/png;base64,AA alt=Bild></a>",
            "<p><a https://a.test/x|>Bild</a></p>",
        ),
        (
            "<a href=/x><img src=data:image/png;base64,AA></a>",
            "<p><a https://a.test/x|>https://a.test/x</a></p>",
        ),
        (
            "<a href=javascript:x()><img src=/b.png alt=Bild></a>",
            "<p><img https://a.test/b.png|Bild></p>",
        ),
        // Zeichen, an denen Ziel oder Text brechen könnten.
        (
            "<a href=/a_(b)>T</a>",
            "<p><a https://a.test/a_(b)|>T</a></p>",
        ),
        (
            "<a href='/a(b'>T</a>",
            "<p><a https://a.test/a(b|>T</a></p>",
        ),
        (
            "<a href='/a)b'>T</a>",
            "<p><a https://a.test/a)b|>T</a></p>",
        ),
        (
            "<a href=/*x*_y_>T</a>",
            "<p><a https://a.test/*x*_y_|>T</a></p>",
        ),
        (
            "<a href='/x?a=1&amp;copy=2'>T</a>",
            "<p><a https://a.test/x?a=1&copy=2|>T</a></p>",
        ),
        (
            "<a href=/x>a ] b [ c</a>",
            "<p><a https://a.test/x|>a ] b [ c</a></p>",
        ),
        (
            "<a href=/x>a<br>b</a>",
            "<p><a https://a.test/x|>a<br>b</a></p>",
        ),
        (
            "<a href=/x><b>T</b></a>",
            "<p><a https://a.test/x|><strong>T</strong></a></p>",
        ),
        (
            "Hallo!<a href=/x>T</a>",
            "<p>Hallo!<a https://a.test/x|>T</a></p>",
        ),
    ]);
    assert_eq!(md("<a href=/x></a>"), "<https://a.test/x>\n");
}

// spec: OUT-289
// spec: TECH-002
// acceptance: independent
#[test]
fn links_resolve_against_base_and_only_same_page_fragments_stay_relative() {
    let page = |body: &str| format!("<head><base href='/kern/'></head><body>{body}</body>");
    assert_eq!(
        seen(&page("<a href=x>T</a><img src=b.png alt=B>")),
        "<p><a https://a.test/kern/x|>T</a><img https://a.test/kern/b.png|B></p>"
    );
    // Mit <base> zeigt `#x` auf eine andere Seite (Auflösung nach TECH-002), ist also kein Link auf dieselbe Seite.
    assert_eq!(
        seen(&page("<a href=#x>T</a>")),
        "<p><a https://a.test/kern/#x|>T</a></p>"
    );
}

// spec: OUT-289
// acceptance: independent
#[test]
fn link_targets_with_spaces_stay_links() {
    for (html, text) in [
        ("<a href='tel:+49 30 123456'>Anrufen</a>", "Anrufen"),
        (
            "<a href='mailto:a@b.test?subject=Guten Tag'>Mail</a>",
            "Mail",
        ),
    ] {
        let found = parts(&md(html));
        assert_eq!(found.links.len(), 1, "{html}: {found:?}");
        assert_eq!(found.links[0].1, text);
        assert_eq!(found.text, text);
    }
    let found = parts(&md("<a href='tel:+49 30 123456'></a>"));
    assert_eq!(found.links.len(), 1, "{found:?}");
}

// spec: OUT-289
// acceptance: independent
#[test]
fn block_content_inside_a_link_keeps_one_link_and_its_heading() {
    let card = "<a href=/rad><h2>Rad</h2></a><p>x</p>";
    let found = parts(&md(card));
    assert_eq!(found.headings, [(2, "Rad".to_string())]);
    assert_eq!(
        found.links,
        [("https://a.test/rad".to_string(), "Rad".to_string())]
    );
    let card = "<a href=/rad><img src=/rad.png alt=Bild><h2>Rad</h2><p>Leicht.</p></a>";
    let found = parts(&md(card));
    assert_eq!(found.headings.len(), 1, "{found:?}");
    assert_eq!(found.images.len(), 1, "{found:?}");
    assert_eq!(found.links.len(), 1, "ein Link im HTML: {found:?}");
    assert!(found.text.contains("Rad") && found.text.contains("Leicht."));
}

// spec: OUT-289
// acceptance: independent
#[test]
fn images_are_absolute_and_data_images_leave_only_their_alt_text() {
    check(&[
        (
            "<img src=b.png alt='Ein Rad'>",
            "<p><img https://a.test/shop/b.png|Ein Rad></p>",
        ),
        ("<img src=/b.png>", "<p><img https://a.test/b.png|></p>"),
        (
            "<img src=/b.png alt=''>",
            "<p><img https://a.test/b.png|></p>",
        ),
        (
            "<p>a <img src=data:image/gif;base64,R0 alt=Punkt> b</p>",
            "<p>a Punkt b</p>",
        ),
        (
            "<p>a <img src='DATA:image/gif;base64,R0'> b</p>",
            "<p>a b</p>",
        ),
        (
            "<img src=/b.png alt='a ] b [ * &lt;i&gt;'>",
            "<p><img https://a.test/b.png|a ] b [ * ‹i>></p>",
        ),
        (
            "<img src=/b.png alt='a&#10;&#10;b'>",
            "<p><img https://a.test/b.png|a b></p>",
        ),
        (
            "<img src='/a (1).png' alt=B>",
            "<p><img https://a.test/a%20(1).png|B></p>",
        ),
        (
            "<figure><img src=/b.png alt=B><figcaption>Unterschrift</figcaption></figure>",
            "<p><img https://a.test/b.png|B></p><p>Unterschrift</p>",
        ),
    ]);
    assert_eq!(md("<img src=/b.png>"), "![](https://a.test/b.png)\n");
}

// spec: OUT-289
// acceptance: independent
#[test]
fn data_tables_become_gfm_tables_with_empty_cells_for_spans() {
    check(&[
        (
            "<table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>",
            "<table><tr><c>A</c><c>B</c></tr><tr><c>1</c><c>2</c></tr></table>",
        ),
        // Ohne th ist die erste Zeile die Kopfzeile.
        (
            "<table><tr><td>A</td><td>B</td></tr><tr><td>1</td><td>2</td></tr></table>",
            "<table><tr><c>A</c><c>B</c></tr><tr><c>1</c><c>2</c></tr></table>",
        ),
        (
            "<table><tr><th colspan=2>AB</th><th>C</th></tr><tr><td>1</td><td>2</td><td>3</td></tr></table>",
            "<table><tr><c>AB</c><c></c><c>C</c></tr><tr><c>1</c><c>2</c><c>3</c></tr></table>",
        ),
        (
            "<table><tr><th>A</th><th>B</th></tr><tr><td rowspan=2>x</td><td>1</td></tr><tr><td>2</td></tr></table>",
            "<table><tr><c>A</c><c>B</c></tr><tr><c>x</c><c>1</c></tr><tr><c></c><c>2</c></tr></table>",
        ),
        // Beides zugleich: 2×2 Zellen, danach rückt die dritte Spalte nach.
        (
            "<table><tr><th>A</th><th>B</th><th>C</th></tr><tr><td rowspan=2 colspan=2>x</td><td>1</td></tr><tr><td>2</td></tr></table>",
            "<table><tr><c>A</c><c>B</c><c>C</c></tr><tr><c>x</c><c></c><c>1</c></tr><tr><c></c><c></c><c>2</c></tr></table>",
        ),
        // Eine Zeile breiter als die Kopfzeile verliert keinen Text (GFM verwirft überzählige Zellen).
        (
            "<table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td><td>3</td></tr></table>",
            "<table><tr><c>A</c><c>B</c><c></c></tr><tr><c>1</c><c>2</c><c>3</c></tr></table>",
        ),
        (
            "<table><tr><th>A</th><th>B</th></tr><tr><td>1|2</td><td><code>a|b</code></td></tr></table>",
            "<table><tr><c>A</c><c>B</c></tr><tr><c>1|2</c><c><code>a|b</code></c></tr></table>",
        ),
        (
            "<table><tr><th>A</th><th>B</th></tr><tr><td>1<br>2</td><td><p>3</p><p>4</p></td></tr></table>",
            "<table><tr><c>A</c><c>B</c></tr><tr><c>1 2</c><c>3 4</c></tr></table>",
        ),
        // Überschriften in Zellen werden Text.
        (
            "<table><tr><th><h3>A</h3></th><th>B</th></tr><tr><td><h4>1</h4></td><td>2</td></tr></table>",
            "<table><tr><c>A</c><c>B</c></tr><tr><c>1</c><c>2</c></tr></table>",
        ),
        (
            "<table><tr><th>A</th><th>B</th></tr><tr><td><a href=/x>T</a></td><td><img src=/b.png alt=B></td></tr></table>",
            "<table><tr><c>A</c><c>B</c></tr><tr><c><a https://a.test/x|>T</a></c><c><img https://a.test/b.png|B></c></tr></table>",
        ),
    ]);
    let out = md("<table><tr><th>A</th><th>B</th></tr><tr><td>1|2</td><td>x</td></tr></table>");
    assert!(out.contains(r"1\|2"), "{out}");
}

// spec: OUT-289
// acceptance: independent
#[test]
fn layout_tables_become_paragraphs() {
    check(&[
        (
            "<table><tr><td>a</td></tr><tr><td>b</td></tr></table>",
            "<p>a</p><p>b</p>",
        ),
        ("<table></table><p>x</p>", "<p>x</p>"),
    ]);
    // Die äußere Tabelle ist Layout, die innere eine gewöhnliche Tabelle.
    let out = seen(
        "<table><tr><td>links</td><td><table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table></td></tr></table>",
    );
    assert_eq!(
        out,
        "<p>links</p><table><tr><c>A</c><c>B</c></tr><tr><c>1</c><c>2</c></tr></table>"
    );
    // Zeilen vor der ersten Zeile mit th stehen als Absätze vor der Tabelle.
    let out = seen(
        "<table><tr><td>Vor</td><td>spann</td></tr><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>",
    );
    let (before, table) = out.split_once("<table>").expect("Tabelle");
    assert!(
        before.starts_with("<p>") && before.ends_with("</p>"),
        "{out}"
    );
    assert!(before.contains("Vor") && before.contains("spann"), "{out}");
    assert_eq!(
        table,
        "<tr><c>A</c><c>B</c></tr><tr><c>1</c><c>2</c></tr></table>"
    );
}

// spec: OUT-289
// spec: ONPAGE-140
// acceptance: independent
#[test]
fn the_content_area_switch_drops_or_keeps_navigation_and_footer() {
    let page = "<body><header><h1>Kopf</h1></header><nav><a href=/n>Navi</a></nav>\
        <main><h2>Inhalt</h2><p>Text</p><p hidden>Versteckt</p><div class='menu mobile-menu'>Mobil</div></main>\
        <section id=comments>Kommentar</section><aside>Rand</aside><footer>Fuss</footer></body>";
    let area = ContentAreaConfig::default();
    let on = convert_checked(page, Some(&area));
    assert_eq!(
        outline(&on),
        "<h2>Inhalt</h2><p>Text</p><p>Mobil</p><p>Kommentar</p>"
    );
    let off = md(page);
    assert_eq!(
        outline(&off),
        "<h1>Kopf</h1><p><a https://a.test/n|>Navi</a></p><h2>Inhalt</h2><p>Text</p><p>Mobil</p>\
         <p>Kommentar</p><p>Rand</p><p>Fuss</p>"
    );
    let own = ContentAreaConfig {
        include_elements: vec!["main".into()],
        exclude_classes: vec!["mobile-menu".into()],
        ..ContentAreaConfig::default()
    };
    assert_eq!(
        outline(&convert_checked(page, Some(&own))),
        "<h2>Inhalt</h2><p>Text</p>"
    );
    let own = ContentAreaConfig {
        exclude_ids: vec!["comments".into()],
        ..ContentAreaConfig::default()
    };
    assert!(!convert_checked(page, Some(&own)).contains("Kommentar"));
    // <base> steht außerhalb des Bereichs und gilt trotzdem.
    let based = "<head><base href=/kern/></head><body><main><a href=x>T</a></main></body>";
    assert_eq!(
        outline(&convert_checked(based, Some(&area))),
        "<p><a https://a.test/kern/x|>T</a></p>"
    );
}

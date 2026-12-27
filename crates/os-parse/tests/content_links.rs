//! Stellen der Links im Text des Inhaltsbereichs (08 AI-091).
use os_parse::content::{area_text, area_text_with_links};
use os_parse::dom::Document;

// spec: AI-091
#[test]
fn links_are_located_in_the_same_text_as_the_content_area() {
    let doc = Document::parse(
        "<body><nav><a href='/n'>Menü</a></nav>\n <p><a href='/a'> Zelte </a> für Übernachtungen: <a name='x'>Marke</a>, \
         <a href='/b'><b>dichtes</b> Zelt</a>.</p><p>Ein dichtes Zelt <a href='/c'><img src='z.png'></a></p></body>",
    );
    let area =
        os_parse::ParseConfig::from_crawl_config(&os_model::CrawlConfig::default()).content_area;
    let (text, links) = area_text_with_links(&doc, &area);
    assert_eq!(text, area_text(&doc, &area));
    let linked: Vec<&str> = links.iter().map(|l| &text[l.clone()]).collect();
    assert_eq!(linked, ["Zelte", "dichtes Zelt"]);
    // Das zweite „dichtes Zelt“ ist frei.
    assert!(links[1].end < text.rfind("dichtes Zelt").unwrap());
}

//! Tabellentest des Musterschlüssels (CRAWL-152), rein rechnerisch.

use os_url::parse_start_url;
use os_url::pattern::{PatternKey, PatternKeyer};

fn keyer(rules: &[&str], id_min_length: u32) -> PatternKeyer {
    let rules: Vec<String> = rules.iter().map(|r| r.to_string()).collect();
    PatternKeyer::new(&rules, id_min_length).unwrap()
}

fn key_with(keyer: &PatternKeyer, url: &str) -> PatternKey {
    let norm = parse_start_url(url).unwrap();
    keyer.key(&norm.url, &norm.encoded)
}

fn key(url: &str) -> PatternKey {
    key_with(&keyer(&[], 20), url)
}

// spec: CRAWL-152
#[test]
fn the_key_table() {
    // (URL, Schlüssel, verfolgt)
    let table = [
        (
            "https://site.test/produkte/4711/bilder/?groesse=l&farbe=rot",
            "site.test/produkte/{n}/bilder?farbe&groesse",
            true,
        ),
        // Ziffern beliebiger Länge
        ("http://site.test/liste/7", "site.test/liste/{n}", true),
        (
            "http://site.test/liste/123456789012345678901234567890",
            "site.test/liste/{n}",
            true,
        ),
        // Kennungen
        (
            "http://site.test/o/3F2504E0-4f89-11d3-9a0c-0305e82c3301",
            "site.test/o/{id}",
            true,
        ),
        (
            "http://site.test/o/abcdef0123456789abc",
            "site.test/o/abcdef0123456789abc",
            false,
        ),
        (
            "http://site.test/o/abcdef0123456789abcd",
            "site.test/o/{id}",
            true,
        ),
        (
            "http://site.test/o/-------------------------",
            "site.test/o/-------------------------",
            false,
        ),
        // bleibt, wie es ist
        ("http://site.test/seite-12", "site.test/seite-12", false),
        ("http://site.test/12.html", "site.test/12.html", false),
        ("http://site.test/Seite/", "site.test/Seite", false),
        ("http://site.test/seite/", "site.test/seite", false),
        ("http://site.test/a//b", "site.test/a//b", false),
        // Schrägstrich, Wurzel, Schema, Port, Host
        ("http://site.test/seite/17", "site.test/seite/{n}", true),
        ("http://site.test/seite/17/", "site.test/seite/{n}", true),
        ("http://site.test/", "site.test/", false),
        ("https://site.test/", "site.test/", false),
        ("https://site.test:443/7", "site.test/{n}", true),
        ("https://SITE.test:8443/7", "site.test:8443/{n}", true),
        ("https://b.site.test/7", "b.site.test/{n}", true),
        // Parameter
        ("http://site.test/s?b=1&a=2&b=3", "site.test/s?a&b", true),
        ("http://site.test/s?a=9&b=", "site.test/s?a&b", true),
        ("http://site.test/s?druck", "site.test/s?druck", true),
        ("http://site.test/?druck", "site.test/?druck", true),
        ("http://site.test/s?", "site.test/s", false),
        ("http://site.test/s?&&", "site.test/s", false),
        (
            "http://site.test/s?gr%c3%b6%c3%9fe=1",
            "site.test/s?gr%C3%B6%C3%9Fe",
            true,
        ),
    ];
    for (url, text, tracked) in table {
        let k = key(url);
        assert_eq!((k.text.as_str(), k.tracked), (text, tracked), "{url}");
        assert!(!k.by_rule);
    }
}

// spec: CRAWL-152
#[test]
fn the_minimum_length_of_identifiers_is_configurable() {
    let k = keyer(&[], 16);
    assert_eq!(
        key_with(&k, "http://site.test/0123456789abcdef").text,
        "site.test/{id}"
    );
    assert!(!key_with(&k, "http://site.test/0123456789abcde").tracked);
}

// spec: CRAWL-152
#[test]
fn the_first_matching_rule_is_the_key() {
    let (rot, blau) = (
        "http://site.test/filter/rot/",
        "https://site.test/filter/blau/gross?x=1",
    );
    assert_ne!(key(rot).text, key(blau).text);

    let rule = r"https?://site\.test/filter/.*";
    let k = keyer(&["", rule, r".*/blau/.*"], 20);
    for url in [rot, blau] {
        let key = key_with(&k, url);
        assert_eq!(
            (key.text.as_str(), key.by_rule, key.tracked),
            (rule, true, true)
        );
    }
    assert_eq!(
        key_with(&k, "http://site.test/x/blau/y").text,
        r".*/blau/.*"
    );
    // Vollübereinstimmung: ohne `.*` trifft das Muster keine URL.
    let k = keyer(&["/filter/"], 20);
    assert_eq!(key_with(&k, rot).text, "site.test/filter/rot");
    // Der Pfadstamm bleibt der des normalen Schlüssels.
    let k = keyer(&[".*"], 20);
    let norm = parse_start_url("http://site.test/a/7?x=1").unwrap();
    assert_eq!(k.stem(&norm.url), "site.test/a/{n}");
    assert!(PatternKeyer::new(&["(".to_string()], 20).is_err());
}

// spec: CRAWL-152
#[test]
fn counters_and_numeric_pairs_are_recognised_in_the_key() {
    let names: Vec<String> = os_model::PATTERN_COUNTER_NAMES
        .iter()
        .map(|s| s.to_string())
        .collect();
    let counter = |k: &os_url::PatternKey, address: &str| {
        let url = url::Url::parse(address).unwrap();
        k.counter_name(&url, &names).map(str::to_string)
    };
    let of = |address: &str| counter(&key(address), address);
    let monat = "http://site.test/kalender?Monat=3&ansicht=liste";
    assert_eq!(of(monat).as_deref(), Some("Monat"));
    assert!(!key(monat).numeric_pair());
    assert_eq!(of("http://site.test/termine?ansicht=3"), None);
    assert_eq!(of("http://site.test/page/3"), None);
    // Mehrere Zählparameter: der erste in der Reihenfolge der URL, nicht des sortierten Schlüssels.
    let first = of("http://site.test/a?x=1&year=2025&month=3&day=1");
    assert_eq!(first.as_deref(), Some("year"));
    assert!(key("http://site.test/archiv/2024/12/").numeric_pair());
    assert!(!key("http://site.test/archiv/2024/x/12/").numeric_pair());
    // Der Schlüssel einer Vorrangregel ist ein Regex, kein Pfad.
    let address = "http://site.test/a?page=1";
    let k = key_with(&keyer(&[r".*\?page=.*"], 20), address);
    assert!(k.by_rule && counter(&k, address).is_none() && !k.numeric_pair());
}

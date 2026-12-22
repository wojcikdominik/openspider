use super::*;
use crate::frontier::{Cand, Core, FoundVia, Purpose, QueueItem};
use os_model::{
    DiscoveryKind, FixedClock, NotCrawledReason, RedirectType, ResourceKind, Timestamp,
};
use os_url::{parse_start_url, NormUrl, RuleSet};

fn norm(s: &str) -> NormUrl {
    parse_start_url(s).unwrap()
}

fn cand(n: &NormUrl, via: FoundVia) -> Cand<'_> {
    Cand {
        norm: n,
        internal: true,
        kind: DiscoveryKind::Link,
        via,
        resource: None,
        store: true,
        crawl: true,
        reason: None,
        resource_like: false,
        apply_rules: true,
        purpose: Purpose::Page,
        source: None,
    }
}

const HTTP: FoundVia = FoundVia::Redirect {
    kind: RedirectType::Http,
    from_resource: false,
};

/// Kernzustand mit eingeschaltetem Wächter; `cap` ist der Musterdeckel.
struct Rig {
    core: Core,
    rules: RuleSet,
    batch: WriteBatch,
}

impl Rig {
    fn new(cap: u64, change: impl FnOnce(&mut CrawlConfig)) -> Self {
        let mut cfg = CrawlConfig::default();
        cfg.limits.max_urls_per_pattern = cap;
        cfg.trap_guard.enabled = true;
        change(&mut cfg);
        let mut core = Core::new(0, None);
        core.limits = cfg.limits.clone();
        let start = Timestamp::from_db("2026-01-01T00:00:00.000Z").unwrap();
        let clock = Arc::new(FixedClock::new(start, std::time::Duration::from_millis(1)));
        crate::pattern_guard::initialize(&mut core, &cfg, clock).unwrap();
        Rig {
            core,
            rules: RuleSet::compile(&[], &[], false).unwrap(),
            batch: WriteBatch::default(),
        }
    }

    fn find(&mut self, c: &Cand<'_>) -> UrlId {
        self.core
            .discover(c, Some(1), 0, 0, &self.rules, &mut self.batch)
    }

    /// Findet die Adresse über einen Weg; `true`, wenn sie aufgenommen ist.
    fn via(&mut self, url: &str, via: FoundVia) -> bool {
        let id = self.find(&cand(&norm(url), via));
        self.core.frontier.contains(id)
    }

    fn link(&mut self, url: &str) -> bool {
        self.via(url, FoundVia::Link)
    }

    /// Findet die Adresse und ruft sie mit diesem Quelltext-Hash ab.
    fn fetch(&mut self, url: &str, hash: u64) {
        let n = norm(url);
        let id = self.find(&cand(&n, FoundVia::Link));
        if self.core.frontier.contains(id) {
            let guard = self.core.pattern_guard.as_mut().unwrap();
            guard.page_fetched(id, &n.url, &n.encoded, PageHash(hash, 1), &mut self.batch);
        }
    }

    /// Belege des Batches: Signal, Muster, aufgenommen.
    fn evidence(&self) -> Vec<(TrapSignal, &str, u64)> {
        let all = self.batch.trap_evidence.iter();
        all.map(|e| (e.signal, e.pattern.as_str(), e.admitted))
            .collect()
    }
}

// spec: CRAWL-153
#[test]
fn a_repeated_block_is_found_at_its_first_place() {
    let find = |path: &str| {
        let url = norm(&format!("http://site.test{path}")).url;
        let segments = path_segments(&url);
        repeated_block(&segments).map(|(end, len)| (prefix(&url, &segments, end), len))
    };
    let hit = |pattern: &str, len| Some((format!("site.test{pattern}"), len));
    for (path, expected) in [
        ("/a/b/a/b/", hit("/a/b", 2)),
        ("/a/b/a/b", hit("/a/b", 2)),
        ("/a/b/a/b/a/b/", hit("/a/b", 2)),
        ("/x/y/a/b/a/b/", hit("/x/y/a/b", 2)),
        ("/x/x/x/", hit("/x", 1)),
        ("/x/x/x/x/", hit("/x", 1)),
        ("/a/b/c/A/B/C/d", hit("/a/b/c", 3)),
        ("/Neu/neu/NEU", hit("/neu", 1)),
        // Frühester Beginn vor kürzester Blocklänge.
        ("/a/b/a/b/b/b", hit("/a/b", 2)),
        ("/seite/1/seite/1/", hit("/seite/1", 2)),
        ("/x/x/", None),
        ("/", None),
        ("/a/b/a/", None),
        ("/a/b/c/d/a/b/c/d/", None),
        ("/2025/2025/2025/", None),
        ("/1/2/1/2/", None),
        ("/archiv/2024/12/", None),
        ("/liste/3/7/", None),
    ] {
        assert_eq!(find(path), expected, "{path}");
    }
}

// spec: CRAWL-153
#[test]
fn the_first_signal_decides_and_counts_alone() {
    let mut rig = Rig::new(0, |c| c.trap_guard.max_path_segments = 4);
    for n in 3..=6 {
        let admitted = rig.link(&format!("http://site.test{}", "/x".repeat(n)));
        assert_eq!(admitted, n < 6, "{n}");
    }
    assert_eq!(rig.evidence(), [(TrapSignal::Repeat, "site.test/x/", 3)]);
    let rejection = &rig.batch.trap_rejections[0];
    assert_eq!(rejection.signal, TrapSignal::Repeat);
    let reasons: Vec<_> = rig
        .batch
        .new_urls
        .iter()
        .map(|u| u.not_crawled_reason)
        .collect();
    assert_eq!(
        reasons,
        [None, None, None, Some(NotCrawledReason::TrapGuard)]
    );
    // Die drei Pfade belegen keinen Platz unter `depth`.
    let (deep, params) = ("http://site.test/a/b/c/d", "http://site.test/a/b/c/d/e?p=1");
    assert!(rig.link(&format!("{deep}/1")) && rig.link(&format!("{deep}/2")));
    assert!(rig.link(params));
    assert!(!rig.link(&format!("{deep}/e/f/g")));
    assert_eq!(rig.batch.trap_evidence[1].pattern, "site.test/a/b/c/d");
    let detail = &rig.batch.trap_evidence[1].detail;
    assert_eq!(detail["path_segments"], 7);
}

// spec: CRAWL-153
#[test]
fn param_sets_count_combinations_not_values_or_order() {
    let mut rig = Rig::new(0, |c| {
        c.trap_guard.param_sets = 3;
        c.trap_guard.param_extra_urls = 2;
    });
    let base = "http://site.test/suche";
    // Zwei Kombinationen, viele Werte, vertauschte Reihenfolge, mit Blätterung: kein Signal.
    for n in 0..200 {
        assert!(rig.link(&format!("{base}?a={n}&b=1")) && rig.link(&format!("{base}?b={n}&a=x")));
        assert!(rig.link(&format!("{base}?a={n}&c=1&Page=2")));
    }
    // Einzelne Namen zählen nicht, auch nicht neben der Blätterung.
    for name in ["d", "e", "f", "g", "seite", "OFFSET"] {
        assert!(rig.link(&format!("{base}?{name}=1")));
        assert!(rig.link(&format!("{base}?{name}=1&page=2&start=20")));
    }
    assert!(rig.link(base));
    // Die dritte Kombination erreicht die Schwelle und belegt den ersten der zwei Plätze.
    assert!(rig.link(&format!("{base}?b=1&c=1")) && rig.link(&format!("{base}?a=neu&b=1")));
    assert!(!rig.link(&format!("{base}?b=1&c=2")) && !rig.link(&format!("{base}?d=1&e=1")));
    assert!(!rig.link(&format!("{base}?a=neu&b=1&page=2")));
    assert_eq!(
        rig.evidence(),
        [(TrapSignal::Params, "site.test/suche", 602)]
    );
    assert_eq!(rig.batch.trap_evidence[0].detail["param_sets"], 3);
    // Blätterung und einzelne Filter gehen auch danach weiter.
    for query in ["page=7", "a=9", "z=1&paged=3", "p=1&pg=2&seite=3"] {
        assert!(rig.link(&format!("{base}?{query}")), "{query}");
    }
    // Ohne Parameter, anderer Pfad, anderer Host: nicht betroffen.
    assert!(rig.link("http://site.test/suche/"));
    assert!(rig.link("http://site.test/hilfe?a=1&b=1"));
    assert!(rig.link("http://b.site.test/suche?a=1&b=1"));
}

// spec: CRAWL-153, CRAWL-152
#[test]
fn a_rule_keeps_the_path_stem_for_params_and_is_the_pattern_for_content() {
    let rule = r"http://site\.test/f/.*";
    let mut rig = Rig::new(0, |c| {
        c.limits.pattern_rules = vec![rule.into()];
        c.trap_guard.param_sets = 2;
        c.trap_guard.param_extra_urls = 0;
        c.trap_guard.content_min_pages = 2;
    });
    assert!(rig.link("http://site.test/f/1?a=1&x=1"));
    assert!(!rig.link("http://site.test/f/2?b=1&x=1"));
    assert_eq!(rig.evidence(), [(TrapSignal::Params, "site.test/f/{n}", 1)]);
    rig.batch = WriteBatch::default();
    rig.fetch("http://site.test/f/rot", 7);
    rig.fetch("http://site.test/f/blau/gross", 7);
    assert_eq!(rig.evidence(), [(TrapSignal::Content, rule, 3)]);
    assert!(!rig.link("http://site.test/f/gelb"));
}

// spec: CRAWL-153
#[test]
fn content_locks_the_pattern_at_the_share_and_keeps_queued_urls() {
    let page = |n: u64| format!("http://site.test/p/{n}");
    let mut rig = Rig::new(0, |c| c.trap_guard.content_min_pages = 10);
    // 2 von 9 verschieden, die zehnte Seite erreicht 80 Prozent genau.
    for n in 1..=9 {
        rig.fetch(&page(n), if n <= 2 { n } else { 99 });
    }
    assert!(rig.link(&page(50)) && rig.evidence().is_empty());
    rig.fetch(&page(10), 99);
    assert_eq!(
        rig.evidence(),
        [(TrapSignal::Content, "site.test/p/{n}", 11)]
    );
    let e = &rig.batch.trap_evidence[0];
    let detail = serde_json::Value::Object(e.detail.clone());
    let hash = format!("{:016x}{:016x}", 99, 1);
    let expected = serde_json::json!({"pages": 10, "same_pages": 8, "share": 80, "hash": hash});
    assert_eq!(detail, expected);
    assert!(e.examples.is_empty());
    assert!(!rig.link(&page(51)) && rig.link("http://site.test/q/51"));
    // Ein ausgenommener Weg nimmt weiter auf und führt den Beleg nach.
    assert!(rig.via(&page(51), HTTP));
    assert_eq!(rig.batch.trap_evidence.last().unwrap().admitted, 12);
    // Eine andere Seite nach der Sperre ändert nichts mehr.
    rig.batch = WriteBatch::default();
    rig.fetch(&page(50), 5);
    assert!(rig.evidence().is_empty() && !rig.link(&page(52)));
}

// spec: CRAWL-153
#[test]
fn a_share_just_below_the_threshold_does_not_lock() {
    let mut rig = Rig::new(0, |_| {});
    // Drei von vier Seiten gleich, tausend Seiten lang.
    for n in 1..=1_000 {
        let hash = if n % 4 == 0 { 1_000 + n } else { 7 };
        rig.fetch(&format!("http://site.test/p/{n}"), hash);
    }
    assert!(rig.batch.trap_evidence.is_empty());
}

const MD5: &str = "0123456789abcdef0123456789abcdef";
const TEN_WORDS: &str = "eins zwei drei vier\nfünf sechs sieben acht neun zehn";

fn item(url: &str, replace: bool) -> QueueItem {
    QueueItem {
        attempt: 0,
        id: UrlId(1),
        url: url.into(),
        depth: Some(1),
        priority: 0,
        seq: 1,
        purpose: Purpose::Page,
        hops: 0,
        session: 0,
        replace,
    }
}

fn facts(status: u16, class: ContentClass, md5: Option<&str>) -> FetchFacts {
    FetchFacts {
        status_code: status,
        content_class: class,
        hash_md5: md5.map(str::to_string),
        ..FetchFacts::default()
    }
}

fn parsed(text: &str) -> ParsedPage {
    let key = os_model::ExtKey::from_static("content.text");
    ParsedPage {
        ext: vec![(key, os_model::Value::Text(text.to_string()))],
        ..ParsedPage::default()
    }
}

fn guarded() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.trap_guard.enabled = true;
    cfg
}

// spec: CRAWL-153
#[test]
fn only_successful_html_pages_with_ten_words_count() {
    let html = ContentClass::Html;
    let hash = |facts: &FetchFacts, page: Option<&ParsedPage>| {
        let item = item("http://site.test/1", false);
        content_page(&guarded(), &item, facts, page, None).map(|(_, hash)| hash.to_hex())
    };
    let page = parsed(TEN_WORDS);
    let good = facts(200, html, Some(MD5));
    assert_eq!(hash(&good, Some(&page)).as_deref(), Some(MD5));
    for bad in [
        facts(404, html, Some(MD5)),
        facts(301, html, Some(MD5)),
        facts(0, html, Some(MD5)),
        facts(200, ContentClass::Pdf, Some(MD5)),
        facts(200, html, None),
    ] {
        assert_eq!(hash(&bad, Some(&page)), None);
    }
    let nine = TEN_WORDS.trim_end_matches(" zehn");
    for text in ["", "  \n ", nine] {
        assert_eq!(hash(&good, Some(&parsed(text))), None, "{text:?}");
    }
    assert_eq!(hash(&good, None), None);
}

// spec: CRAWL-153, CRAWL-078
#[test]
fn with_rendering_the_rendered_text_is_compared() {
    let mut cfg = guarded();
    cfg.rendering.mode = RenderingMode::JavaScript;
    let hash = |md5: &str, text: &str, status: Option<&str>| {
        let item = item("http://site.test/1", false);
        let facts = facts(200, ContentClass::Html, Some(md5));
        content_page(&cfg, &item, &facts, Some(&parsed(text)), status).map(|(_, hash)| hash)
    };
    let other = "f".repeat(32);
    let first = hash(MD5, TEN_WORDS, Some("ok"));
    assert!(first.is_some());
    assert_eq!(first, hash(&other, TEN_WORDS, Some("ok")));
    assert_ne!(first, hash(MD5, &format!("{TEN_WORDS} elf"), Some("ok")));
    assert_eq!(hash(MD5, "Seite wird geladen", Some("ok")), None);
    // Ohne gerenderten Inhalt lässt sich nichts vergleichen.
    for status in [Some("timeout"), Some("crashed"), Some("failed"), None] {
        assert_eq!(hash(MD5, TEN_WORDS, status), None, "{status:?}");
    }
    // Der Wert steht in der Datei: Er darf sich nie ändern (FNV-1a, 128 Bit, Prüfwert von „a“).
    let a = PageHash::of_text("a").to_hex();
    assert_eq!(a, "d228cb696f1a8caf78912b704e4a8964");
    assert_eq!(PageHash::from_hex(&a), Some(PageHash::of_text("a")));
}

// spec: CRAWL-153, CRAWL-131, CRAWL-004
#[test]
fn recrawled_pages_and_fragment_urls_are_not_counted_again() {
    let mut cfg = guarded();
    let facts = facts(200, ContentClass::Html, Some(MD5));
    let page = parsed(TEN_WORDS);
    let counts = |cfg: &CrawlConfig, url: &str, replace| {
        content_page(cfg, &item(url, replace), &facts, Some(&page), None).is_some()
    };
    assert!(counts(&cfg, "http://site.test/1", false));
    assert!(!counts(&cfg, "http://site.test/1", true));
    assert!(!counts(&cfg, "http://site.test/1#a", false));
    cfg.trap_guard.signals = vec![TrapGuardSignal::Repeat];
    assert!(!counts(&cfg, "http://site.test/1", false));
}

// spec: CRAWL-153
#[test]
fn few_hashes_suffice_to_recognise_the_share() {
    let count = |hashes: &mut dyn Iterator<Item = u64>| {
        let mut pages = PageHashes::default();
        hashes.for_each(|h| pages.add(PageHash(h, 1)));
        assert!(pages.candidates.len() <= CANDIDATES);
        (pages.pages, pages.top().unwrap())
    };
    // Bis zur Zahl der Plätze genau, auch wenn der häufigste Hash zuletzt kommt.
    let (n, (hash, same)) = count(&mut (1..128).chain(std::iter::repeat_n(999, 508)));
    assert_eq!((n, hash.0, same), (635, 999, 508));
    // Danach nie zu viel und höchstens ein Hundertachtundzwanzigstel zu wenig, in jeder Mischung.
    for every in [2u64, 5, 10] {
        let (n, (hash, same)) =
            count(&mut (1..=50_000).map(|i| if i % every == 0 { 7 } else { 1_000 + i }));
        let exact = 50_000 / every as u32;
        assert_eq!(hash.0, 7);
        assert!(
            same <= exact && exact - same <= n / CANDIDATES as u32,
            "{same}"
        );
    }
    // Lauter verschiedene Seiten: Die Zahl bleibt klein.
    let (_, (_, same)) = count(&mut (1..=50_000));
    assert_eq!(same, 1);
}

// spec: CRAWL-153
#[test]
fn exempt_ways_are_never_rejected_but_count() {
    let hsts = FoundVia::Redirect {
        kind: RedirectType::HstsPolicy,
        from_resource: false,
    };
    let x = |n: usize| format!("http://site.test{}", "/x".repeat(n));
    for via in [FoundVia::Start, FoundVia::List, HTTP, hsts] {
        let mut rig = Rig::new(0, |c| c.trap_guard.evidence_pages = 1);
        assert!(rig.via(&x(3), via) && rig.via(&x(4), via), "{via:?}");
        assert!(!rig.link(&x(5)), "{via:?} zählt mit");
        assert_eq!(rig.evidence()[0].2, 2);
        // Auf einem ausgenommenen Weg wird die abgewiesene URL nachgeholt und bleibt es.
        assert!(rig.via(&x(5), via) && rig.link(&x(5)));
        assert_eq!(rig.evidence().last().unwrap().2, 3);
    }
    let image_target = FoundVia::Redirect {
        kind: RedirectType::Http,
        from_resource: true,
    };
    for via in [FoundVia::Added, image_target] {
        let mut rig = Rig::new(0, |c| c.trap_guard.evidence_pages = 1);
        assert!(rig.via(&x(3), via) && rig.via(&x(4), via));
        assert!(rig.link(&x(5)), "{via:?} zählt nicht mit");
    }
    let meta = FoundVia::Redirect {
        kind: RedirectType::MetaRefresh,
        from_resource: false,
    };
    for via in [
        FoundVia::SitemapEntry,
        FoundVia::SitemapHreflang,
        FoundVia::Api,
        meta,
    ] {
        let mut rig = Rig::new(0, |c| c.trap_guard.evidence_pages = 0);
        assert!(!rig.via(&x(3), via), "{via:?}");
    }
    let mut rig = Rig::new(0, |c| {
        c.trap_guard.evidence_pages = 0;
        c.limits.pattern_exempt_sitemap_urls = true;
    });
    assert!(rig.via(&x(3), FoundVia::SitemapEntry));
    assert!(!rig.via(&x(4), FoundVia::SitemapHreflang));
    // Ressourcen und externe Prüfungen haben kein Muster, ein Rahmen ist ein Link.
    let (a, b, c) = (norm(&x(5)), norm(&x(6)), norm(&x(7)));
    let mut image = cand(&a, FoundVia::Link);
    image.resource = Some(ResourceKind::Images);
    image.purpose = Purpose::Resource;
    let mut check = cand(&b, FoundVia::Link);
    check.purpose = Purpose::External;
    let mut frame = cand(&c, FoundVia::Link);
    frame.purpose = Purpose::Resource;
    let ids = [rig.find(&image), rig.find(&check), rig.find(&frame)];
    let queued = ids.map(|id| rig.core.frontier.contains(id));
    assert_eq!(queued, [true, true, false]);
}

// spec: CRAWL-153, CRAWL-152
#[test]
fn guard_and_cap_share_one_order() {
    // Der Wächter prüft zuerst; was er abweist, belegt keinen Platz im Deckel.
    let mut rig = Rig::new(2, |c| c.trap_guard.evidence_pages = 1);
    let page = |n: usize| format!("http://site.test{}/{n}", "/x".repeat(3));
    assert!(rig.link(&page(1)) && !rig.link(&page(2)) && !rig.link(&page(3)));
    assert_eq!(rig.evidence(), [(TrapSignal::Repeat, "site.test/x/", 1)]);

    // Was der Deckel abweist, belegt keinen Platz im Wächter: Nach der Schwelle bleiben beide Plätze frei.
    let mut rig = Rig::new(2, |c| {
        c.trap_guard.param_sets = 2;
        c.trap_guard.param_extra_urls = 2;
    });
    let base = "http://site.test/suche";
    for n in 1..=5 {
        assert_eq!(rig.link(&format!("{base}?a={n}&x=1")), n <= 2, "{n}");
    }
    assert!(rig.link(&format!("{base}?b=1&x=1")));
    for n in 6..=9 {
        assert!(!rig.link(&format!("{base}?a={n}&x=1")));
    }
    assert!(rig.link(&format!("{base}?c=1&x=1")) && !rig.link(&format!("{base}?d=1&x=1")));
    let signals: Vec<_> = rig.evidence().iter().map(|e| (e.0, e.2)).collect();
    assert_eq!(signals.first(), Some(&(TrapSignal::Cap, 2)));
    assert_eq!(signals.last(), Some(&(TrapSignal::Params, 4)));

    // Findet sich eine am Deckel abgewiesene URL wieder, wenn der Wächter ihr Muster gesperrt hat, gilt sein Grund.
    rig.batch = WriteBatch::default();
    assert!(!rig.link(&format!("{base}?a=3&x=1")));
    assert_eq!(rig.batch.trap_rejections[0].signal, TrapSignal::Params);
    rig.batch = WriteBatch::default();
    assert!(!rig.link(&format!("{base}?a=3&x=1")));
    assert_eq!(
        rig.batch,
        WriteBatch::default(),
        "ein weiterer Fund schreibt nichts"
    );
}

// spec: CRAWL-153
#[test]
fn a_rejected_url_writes_once_and_the_evidence_keeps_five_examples() {
    let mut rig = Rig::new(0, |c| c.trap_guard.evidence_pages = 0);
    let x = |n: usize| format!("http://site.test{}", "/x".repeat(n));
    for n in 3..=12 {
        assert!(!rig.link(&x(n)));
    }
    assert_eq!(rig.batch.trap_evidence.len(), 1);
    assert_eq!(rig.batch.trap_evidence[0].examples, [3, 4, 5, 6, 7].map(x));
    assert_eq!(rig.batch.trap_rejections.len(), 10);
    rig.batch = WriteBatch::default();
    assert!(!rig.link(&x(3)));
    assert_eq!(rig.batch, WriteBatch::default());
    assert!(!rig.link(&x(13)));
    assert!(
        rig.batch.trap_evidence.is_empty(),
        "der Beleg ist unverändert"
    );
}

// spec: CRAWL-153
#[test]
fn the_order_of_the_finds_changes_which_urls_but_not_how_many() {
    let urls: Vec<String> = (0..200)
        .map(|n| format!("http://site.test/s?{}={n}&x=1", ["a", "b", "c", "d"][n % 4]))
        .chain((3..=20).map(|n| format!("http://site.test{}", "/x".repeat(n))))
        .collect();
    let run = |step: usize| {
        let mut rig = Rig::new(0, |c| {
            c.trap_guard.param_sets = 4;
            c.trap_guard.param_extra_urls = 0;
        });
        // `step` ist teilerfremd zu 218: jede Reihenfolge enthält jede URL genau einmal.
        let order = (0..urls.len()).map(|i| (i * step) % urls.len());
        let admitted: Vec<&String> = order
            .map(|i| &urls[i])
            .filter(|u| rig.link(u.as_str()))
            .collect();
        let deep = admitted.iter().filter(|u| u.contains("/x/x")).count();
        let patterns: std::collections::BTreeSet<_> =
            rig.evidence().iter().map(|e| e.1.to_string()).collect();
        (deep, patterns)
    };
    let expected = run(1);
    assert_eq!(expected.0, 3);
    for step in [3, 5, 27, 217] {
        assert_eq!(run(step), expected, "{step}");
    }
}

// spec: CRAWL-153
#[test]
fn without_a_braking_signal_there_is_no_guard() {
    for signals in [vec![], vec![TrapGuardSignal::Level]] {
        let rig = Rig::new(0, |c| c.trap_guard.signals = signals);
        assert!(rig.core.pattern_guard.is_none());
    }
    let mut rig = Rig::new(0, |c| c.trap_guard.enabled = false);
    assert!(rig.core.pattern_guard.is_none());
    for n in 3..=40 {
        assert!(rig.link(&format!("http://site.test{}?p{n}=1", "/x".repeat(n))));
    }
    assert!(rig.batch.trap_evidence.is_empty() && rig.batch.url_flags.is_empty());
    // Ein ausgeschaltetes Signal wirkt nicht, die übrigen schon.
    let mut rig = Rig::new(0, |c| {
        c.trap_guard.signals = vec![TrapGuardSignal::Depth];
        c.trap_guard.evidence_pages = 0;
    });
    assert!(
        rig.link("http://site.test/x/x/x") && !rig.link("http://site.test/1/2/3/4/5/6/7/8/9/a/b")
    );
}

// spec: CRAWL-153, CRAWL-124
#[test]
fn memory_grows_with_patterns_not_with_urls() {
    let mut rig = Rig::new(0, |_| {});
    for n in 0..20_000 {
        rig.fetch(&format!("http://site.test/p/{n}"), n + 1);
        rig.link(&format!("http://site.test/suche?a={n}&b=1"));
    }
    let bytes = rig.core.memory().pattern_bytes;
    // 128 Hashes, einige Tabellen und ein Bit je URL (die Wortliste wächst auf das Doppelte).
    assert!(bytes < 16_384, "{bytes} Byte");
}

/// Sammelt die Meldungen eines Aufrufs.
#[derive(Default)]
struct Lines(std::sync::Mutex<Vec<String>>);

struct Subscriber(Arc<Lines>);

impl tracing::Subscriber for Subscriber {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, field: &tracing::field::Field, v: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{v:?}");
                }
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        self.0 .0.lock().unwrap().push(message.0);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

// spec: CRAWL-153
#[test]
fn the_start_names_what_the_guard_cannot_do() {
    let hints = |change: &dyn Fn(&mut CrawlConfig)| {
        let mut cfg = CrawlConfig::default();
        cfg.trap_guard.enabled = true;
        change(&mut cfg);
        let lines = Arc::new(Lines::default());
        tracing::subscriber::with_default(Subscriber(lines.clone()), || log_hints(&cfg));
        let lines = lines.0.lock().unwrap();
        (
            lines.iter().any(|l| l.contains("max_urls_per_pattern")),
            lines.iter().any(|l| l.contains("extraction.hash")),
        )
    };
    assert_eq!(hints(&|_| {}), (true, false));
    assert_eq!(
        hints(&|c| c.limits.max_urls_per_pattern = 50),
        (false, false)
    );
    assert_eq!(hints(&|c| c.extraction.hash = false), (true, true));
    assert_eq!(hints(&|c| c.trap_guard.enabled = false), (false, false));
}

/// Kosten der Aufnahme je URL und Speicher, mit und ohne Wächter.
// spec: CRAWL-153, CRAWL-124
#[test]
#[ignore = "Benchmark: Aufnahme von 1 Mio. URLs in wenigen und sehr vielen Mustern, mit und ohne Fallenwächter"]
fn admission_with_and_without_the_guard() {
    const URLS: u64 = 1_000_000;
    type Address = fn(u64) -> String;
    let shapes: [(&str, Address); 4] = [
        ("statisch", |i| {
            format!("https://site.test/artikel/titel-{i}")
        }),
        ("ein Muster", |i| format!("https://site.test/p/{i}")),
        ("je URL ein Muster", |i| {
            format!("https://site.test/artikel-{i}/1")
        }),
        ("je URL ein Pfadstamm mit Kombination", |i| {
            format!("https://site.test/artikel-{i}?farbe=rot&groesse=m")
        }),
    ];
    for (name, address) in shapes {
        let urls: Vec<NormUrl> = (0..URLS).map(|i| norm(&address(i))).collect();
        for (guard, cap) in [
            (false, 0),
            (true, 0),
            (false, 50),
            (true, 50),
            (false, 0),
            (true, 0),
        ] {
            let mut rig = Rig::new(cap, |c| c.trap_guard.enabled = guard);
            let started = std::time::Instant::now();
            for (i, n) in urls.iter().enumerate() {
                let id = rig.find(&cand(n, FoundVia::Link));
                if let Some(guard) = &mut rig.core.pattern_guard {
                    let hash = PageHash(i as u64 + 1, 1);
                    guard.page_fetched(id, &n.url, &n.encoded, hash, &mut rig.batch);
                }
                if i % 100 == 99 {
                    rig.batch = WriteBatch::default();
                }
            }
            let ns = started.elapsed().as_nanos() / u128::from(URLS);
            let m = rig.core.memory();
            println!(
                "{name}: Wächter {guard}, Deckel {cap:>2}: {ns:>5} ns je URL, {} Byte je URL im Wächter, Kern gesamt {} Byte je URL",
                m.pattern_bytes / URLS,
                m.total_bytes() / URLS
            );
        }
    }
}

// acceptance: independent
//! Unabhängige Abnahmetests: Body-Grenze für externe Prüfungen (01 CRAWL-156, `limits.external_body_kb`).
//!
//! Erwartungswerte aus CRAWL-156 (Klärung 6, Nachtrag 22.12.2026 Punkt 2) und CRAWL-075: Gelesen wird höchstens die
//! Grenze plus 64 KB Puffer. Ohne angekündigte Länge nennt `Größe` die gelesenen Bytes (CRAWL-075).

#[path = "acceptance_s5a_support/mod.rs"]
mod support;

use support::*;

const KB: usize = 1024;
/// Puffer aus dem Kriterium von CRAWL-075.
const BUFFER: i64 = 64 * 1024;
const LIMIT_64: &str = "limits.external_body_kb=64";

fn size(file: &std::path::Path, address: &str) -> i64 {
    let r = row(file, address);
    assert_eq!(r.code, Some(200), "{address}: {r:?}");
    r.size.unwrap_or_else(|| panic!("{address} ohne Größe"))
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answers_that_never_end_are_cut_at_the_limit_and_keep_their_status() {
    // Der Server zählt, was er bis zum Ende der Verbindung losgeworden ist. Er sendet 16 KB alle 50 ms; 1 MB lässt dem
    // Crawler auf einem ausgelasteten Rechner Zeit zum Schließen und liegt weit unter „Max. Seitengröße“ (50 MB).
    for (name, kind) in [
        ("chunked", Endless::Chunked),
        ("ohne Länge", Endless::UntilClose),
        ("schweigt nach 200 KB von 10 MB", Endless::Stalls),
        ("gzip ohne Ende", Endless::Gzip),
    ] {
        let big = EndlessServer::start(kind);
        let fx = serve(&[
            page(S, "/", &["http://gross.example/x", "/a"]),
            leaf(S, "/a"),
        ])
        .await;
        let env = Env::new();
        let args = crawl_args(
            "http://site.test/",
            &resolve(&fx.site),
            &[LIMIT_64],
            &[
                "--resolve",
                &format!("gross.example=127.0.0.1:{}", big.port),
            ],
        );
        let r = run(&env, args).await;
        assert_eq!(r.code, 0, "{name}: {}", r.dump());
        let file = only_file(&env);
        let got = row(&file, "http://gross.example/x");
        assert_eq!(got.code, Some(200), "{name}: {got:?}");
        let sent = big.sent_after_close();
        assert!(sent <= 1024 * 1024, "{name}: {sent} Byte gesendet");
        assert_external(&file, 1, 0);
        assert_unrestricted(&file);
        assert_eq!(requests(&fx.site, S), ["/", "/a"], "{name}");
    }
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_body_up_to_the_limit_is_read_completely_and_a_larger_one_is_cut() {
    let at = 64 * KB;
    let fx = serve(&[
        page(
            S,
            "/",
            &[
                "http://ext.test/unter",
                "http://ext.test/genau",
                "http://ext.test/drueber",
            ],
        ),
        leaf(E, "/unter").sized(at - 1).chunked(),
        leaf(E, "/genau").sized(at).chunked(),
        leaf(E, "/drueber").sized(10 * KB * KB).chunked(),
    ])
    .await;
    let d = crawl(&fx, &[LIMIT_64]).await;
    let at = at as i64;
    assert_eq!(size(&d.file, "http://ext.test/unter"), at - 1);
    assert_eq!(size(&d.file, "http://ext.test/genau"), at);
    let cut = size(&d.file, "http://ext.test/drueber");
    assert!((at..=at + BUFFER).contains(&cut), "{cut}");
    assert_external(&d.file, 3, 0);
    assert_eq!(key(&d.file, "pages_truncated"), 0);
    assert_unrestricted(&d.file);
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_compressed_answer_is_cut_by_its_decompressed_size() {
    // 10 MB Leerzeichen sind gepackt nur rund 10 KB: Eine Grenze auf den übertragenen Bytes griffe nicht.
    for encoding in ["gzip", "br", "deflate"] {
        let fx = serve(&[
            page(S, "/", &["http://ext.test/bombe"]),
            leaf(E, "/bombe")
                .sized(10 * KB * KB)
                .chunked()
                .encoded(encoding),
        ])
        .await;
        let d = crawl(&fx, &[LIMIT_64]).await;
        let cut = size(&d.file, "http://ext.test/bombe");
        assert!(cut <= (64 * KB) as i64 + BUFFER, "{encoding}: {cut}");
        assert_unrestricted(&d.file);
    }
}

// spec: CRAWL-156
// spec: CRAWL-075
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_smaller_of_both_limits_applies_and_zero_means_max_page_size() {
    let big = 600 * KB;
    for (external, page_kb, low, high) in [
        (256, 64, 64, 128),    // „Max. Seitengröße“ ist kleiner
        (64, 256, 64, 128),    // die externe Grenze ist kleiner
        (0, 256, 256, 320),    // 0 = wie „Max. Seitengröße“
        (0, 51_200, 600, 600), // Standard: vollständig
        (64, 0, 64, 128),      // „Max. Seitengröße“ unbegrenzt
    ] {
        let fx = serve(&[
            page(S, "/", &["http://ext.test/x"]),
            leaf(E, "/x").sized(big).chunked(),
        ])
        .await;
        let sets = [
            format!("limits.external_body_kb={external}"),
            format!("limits.max_page_kb={page_kb}"),
        ];
        let d = crawl(&fx, &[&sets[0], &sets[1]]).await;
        let got = size(&d.file, "http://ext.test/x");
        assert!(
            (low * 1024..=high * 1024).contains(&got),
            "extern {external} KB, Seite {page_kb} KB: {got}"
        );
    }
}

// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn internal_pages_and_resources_are_read_beyond_the_external_limit() {
    // Der einzige Link auf `/hinten` steht hinter 300 KB; auch das interne Bild ist größer als die Grenze.
    let filler = " ".repeat(300 * KB);
    let mut bild = text(S, "/bild.png", 200, "x").sized(300 * KB).chunked();
    bild.content_type = Some("image/png".into());
    let fx = serve(&[
        html(
            S,
            "/",
            &format!("{}{filler}{}", img("/bild.png"), a("/hinten")),
        ),
        leaf(S, "/hinten"),
        bild,
    ])
    .await;
    let d = crawl(&fx, &["limits.external_body_kb=1"]).await;
    assert_eq!(fx.site.count(S, "/hinten"), 1);
    assert!(size(&d.file, "http://site.test/") > (300 * KB) as i64);
    assert_eq!(
        size(&d.file, "http://site.test/bild.png"),
        (300 * KB) as i64
    );
    assert_eq!(key(&d.file, "pages_truncated"), 0);
    assert_unrestricted(&d.file);
}

// spec: CRAWL-156
// spec: CRAWL-154
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cut_answers_of_checks_on_the_own_host_do_not_count_as_truncated_pages() {
    let fx = serve(&[
        page(S, "/blog/", &["/shop/", "/blog/gross"]),
        leaf(S, "/shop/").sized(600 * KB).chunked(),
        leaf(S, "/blog/gross").sized(600 * KB).chunked(),
    ])
    .await;
    // Nur die externe Grenze greift.
    let d = crawl_from(&fx, FOLDER_START, &[FOLDER_SET, LIMIT_64]).await;
    let cut = size(&d.file, "http://site.test/shop/");
    assert!(cut <= (64 * KB) as i64 + BUFFER, "{cut}");
    assert_eq!(
        size(&d.file, "http://site.test/blog/gross"),
        (600 * KB) as i64
    );
    assert_eq!(key(&d.file, "pages_truncated"), 0);
    assert_unrestricted(&d.file);

    // „Max. Seitengröße“ schneidet beide ab, als Seite zählt nur `/blog/gross`.
    let d = crawl_from(&fx, FOLDER_START, &[FOLDER_SET, "limits.max_page_kb=64"]).await;
    assert_eq!(key(&d.file, "pages_truncated"), 1);
    assert_eq!(key(&d.file, "restricted"), 1);
}

// spec: CRAWL-156
// spec: CRAWL-030
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_pages_evaluated_for_always_follow_are_read_up_to_max_page_size() {
    // Klärung 6. Canonical-Kette der Website: `/c` → `ext.test/p1` → `ext.test/p2` (CRAWL-030, „Externe Ziele werden
    // ebenfalls bis zum Ende verfolgt“). Vorprobe mit kurzer Seite; dann steht der Canonical der externen Seite hinter
    // 100 KB und ist nur mit „Max. Seitengröße“ lesbar.
    let with_canonical = |mut r: Route, to: &str, filler: usize| {
        r.body = Some(format!(
            "<!doctype html><html><head><title>t</title><!--{}-->\
             <link rel=\"canonical\" href=\"{to}\"></head><body>x</body></html>",
            "x".repeat(filler)
        ));
        r
    };
    for filler in [0, 100 * KB] {
        let fx = serve(&[
            page(S, "/", &["/c"]),
            with_canonical(leaf(S, "/c"), "http://ext.test/p1", 0),
            with_canonical(leaf(E, "/p1"), "http://ext.test/p2", filler),
            leaf(E, "/p2"),
        ])
        .await;
        let d = crawl(&fx, &[LIMIT_64, "advanced.always_follow_canonicals=true"]).await;
        assert_eq!(
            foreign_requests(&fx.site),
            ["ext.test/p1", "ext.test/p2"],
            "{filler} Byte vor dem Canonical"
        );
        assert_external(&d.file, 2, 0);
    }
}

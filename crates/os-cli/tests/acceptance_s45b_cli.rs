// acceptance: independent
//! Unabhängige Abnahmetests zu Fallenwächter (01 CRAWL-153) und Ressourcengrenzen (01 CRAWL-157) von außen: Binary
//! `openspider` gegen die Testsite, gezählt am Request-Log, dazu Log-Hinweise, Exit-Codes, Statustext im Export,
//! Unterbrechen, Absturz und ein echter Browser.

#[path = "acceptance_s5a_support/mod.rs"]
mod support;

use std::collections::BTreeSet;
use std::path::Path;

use support::*;

const GUARD: &str = "trap_guard.enabled=true";

fn range(prefix: &str, r: std::ops::RangeInclusive<u32>) -> Vec<String> {
    r.map(|i| format!("{prefix}{i}")).collect()
}

fn words(host: &str, path: &str, text: &str, links: &[String]) -> Route {
    let inner: String = links.iter().map(|l| a(l)).collect();
    html(
        host,
        path,
        &format!("<p>{text} und noch genug weitere Wörter für einen ganz gewöhnlichen kurzen Absatz</p>{inner}"),
    )
}

fn evidence(path: &Path) -> Vec<(String, String, i64, i64)> {
    let file = open(path);
    let mut stmt = file
        .conn()
        .prepare("SELECT signal, pattern, admitted, rejected FROM q_trap_evidence ORDER BY pattern, signal")
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn ev(signal: &str, pattern: &str, admitted: i64, rejected: i64) -> (String, String, i64, i64) {
    (signal.into(), pattern.into(), admitted, rejected)
}

/// Zeilen aller Logdateien, die alle `needles` enthalten.
fn logged(env: &Env, needles: &[&str]) -> Vec<String> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(env.home.path().join("logs")).unwrap() {
        let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
        v.extend(
            text.lines()
                .filter(|l| needles.iter().all(|n| l.contains(n)))
                .map(str::to_owned),
        );
    }
    v
}

/// `/` → 5 gewöhnliche Seiten, Kette `/x/` … (15 Glieder), Kette `/v/a` … mit je fünf gleichen Seiten `/gleich/<n>` (60).
/// Jede Seite antwortet nach `delay_ms`. Bei Abbruch entscheidet die Datei, was aufgenommen war.
fn traps(delay_ms: u64) -> Vec<Route> {
    let mut r = Vec::new();
    let mut first: Vec<String> = (b'a'..b'f')
        .map(|c| format!("/info/{}", char::from(c)))
        .collect();
    for p in &first {
        r.push(words(S, p, p, &[]));
    }
    first.extend(["/x/".into(), "/v/a".into()]);
    r.push(words(S, "/", "Start", &first));
    for n in 1..=15 {
        let p = format!("/{}", "x/".repeat(n));
        r.push(words(S, &p, &p, &[format!("/{}", "x/".repeat(n + 1))]));
    }
    for i in 0..12u32 {
        let name = |i: u32| format!("/v/{}", char::from(b'a' + i as u8));
        let mut l = range("/gleich/", i * 5 + 1..=i * 5 + 5);
        if i < 11 {
            l.push(name(i + 1));
        }
        r.push(words(S, &name(i), &name(i), &l));
    }
    for p in range("/gleich/", 1..=60) {
        let mut same = words(S, &p, "Immer dieselbe Seite", &[]);
        same.body = Some(same.body.unwrap().replace(&p, "gleich"));
        r.push(same);
    }
    r.into_iter().map(|x| x.delayed(delay_ms)).collect()
}

/// Ohne Pause, ein Thread: Kette `/x/`: zwei ohne Signal, drei mit; `/gleich/`: nach 20 gleichen Seiten gesperrt.
fn assert_traps(fx: &Fixture, file: &Path) {
    let got: BTreeSet<String> = requests(&fx.site, S).into_iter().collect();
    let of = |p: &str| got.iter().filter(|x| x.starts_with(p)).count();
    assert_eq!(
        (of("/info/"), of("/v/"), of("/x/"), of("/gleich/")),
        (5, 12, 5, 20)
    );
    assert_eq!(
        evidence(file),
        [
            ev("content", "site.test/gleich/{n}", 20, 40),
            ev("repeat", "site.test/x/", 3, 1),
        ]
    );
    assert_eq!(key(file, "discarded_trap_guard"), 41);
    assert_eq!(key(file, "trap_patterns"), 2);
    assert_eq!(key(file, "restricted"), 1);
}

// ---------------------------------------------------------------------------------------------------------
// Fallenwächter
// ---------------------------------------------------------------------------------------------------------

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn traps_are_braked_over_http_with_one_warning_each() {
    let fx = serve(&traps(0)).await;
    let env = Env::new();
    let args = crawl_args(
        "http://site.test/",
        &resolve(&fx.site),
        &[GUARD],
        &["--log-format", "json"],
    );
    let r = run(&env, args).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let file = only_file(&env);
    assert_traps(&fx, &file);
    for p in ["site.test/x/", "site.test/gleich/{n}"] {
        let l: Vec<String> = logged(&env, &[p])
            .into_iter()
            .filter(|l| l.to_ascii_uppercase().contains("\"WARN\""))
            .collect();
        assert_eq!(l.len(), 1, "je Beleg eine Zeile auf Stufe warn: {l:#?}");
    }
    // Bei ausgeschaltetem Deckel steht beim Start ein Hinweis; er nennt den Schlüssel, der hilft.
    assert!(
        !logged(&env, &["max_urls_per_pattern"]).is_empty(),
        "Hinweis fehlt"
    );
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_guard_alone_does_not_stop_a_calendar_and_says_so() {
    // Kalender mit 200 Monaten im Pfad `/kalender/<n>`; der Crawl endet nur über `--max-urls`.
    let mut routes = vec![page(S, "/", &["/kalender/1"])];
    for n in 1..=200 {
        let p = format!("/kalender/{n}");
        routes.push(words(S, &p, &p, &[format!("/kalender/{}", n + 1)]));
    }
    let hint = "limits.max_urls_per_pattern = 0";
    for (sets, extra, requests_wanted, hinted) in [
        (vec![GUARD], vec!["--max-urls", "80"], 80, true),
        (
            vec![GUARD, "limits.max_urls_per_pattern=50"],
            vec![],
            51,
            false,
        ),
        (
            vec!["limits.max_urls_per_pattern=0"],
            vec!["--max-urls", "80"],
            80,
            false,
        ),
    ] {
        let fx = serve(&routes).await;
        let env = Env::new();
        let r = run(
            &env,
            crawl_args("http://site.test/", &resolve(&fx.site), &sets, &extra),
        )
        .await;
        assert_eq!(r.code, 0, "{}", r.dump());
        assert_eq!(requests(&fx.site, S).len(), requests_wanted, "{sets:?}");
        let warned = logged(&env, &["Fallenwächter", hint]);
        assert_eq!(!warned.is_empty(), hinted, "{sets:?}: {warned:#?}");
        let end = manifest(&only_file(&env))["end_reason"].clone();
        assert_eq!(
            end.as_deref(),
            Some(if hinted || extra.len() == 2 {
                "limit_reached"
            } else {
                "queue_empty"
            })
        );
    }
}

// spec: CRAWL-153
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_the_hash_a_hint_says_that_content_has_no_effect() {
    for (hash, want) in [
        ("extraction.hash=false", true),
        ("extraction.hash=true", false),
    ] {
        let fx = serve(&traps(0)).await;
        let env = Env::new();
        let r = run(
            &env,
            crawl_args("http://site.test/", &resolve(&fx.site), &[GUARD, hash], &[]),
        )
        .await;
        assert_eq!(r.code, 0, "{}", r.dump());
        assert_eq!(
            !logged(&env, &["extraction.hash"]).is_empty(),
            want,
            "{hash}"
        );
        let n = requests(&fx.site, S)
            .iter()
            .filter(|p| p.starts_with("/gleich/"))
            .count();
        assert_eq!(n, if want { 60 } else { 20 });
    }
}

// spec: CRAWL-153
// spec: CRAWL-157
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn default_values_leave_the_request_log_as_it_was() {
    let mut routes = traps(0);
    routes.push(html(
        S,
        "/bilder",
        &(1..=10)
            .map(|i| img(&format!("/b/{i}.png")))
            .collect::<String>(),
    ));
    routes[5] = words(
        S,
        "/",
        "Start",
        &[
            "/info/a".into(),
            "/x/".into(),
            "/v/a".into(),
            "/bilder".into(),
        ],
    );
    let mut logs = Vec::new();
    for sets in [
        vec![],
        vec![
            "trap_guard.enabled=false",
            "trap_guard.evidence_pages=0",
            "trap_guard.param_sets=2",
            "trap_guard.content_min_pages=2",
            "limits.max_image_urls=0",
            "limits.max_css_urls=0",
            "limits.max_javascript_urls=0",
            "limits.max_media_urls=0",
        ],
    ] {
        let fx = serve(&routes).await;
        let d = crawl(&fx, &sets).await;
        assert!(evidence(&d.file).is_empty());
        for k in [
            "skipped_images",
            "skipped_css",
            "skipped_javascript",
            "skipped_media",
            "discarded_trap_guard",
        ] {
            assert_eq!(key(&d.file, k), 0, "{k}");
        }
        logs.push(standard_golden(&fx.site, &d.file));
    }
    assert!(logs[0].matches("/gleich/").count() >= 60, "Voraussetzung");
    assert_eq!(logs[0], logs[1]);
}

// spec: CRAWL-153
// spec: CRAWL-157
// spec: OUT-186
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn values_out_of_range_exit_with_2_before_the_crawl() {
    let fx = serve(&[page::<&str>(S, "/", &[])]).await;
    let resolve = resolve(&fx.site);
    // (Schlüssel, kleinster, größter erlaubter Wert)
    for (name, min, max) in [
        ("trap_guard.evidence_pages", 0i64, Some(1_000i64)),
        ("trap_guard.max_path_segments", 2, Some(100)),
        ("trap_guard.param_sets", 2, Some(1_000)),
        ("trap_guard.param_extra_urls", 0, Some(100_000)),
        ("trap_guard.content_min_pages", 2, Some(100_000)),
        ("trap_guard.content_share", 1, Some(100)),
        ("trap_guard.level_min_urls", 1, None),
        ("trap_guard.level_share", 1, Some(100)),
        ("limits.max_image_urls", 0, None),
        ("limits.max_css_urls", 0, None),
        ("limits.max_javascript_urls", 0, None),
        ("limits.max_media_urls", 0, None),
    ] {
        let mut bad = vec![format!("{name}={}", min - 1), format!("{name}=viel")];
        bad.extend(max.map(|m| format!("{name}={}", m + 1)));
        for b in bad {
            refused(&resolve, &b, name).await;
        }
    }
    for b in [
        "trap_guard.level_factor=1",
        "trap_guard.level_factor=0.5",
        "trap_guard.level_factor=-3",
    ] {
        refused(&resolve, b, "level_factor").await;
    }
    refused(&resolve, "trap_guard.signals=kalender", "signals").await;
    refused(&resolve, "trap_guard.signals=cap", "signals").await;
    refused(&resolve, "trap_guard.enabled=vielleicht", "enabled").await;
    assert_eq!(fx.site.requests().len(), 0, "Anfragen trotz Exit 2");

    // Alle kleinsten und alle größten Werte zugleich.
    for sets in [
        [
            "trap_guard.evidence_pages=0",
            "trap_guard.max_path_segments=2",
            "trap_guard.param_sets=2",
            "trap_guard.param_extra_urls=0",
            "trap_guard.content_min_pages=2",
            "trap_guard.content_share=1",
            "trap_guard.level_factor=1.01",
            "trap_guard.level_min_urls=1",
            "trap_guard.level_share=1",
        ],
        [
            "trap_guard.evidence_pages=1000",
            "trap_guard.max_path_segments=100",
            "trap_guard.param_sets=1000",
            "trap_guard.param_extra_urls=100000",
            "trap_guard.content_min_pages=100000",
            "trap_guard.content_share=100",
            "trap_guard.level_factor=50",
            "trap_guard.level_min_urls=100000",
            "trap_guard.level_share=100",
        ],
    ] {
        crawl(&fx, &sets).await;
    }
    crawl(&fx, &["trap_guard.signals=repeat"]).await;
}

async fn refused(resolve: &str, set: &str, named: &str) {
    let env = Env::new();
    let r = run(&env, crawl_args("http://site.test/", resolve, &[set], &[])).await;
    assert_eq!(r.code, 2, "{set}: {}", r.dump());
    assert!(
        r.stderr.contains(named),
        "{set}: Meldung nennt den Schlüssel nicht: {}",
        r.dump()
    );
    assert!(env.crawl_files().is_empty(), "{set}: Crawl-Datei angelegt");
}

// spec: CRAWL-153
// spec: CRAWL-126
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ctrl_c_in_the_middle_of_the_traps_changes_nothing() {
    let fx = serve(&traps(40)).await;
    for at in ["/x/x/x/x/", "/gleich/12", "/gleich/20"] {
        fx.site.reset_request_log();
        let env = Env::new();
        let args = crawl_args("http://site.test/", &resolve(&fx.site), &[GUARD], &[]);
        pause_at(&env, &fx, args, S, at).await;
        let file = only_file(&env);
        assert!(
            !requests(&fx.site, S).contains(&"/v/l".to_owned()),
            "Voraussetzung"
        );
        let r = run(&env, resume_args(&file, &resolve(&fx.site), &[])).await;
        assert_eq!(r.code, 0, "{}", r.dump());
        let log = requests(&fx.site, S);
        assert_eq!(
            log.iter().collect::<BTreeSet<_>>().len(),
            log.len(),
            "doppelte Anfragen"
        );
        assert_traps(&fx, &file);
    }
}

/// Liegt mindestens diese Zahl abgerufener Adressen mit diesem Anfang in der Datei?
fn stored_pages(path: &Path, like: &str) -> i64 {
    os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly)
        .ok()
        .and_then(|f| {
            f.conn()
                .query_row(
                    &format!(
                        "SELECT count(*) FROM urls WHERE state = 'done' AND address LIKE '{like}'"
                    ),
                    [],
                    |r| r.get(0),
                )
                .ok()
        })
        .unwrap_or(0)
}

// spec: CRAWL-153
// spec: CRAWL-125
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_after_the_lock_keeps_lock_counts_and_evidence() {
    // Abbruch, sobald 20 gleiche Seiten gespeichert sind; danach fehlen noch vier Verteiler mit 20 Adressen. Seiten der
    // letzten Sekunden dürfen erneut abgerufen werden (CRAWL-125), neue Adressen der Fallen nicht.
    let fx = serve(&traps(150)).await;
    let env = Env::new();
    let args = crawl_args("http://site.test/", &resolve(&fx.site), &[GUARD], &[]);
    kill_at(&env, &fx, args, S, "/gleich/20", |p| {
        stored_pages(p, "%/gleich/%") >= 20
    })
    .await;
    assert!(
        !requests(&fx.site, S).contains(&"/v/l".to_owned()),
        "Voraussetzung"
    );
    let file = only_file(&env);
    let r = run(&env, resume_args(&file, &resolve(&fx.site), &[])).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_traps(&fx, &file);
}

// ---------------------------------------------------------------------------------------------------------
// Ressourcengrenzen
// ---------------------------------------------------------------------------------------------------------

/// `n` Seiten als Kette, je zehn eigene Bilder, eine CSS- und eine Skriptdatei.
fn gallery(n: u32, delay_ms: u64) -> Vec<Route> {
    let mut r = Vec::new();
    let at = |i: u32| {
        if i == 0 {
            "/".to_owned()
        } else {
            format!("/s/{i}")
        }
    };
    let asset = |path: String, kind: &str| {
        let mut a = text(S, &path, 200, "x").delayed(delay_ms);
        a.content_type = Some(kind.into());
        a
    };
    for i in 0..n {
        let mut inner: String = (0..10)
            .map(|k| img(&format!("/b/{}.png", i * 10 + k)))
            .collect();
        inner.push_str(&format!("<script src=\"/j/{i}.js\"></script>"));
        if i + 1 < n {
            inner.push_str(&a(&at(i + 1)));
        }
        let mut page = html(S, &at(i), &inner);
        page.body = page.body.map(|b| {
            b.replace(
                "</head>",
                &format!("<link rel=\"stylesheet\" href=\"/c/{i}.css\"></head>"),
            )
        });
        r.push(page.delayed(delay_ms));
        r.extend((0..10).map(|k| asset(format!("/b/{}.png", i * 10 + k), "image/png")));
        r.push(asset(format!("/c/{i}.css"), "text/css"));
        r.push(asset(format!("/j/{i}.js"), "application/javascript"));
    }
    r
}

fn count(fx: &Fixture, prefix: &str) -> usize {
    requests(&fx.site, S)
        .into_iter()
        .filter(|p| p.starts_with(prefix))
        .collect::<BTreeSet<_>>()
        .len()
}

// spec: CRAWL-157
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hundred_of_five_hundred_images_are_requested() {
    let routes = gallery(50, 0);
    for threads in ["speed.threads=1", "speed.threads=10"] {
        let fx = serve(&routes).await;
        let d = crawl(&fx, &[threads, "limits.max_image_urls=100"]).await;
        let images = requests(&fx.site, S)
            .iter()
            .filter(|p| p.starts_with("/b/"))
            .count();
        assert_eq!(images, 100, "{threads}");
        assert_eq!(key(&d.file, "skipped_images"), 400, "{threads}");
        assert_eq!(
            (count(&fx, "/s/"), count(&fx, "/c/"), count(&fx, "/j/")),
            (49, 50, 50)
        );
        assert_unrestricted(&d.file);
    }
}

// spec: CRAWL-157
// spec: CRAWL-156
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn skipped_resources_have_their_own_status_text_in_both_languages() {
    // Klärung 13: eigener Statustext, ohne Statuscode. Verglichen mit dem Text für ein erschöpftes Budget.
    let inner = [
        img("/1.png"),
        img("/2.png"),
        a("http://ext.test/1"),
        a("http://ext.test/2"),
    ]
    .concat();
    let fx = serve(&[html(S, "/", &inner), leaf(E, "/1"), leaf(E, "/2")]).await;
    let mut texts = BTreeSet::new();
    let mut bad = Vec::new();
    for language in [os_model::UiLanguage::En, os_model::UiLanguage::De] {
        let env = Env::new();
        let mut settings = os_model::settings::AppSettings::default();
        settings.general.language = language;
        settings.ai_app.preview_enabled = false;
        settings.save(env.home.path()).unwrap();
        let args = crawl_args(
            "http://site.test/",
            &resolve(&fx.site),
            &["limits.max_image_urls=1", "limits.max_external_urls=1"],
            &[],
        );
        let r = run(&env, args).await;
        assert_eq!(r.code, 0, "{}", r.dump());
        let file = only_file(&env);
        let r = row(&file, "http://site.test/2.png");
        assert!(r.internal && !r.crawled && r.code.is_none(), "{r:?}");
        // (Tab, Adresse, muss dort stehen): „Internal“ führt die Datei; andere Tabs mit Spalte „Status“ dürfen sie weglassen,
        // aber nicht ohne Statustext zeigen (Klärung 13; CRAWL-156, Nachtrag 7: in allen Tabs gleich).
        for (tab, address, must) in [
            ("Internal", "site.test/2.png", true),
            ("Response Codes", "site.test/2.png", false),
            ("URL", "site.test/2.png", false),
            ("External", "ext.test/2", true),
            ("Response Codes", "ext.test/2", false),
        ] {
            let out = tempfile::tempdir().unwrap();
            let args = strings(&[
                "--load-crawl",
                &file.to_string_lossy(),
                "--export-tabs",
                &format!("{tab}:All"),
                "--output-folder",
                &out.path().to_string_lossy(),
                "--overwrite",
            ]);
            let r = run(&env, args).await;
            assert_eq!(r.code, 0, "{}", r.dump());
            let csv: Vec<_> = std::fs::read_dir(out.path())
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            assert_eq!(csv.len(), 1, "{tab}: {csv:?}");
            let text = std::fs::read_to_string(&csv[0]).unwrap();
            let Some(line) = text.lines().find(|l| l.contains(address)) else {
                if must {
                    bad.push(format!("{tab}: Zeile {address} fehlt"));
                }
                continue;
            };
            let status = line
                .split(',')
                .map(|c| c.trim_matches('"'))
                .find(|c| c.starts_with("Not "));
            match status {
                Some(t) if address.starts_with("ext") => {
                    if t != "Not Checked (Budget)" {
                        bad.push(format!("{tab}: {t}"));
                    }
                }
                Some(t) => {
                    texts.insert(t.to_owned());
                }
                None => bad.push(format!(
                    "{language:?}, {tab}: {address} ohne Statustext: {line}"
                )),
            }
        }
    }
    assert_eq!(
        texts.len(),
        1,
        "in allen Tabs und Sprachen gleich: {texts:?}"
    );
    let text = texts.first().unwrap();
    assert!(
        text != "Not Checked" && text != "Not Checked (Budget)",
        "eigener Text: {text}"
    );
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// spec: CRAWL-157
// spec: CRAWL-125
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_crash_does_not_reset_the_resource_limits() {
    // 12 Seiten, 120 Bilder. Grenze 25 ist beim Abbruch erschöpft, die Skriptgrenze 6 noch nicht.
    let fx = serve(&gallery(12, 60)).await;
    let env = Env::new();
    let sets = ["limits.max_image_urls=25", "limits.max_javascript_urls=6"];
    let args = crawl_args("http://site.test/", &resolve(&fx.site), &sets, &[]);
    kill_at(&env, &fx, args, S, "/s/3", |p| {
        stored_pages(p, "%/b/%") >= 25
    })
    .await;
    assert!(count(&fx, "/s/") < 11, "Voraussetzung: vor dem Ende");
    let file = only_file(&env);
    let r = run(&env, resume_args(&file, &resolve(&fx.site), &[])).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    assert_eq!(
        (count(&fx, "/b/"), count(&fx, "/j/")),
        (25, 6),
        "verschiedene Adressen"
    );
    assert_eq!((count(&fx, "/s/"), count(&fx, "/c/")), (11, 12));
    assert_eq!(
        (
            key(&file, "skipped_images"),
            key(&file, "skipped_javascript")
        ),
        (95, 6)
    );
    assert_unrestricted(&file);
}

// ---------------------------------------------------------------------------------------------------------
// Echter Browser
// ---------------------------------------------------------------------------------------------------------

/// Wie `support::crawl`, aber mit der Umgebung des Testlaufs: `OPENSPIDER_CHROMIUM` nennt dort den Browser, `support::run`
/// entfernt die Variable.
async fn crawl_in_browser(fx: &Fixture, sets: &[&str]) -> Done {
    let env = Env::new();
    let args = crawl_args("http://site.test/", &resolve(&fx.site), sets, &[]);
    let r = env.run_async(args).await;
    assert_eq!(r.code, 0, "{}", r.dump());
    let file = only_file(&env);
    Done { env, file }
}

// spec: CRAWL-153
// spec: CRAWL-157
// spec: CRAWL-041
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn requires_chromium_an_app_keeps_its_products_and_the_browser_its_scripts() {
    os_render::provision::resolve(None)
        .expect("requires_chromium: install Chrome or set OPENSPIDER_CHROMIUM");
    // Alle Produktseiten haben denselben Quelltext; `/app.js` baut Text und Links aus der Adresse. Zwölf Produkte in zwei
    // Gruppen, Mindestzahl 5: Ohne die Regel „Text nach dem Rendern“ fehlte die zweite Gruppe.
    let shell = |path: &str| {
        let mut r = html(S, path, "");
        r.body = Some(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>App</title>\
             <script src=\"/lib.js\"></script></head><body><div id=\"app\"></div>\
             <script src=\"/app.js\"></script></body></html>"
                .into(),
        );
        r
    };
    let script = |path: &str, body: &str| {
        let mut r = text(S, path, 200, body);
        r.content_type = Some("application/javascript".into());
        r
    };
    let mut routes = vec![
        shell("/"),
        shell("/mehr"),
        script("/lib.js", "window.bereit = true;"),
        script(
            "/app.js",
            "var p = location.pathname, e = document.getElementById('app');\
             var h = '<h1>Inhalt ' + p + '</h1><p>Eigener Text zu ' + p + ' mit genug Wörtern für einen Absatz dieser App</p>';\
             var from = p === '/' ? 1 : p === '/mehr' ? 7 : 0;\
             for (var i = from; from && i < from + 6; i++) h += '<a href=\"/produkt/' + i + '\">Produkt</a>';\
             if (p === '/') h += '<a href=\"/mehr\">mehr</a>';\
             e.innerHTML = h;",
        ),
    ];
    routes.extend(range("/produkt/", 1..=12).iter().map(|p| shell(p)));
    let fx = serve(&routes).await;
    let render = [
        "rendering.mode=javascript",
        "rendering.ajax_timeout_s=0.5",
        GUARD,
        "trap_guard.content_min_pages=5",
    ];
    let scripts = |file: &Path| -> BTreeSet<String> {
        rows(file)
            .into_keys()
            .filter(|k| k.ends_with(".js"))
            .collect()
    };
    let open = crawl_in_browser(&fx, &render).await;
    assert_eq!(count(&fx, "/produkt/"), 12);
    assert!(
        evidence(&open.file).is_empty(),
        "{:?}",
        evidence(&open.file)
    );

    let mut limited = render.to_vec();
    limited.push("limits.max_javascript_urls=1");
    let c = crawl_in_browser(&fx, &limited).await;
    assert!(evidence(&c.file).is_empty());
    let products = rows(&c.file)
        .into_iter()
        .filter(|(k, r)| k.contains("/produkt/") && r.crawled)
        .count();
    assert_eq!(products, 12, "die App läuft trotz der Grenze");
    assert_eq!(scripts(&c.file), scripts(&open.file));
}

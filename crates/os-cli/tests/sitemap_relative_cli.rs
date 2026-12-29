//! CRAWL-148 auf der Kommandozeile: verworfene Sitemap-Angaben stehen als Warnung auf stderr (Fixture `out-list-order`).

mod common;

use common::{resolve, site, Env};

// spec: CRAWL-148
// spec: OUT-204
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn list_mode_warns_on_stderr_and_keeps_the_exit_code() {
    let site = site("out-list-order").await;
    let env = Env::new();
    let list = env.out().join("liste.txt");
    std::fs::create_dir_all(env.out()).unwrap();
    std::fs::write(&list, "http://site.test/p1.html\n").unwrap();
    let args = [
        "--crawl-list",
        &list.to_string_lossy(),
        "--resolve",
        &resolve(&site),
        "--set",
        "sitemaps.urls=['/sitemap.xml', 'ftp://site.test/x.xml']",
    ]
    .map(str::to_string)
    .to_vec();
    let run = env.run_async(args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    for expected in [
        "Warnung: relative Sitemap-Angabe ohne Start-URL: /sitemap.xml",
        "Warnung: ungültige Sitemap-Angabe: ftp://site.test/x.xml",
    ] {
        assert_eq!(
            run.stderr.lines().filter(|l| *l == expected).count(),
            1,
            "{expected}\n{}",
            run.dump()
        );
    }
}

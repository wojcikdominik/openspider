//! Unabhängige Abnahme INTEG-085 (Kommandozeile): Regeln „Nicht verfolgen“ aus dem Profil (`--config`), Exporte und Bericht, Ablehnung
//! ungültiger Regeln mit Meldung und ohne gestarteten Crawl.
// acceptance: independent

mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;

use common::{column, read_csv, resolve, site, Env, Run};
use os_testsite::TestSite;

const SHOP: &str = "acceptance-link-positions/shop";
const START: &str = "http://shop.test/";

const RULES: &str = r#"
[[link_positions.exclude]]
name = "Kein Footer"
positions = ["Footer"]
allow_url = '.*/land/at'

[[link_positions.exclude]]
name = "Mega"
path_contains = ["div[@id='mega-menu']"]
"#;

async fn crawl(env: &Env, site: &TestSite, rules: &str, out: &str, extra: &[&str]) -> Run {
    let profile = env.work.path().join("profil.osconfig");
    std::fs::write(
        &profile,
        format!("schema_version = 2\n\n[scope]\nexclude = ['.*/(schuhe|hosen)\\?.*']\n{rules}"),
    )
    .unwrap();
    let dir = env.work.path().join(out);
    let resolve = resolve(site);
    let args = [
        "--crawl",
        START,
        "--config",
        &profile.to_string_lossy(),
        "--resolve",
        &resolve,
        "--output-folder",
        &dir.to_string_lossy(),
        "--export-tabs",
        "Internal:All",
        "--bulk-export",
        "Links:All Outlinks",
        "--save-report",
        "Crawl Overview",
    ]
    .into_iter()
    .chain(extra.iter().copied())
    .map(String::from)
    .collect();
    env.run_async(args).await
}

fn read(env: &Env, out: &str, part: &str) -> Vec<Vec<String>> {
    let dir = env.work.path().join(out);
    let hits: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().contains(part))
        .collect();
    assert_eq!(hits.len(), 1, "{part}: {hits:?}");
    read_csv(&hits[0])
}

fn asked(site: &TestSite) -> BTreeSet<String> {
    site.requests()
        .iter()
        .filter(|r| r.path_and_query != "/robots.txt")
        .map(|r| format!("{}{}", r.host, r.path_and_query))
        .collect()
}

// spec: INTEG-085
// spec: OUT-186
// acceptance: independent
// Profil mit zwei Regeln, einmal mit und einmal ohne gespeicherte Link-Positionen: gleiche Anfragen, Spalte und Zähler gefüllt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rules_from_a_profile_reach_requests_exports_and_report() {
    let mut runs = Vec::new();
    for store in ["true", "false"] {
        let env = Env::new();
        let site = site(SHOP).await;
        let set = format!("link_positions.store={store}");
        let run = crawl(&env, &site, RULES, "out", &["--set", &set]).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let asked = asked(&site);
        for u in ["/nur-footer", "/land/ch", "/mega/1", "/mega/2"] {
            assert!(!asked.contains(&format!("shop.test{u}")), "{u}");
        }
        for u in ["/", "/beides", "/land/at", "/ratgeber"] {
            assert!(asked.contains(&format!("shop.test{u}")), "{u}");
        }
        assert!(asked.contains("extern.test/partner"));

        let internal = column(&read(&env, "out", "internal"), "Address");
        assert!(internal.iter().any(|a| a.ends_with("/land/at")));
        assert!(!internal.iter().any(|a| a.ends_with("/land/ch")));

        let links = read(&env, "out", "all_outlinks");
        let names = column(&links, "Position Rule");
        let paths = column(&links, "Link Path");
        assert_eq!(paths.iter().all(|p| p.is_empty()), store == "false");
        let hits = names.iter().filter(|n| !n.is_empty()).count();
        assert_eq!(
            names.iter().cloned().collect::<BTreeSet<_>>(),
            BTreeSet::from(["", "Kein Footer", "Mega"].map(String::from))
        );
        let report = read(&env, "out", "crawl_overview");
        let row = report
            .iter()
            .find(|r| r[1] == os_store::position_rules::COUNTER)
            .expect("Zähler fehlt im Bericht");
        assert_eq!(row[2], hits.to_string());
        let destinations = column(&links, "Destination");
        runs.push((
            asked,
            destinations.into_iter().zip(names).collect::<Vec<_>>(),
        ));
    }
    assert!(runs[0] == runs[1], "`store` ändert nur Pfad und Position");
}

// spec: INTEG-085
// spec: CRAWL-109
// spec: OUT-186
// acceptance: independent
// Kriterium 10: „meldet vor dem Start einen Fehler; der Crawl startet nicht“; ebenso die übrigen ungültigen Regeln.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_rules_stop_the_crawl_before_the_first_request() {
    let rule = |body: &str| format!("\n[[link_positions.exclude]]\n{body}\n");
    let good = rule("name = \"A\"\npositions = [\"Footer\"]");
    for (what, rules, needles) in [
        (
            "unbekannte Position",
            rule("name = \"A\"\npositions = [\"Kopfzeile\"]"),
            vec!["link_positions.exclude", "Kopfzeile"],
        ),
        (
            "leerer Name",
            rule("name = \"\"\npositions = [\"Footer\"]"),
            vec!["link_positions.exclude", "name"],
        ),
        (
            "ohne Namen",
            rule("positions = [\"Footer\"]"),
            vec!["link_positions.exclude", "name"],
        ),
        (
            "doppelter Name",
            format!("{good}{good}"),
            vec!["link_positions.exclude", "name"],
        ),
        (
            "leerer Teilstring",
            rule("name = \"A\"\npath_contains = [\"\"]"),
            vec!["link_positions.exclude", "path_contains"],
        ),
        (
            "keine Bedingung",
            rule("name = \"A\""),
            vec!["link_positions.exclude"],
        ),
        (
            "kaputtes Muster",
            rule("name = \"A\"\npositions = [\"Footer\"]\nallow_url = \"[a-\""),
            vec!["link_positions.exclude", "allow_url"],
        ),
        (
            "unbekannter Geltungsbereich",
            rule("name = \"A\"\npositions = [\"Footer\"]\nscope = \"extern\""),
            vec!["scope"],
        ),
    ] {
        let env = Env::new();
        let site = site(SHOP).await;
        let run = crawl(&env, &site, &rules, "out", &[]).await;
        assert_eq!(run.code, 2, "{what}: {}", run.dump());
        for needle in needles {
            assert!(run.stderr.contains(needle), "{what}: {}", run.dump());
        }
        assert!(site.requests().is_empty(), "{what}: Anfrage trotz Fehler");
        assert!(env.crawl_files().is_empty(), "{what}: Crawl angelegt");
    }
}

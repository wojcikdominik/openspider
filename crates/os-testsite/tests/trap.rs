//! Fixture `crawl-trap` (CRAWL-152, CRAWL-153): Generator für Crawler-Fallen, über HTTP und als reine Funktion.

use std::collections::{BTreeSet, HashSet};

use os_testsite::client::get_once;
use os_testsite::trap::{self, AREAS, ORDINARY_PAGES, SECOND_HOST};
use os_testsite::TestSite;

fn links(body: &str) -> Vec<String> {
    body.split("<a href=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().replace("&amp;", "&"))
        .collect()
}

fn fetch(target: &str) -> trap::TrapReply {
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };
    trap::render("site.test", path, query).unwrap_or_else(|| panic!("{target} fehlt"))
}

/// Alle Adressen, die ab `start` in höchstens `steps` Schritten erreichbar sind; jede muss existieren.
fn reachable(start: &str, steps: usize) -> BTreeSet<String> {
    let mut seen = HashSet::from([start.to_string()]);
    let mut level = vec![start.to_string()];
    for _ in 0..steps {
        let mut next = Vec::new();
        for target in &level {
            let reply = fetch(target);
            for link in links(&reply.body).into_iter().chain(reply.location) {
                if seen.insert(link.clone()) {
                    next.push(link);
                }
            }
        }
        level = next;
    }
    level.iter().for_each(|t| {
        fetch(t);
    });
    seen.into_iter().collect()
}

fn count(urls: &BTreeSet<String>, prefix: &str) -> usize {
    urls.iter().filter(|u| u.starts_with(prefix)).count()
}

// spec: CRAWL-152, CRAWL-153
#[test]
fn every_area_starts_with_the_ordinary_pages_and_all_links_resolve() {
    for area in AREAS {
        let urls = reachable(&format!("/start/{area}"), 4);
        assert_eq!(count(&urls, "/seite-") as u64, ORDINARY_PAGES, "{area}");
        assert!(
            !urls.contains("/"),
            "{area} führt in keinen anderen Bereich"
        );
    }
}

// spec: CRAWL-152
#[test]
fn the_finite_areas_have_the_documented_size() {
    assert_eq!(count(&reachable("/start/liste", 101), "/liste/"), 500);
    assert_eq!(count(&reachable("/start/static", 1), "/a/"), 300);
    let filter = reachable("/start/filter", 2);
    assert_eq!(count(&filter, "/filter/"), 120);
    assert_eq!(count(&reachable("/start/redirects", 20), "/weiter/"), 9);
    for area in ["gleich", "anders", "fehlt", "leer"] {
        let urls = reachable(&format!("/{area}/uebersicht-{}", trap::word(0)), 21);
        assert_eq!(count(&urls, &format!("/{area}/")), 220, "{area}");
    }
    assert!(trap::render("site.test", "/liste/501", None).is_none());
    assert!(trap::render("site.test", "/liste/007", None).is_none());
}

// spec: CRAWL-153
#[test]
fn the_endless_chains_grow_by_one_step() {
    for (from, to) in [
        ("/a/b/", "/a/b/a/b/"),
        ("/x/x/", "/x/x/x/"),
        ("/vor/a/b/", "/vor/a/b/a/b/"),
        ("/t/a1/b2/", "/t/a1/b2/c3/"),
    ] {
        assert_eq!(links(&fetch(from).body), [to]);
    }
    assert_eq!(links(&fetch("/suche").body).len(), 63);
    assert_eq!(
        links(&fetch("/suche?farbe=1&preis=1").body),
        ["/suche?farbe=2&preis=2"]
    );
    assert_eq!(fetch("/gleich/1").body, fetch("/gleich/200").body);
    assert_ne!(fetch("/anders/1").body, fetch("/anders/2").body);
    assert_eq!(
        (fetch("/fehlt/1").status, fetch("/fehlt/1").body),
        (404, fetch("/fehlt/9").body)
    );
    assert!(fetch("/leer/5").body.is_empty());
    let level = reachable("/ebene/eins", 3);
    assert_eq!(count(&level, "/ebene/gruppe/"), 100);
    assert_eq!(count(&level, "/ebene/artikel/"), 900);
    assert_eq!(count(&level, "/ebene/notiz/"), 100);
}

// spec: CRAWL-152, CRAWL-153
#[tokio::test]
async fn the_server_delivers_the_trap_on_both_hosts() {
    let site = TestSite::start("crawl-trap").await.unwrap();
    let home = get_once(site.addr(), "/").await.unwrap();
    assert!(home.text().contains(SECOND_HOST));
    let calendar = get_once(site.addr(), "/kalender?monat=7").await.unwrap();
    assert!(calendar.text().contains("/kalender?monat=8"));
    let hop = get_once(site.addr(), "/weiter/8").await.unwrap();
    assert_eq!(
        (hop.status, hop.header("location")),
        (302, Some("/weiter/9"))
    );
    assert_eq!(
        get_once(site.addr(), "/gibt-es-nicht")
            .await
            .unwrap()
            .status,
        404
    );
}

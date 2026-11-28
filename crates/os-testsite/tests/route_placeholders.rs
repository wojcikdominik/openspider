//! Platzhalter im `body` einer Route aus `scenario.toml` (M4-N01 Auflage B19, Entscheidung des Orchestrators vom
//! 28.11.2026): dieselbe Regel wie in statischen Textdateien – `{{BASE_URL}}`, `{{PORT}}` und `{{PORT2}}` werden ersetzt.
mod common;

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use common::get;
use os_testsite::TestSite;

/// Eigenes Szenario-Verzeichnis im Temp-Ordner (wird am Ende entfernt).
struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(scenario: &str, static_page: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "os-testsite-route-placeholders-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("scenario.toml"), scenario).unwrap();
        std::fs::write(dir.join("static.html"), static_page).unwrap();
        Self(dir)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const PAGE: &str = "<a href=\"{{BASE_URL}}/a\">a</a> <a href=\"http://h.test:{{PORT}}/b\">b</a> <a href=\"http://h.test:{{PORT2}}/c\">c</a>";

// spec: TECH-007
// Selbsttest „Platzhalter im Routen-Body ersetzt“: Eine Route mit `body` liefert dieselben Ersetzungen wie eine
// statische Datei mit demselben Text; kein Platzhalter bleibt stehen.
#[tokio::test]
async fn placeholders_in_a_route_body_are_replaced_like_in_static_files() {
    let scenario = format!(
        "[[route]]\npath = \"/route\"\nbody = {}\n",
        toml_string(PAGE)
    );
    let dir = ScratchDir::new(&scenario, PAGE);
    let site = TestSite::start_dir(dir.0.clone(), 0).await.unwrap();
    let expected = format!(
        "<a href=\"{}/a\">a</a> <a href=\"http://h.test:{}/b\">b</a> <a href=\"http://h.test:{}/c\">c</a>",
        site.base_url(),
        site.port(),
        site.port2()
    );
    let route = get(&site, "h.test", "/route").await;
    assert_eq!(route.status, 200);
    assert_eq!(route.text(), expected);
    let file = get(&site, "h.test", "/static.html").await;
    assert_eq!(file.status, 200);
    assert_eq!(file.text(), route.text(), "eine Regel für beide Wege");
    assert!(!route.text().contains("{{"));
}

// spec: TECH-007
// spec: AI-032 [M4]
// Ergebnis der Auflage: Die Fixture-Site `tests/fixtures/ai/site/` liefert für `/french` den hreflang-Selbstverweis mit
// dem echten Port (Route aus `scenario.toml`).
#[tokio::test]
async fn ai_site_french_route_carries_the_real_port() {
    for fixture in ["site", "site-partial"] {
        let dir = os_testsite::fixtures_root().join("ai").join(fixture);
        let site = TestSite::start_dir(dir, 0).await.unwrap();
        let page = get(&site, &format!("ai.test:{}", site.port()), "/french").await;
        assert_eq!(page.status, 200, "{fixture}");
        let text = page.text();
        assert!(!text.contains("{{PORT}}"), "{fixture}: {text}");
        assert!(
            text.contains(&format!(
                "hreflang=\"fr\" href=\"http://ai.test:{}/french\"",
                site.port()
            )),
            "{fixture}: {text}"
        );
    }
}

/// TOML-Basiszeichenkette mit maskierten Anführungszeichen und Backslashes.
fn toml_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

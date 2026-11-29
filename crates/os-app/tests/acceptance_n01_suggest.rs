//! Unabhängige Abnahme M4-N01 (os-app): Schließen bzw. Ersetzen der Crawl-Datei während eines Vorschlagslaufs
//! (08 AI-070, Nachtrag 28.11.2026 zu M4-N01 Teil 2, Blocker 5; Regel aus AI-020, Nachtrag 26.11.2026 (K4-13),
//! „Geordnetes Beenden der App bzw. Schließen der Crawl-Datei bei laufenden KI-Requests“).
//!
//! Site aus `tests/fixtures/ai/suggest/pages.json` (Seiten mit `MOCK-ID:v01-*`, Antworten in `mock-answers.d/v01.json`),
//! zur Laufzeit als Routen ausgeliefert; Title-Vorschläge über den OpenAI-Endpunkt des ai-mock, gleichzeitige Anfragen = 1,
//! Szenario `hold`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acceptance_d05_support::*;
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_app::dto::OpState;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

/// Seiten der Fixture `pages.json` als Site unter `ai.test`; die Startseite (nur Links) ist `noindex` und damit nicht im
/// Geltungsbereich „alle indexierbaren“.
async fn suggest_site(dir: &Path) -> (TestSite, Vec<(String, String)>) {
    let raw = std::fs::read_to_string(repo_file("tests/fixtures/ai/suggest/pages.json")).unwrap();
    let doc: Value = serde_json::from_str(&raw).unwrap();
    let pages = doc["pages"].as_array().unwrap();
    let mut routes = String::new();
    let mut links = String::new();
    let mut ids = Vec::new();
    for p in pages {
        let path = p["path"].as_str().unwrap();
        let mock_id = p["mock_id"].as_str().unwrap();
        ids.push((mock_id.to_string(), path.to_string()));
        links.push_str(&format!("<a href=\"{path}\">{path}</a> "));
        let mut head = String::from("<meta charset=\"utf-8\">");
        if let Some(t) = p["title"].as_str() {
            head.push_str(&format!("<title>{}</title>", html_escape(t)));
        }
        if let Some(m) = p["meta"].as_str() {
            head.push_str(&format!(
                "<meta name=\"description\" content=\"{}\">",
                html_escape(m)
            ));
        }
        if p["indexable"] == json!(false) {
            head.push_str("<meta name=\"robots\" content=\"noindex\">");
        }
        let body = format!(
            "<!doctype html><html lang=\"{}\"><head>{head}</head><body><main><h1>{}</h1><p>{}</p></main></body></html>",
            p["lang"].as_str().unwrap_or("de"),
            html_escape(p["h1"].as_str().unwrap_or_default()),
            html_escape(p["text"].as_str().unwrap_or_default()),
        );
        assert!(!body.contains("'''"));
        routes.push_str(&format!(
            "[[route]]\nhost = \"ai.test\"\npath = \"{path}\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''{body}'''\n\n"
        ));
    }
    let index = format!(
        "<!doctype html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>Startseite der Vorschlagsabnahme</title><meta name=\"robots\" content=\"noindex\"></head><body><main><h1>Start</h1><p>{links}</p></main></body></html>"
    );
    routes.push_str(&format!(
        "[[route]]\nhost = \"ai.test\"\npath = \"/\"\nstatus = 200\ncontent_type = \"text/html; charset=utf-8\"\nbody = '''{index}'''\n"
    ));
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("scenario.toml"), routes).unwrap();
    let site = TestSite::start_dir_with(
        dir,
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("Vorschlags-Site startet");
    (site, ids)
}

/// App mit Einwilligung (AI-018 ist hier Vorbedingung) auch für die Vorschlagsaufgaben.
fn suggest_home(mock: &Mock) -> Home {
    let h = home(mock, Opts::default());
    let settings = h.settings_dir();
    let gate =
        ConsentGate::with_store(Arc::new(FileConsentStore::new(settings.join(CONSENT_FILE))))
            .unwrap();
    let fields = FieldSet::from_ids(ALL_FIELDS.iter().copied()).unwrap();
    for task in ["suggest-title", "suggest-meta", "suggest-h1"] {
        gate.grant(ConsentKey::new("openai", task, fields.clone()), 1, None)
            .unwrap();
    }
    h.restart()
}

/// Gibt beim Verwerfen alle gehaltenen OpenAI-Requests frei. Wird nach der App angelegt und damit vor ihr verworfen:
/// Ein fehlgeschlagenes Assert lässt den Lauf sonst beim Verwerfen der App auf den gehaltenen Request warten.
struct ReleaseFirst(std::net::SocketAddr);

impl Drop for ReleaseFirst {
    fn drop(&mut self) {
        use std::io::{Read, Write};
        let body = r#"{"provider":"openai"}"#;
        let Ok(mut s) = std::net::TcpStream::connect_timeout(&self.0, Duration::from_secs(2))
        else {
            return;
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        let req = format!(
            "POST /__mock/release HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.0,
            body.len()
        );
        if s.write_all(req.as_bytes()).is_ok() {
            let mut buf = [0u8; 256];
            let _ = s.read(&mut buf);
        }
    }
}

/// Requests an `/v1/responses` (Vorschläge über OpenAI Responses).
fn responses(mock: &Mock) -> Vec<os_testsite::mocks::ai::RequestRecord> {
    mock.log()
        .into_iter()
        .filter(|r| r.method == "POST" && r.path.ends_with("/responses"))
        .collect()
}

/// Adresse der Seite eines Requests (über die Adresse bzw. die `MOCK-ID` im Rumpf; längster Treffer).
fn address_of(body: &str, ids: &[(String, String)]) -> Option<String> {
    ids.iter()
        .filter(|(id, path)| {
            body.contains(&format!("http://ai.test{path}"))
                || body.contains(&format!("MOCK-ID:{id}"))
        })
        .max_by_key(|(id, path)| (path.len(), id.len()))
        .map(|(_, path)| format!("http://ai.test{path}"))
}

async fn wait_responses(mock: &Mock, n: usize) {
    wait_until("Vorschlags-Request", Duration::from_secs(60), || {
        responses(mock).len() >= n
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
}

fn count(path: &Path, sql: &str, address: &str) -> i64 {
    ro(path)
        .conn()
        .query_row(sql, [address], |r| r.get::<_, i64>(0))
        .unwrap()
}

const CANDIDATES: &str = "SELECT COUNT(*) FROM ai_suggestions s JOIN urls u ON u.id = s.url_id \
     WHERE u.address = ?1 AND s.element = 'title' AND s.candidate >= 1";
const PROVISIONAL: &str = "SELECT COUNT(*) FROM ai_suggestions s JOIN urls u ON u.id = s.url_id \
     WHERE u.address = ?1 AND s.element = 'title' AND s.candidate = 0 AND s.provisional = 1";

/// Schritt mit Frist; meldet, wo der Ablauf hängt.
async fn step<T>(what: &str, f: impl std::future::Future<Output = T>) -> T {
    eprintln!("N01-SCHRITT {what}");
    tokio::time::timeout(Duration::from_secs(30), f)
        .await
        .unwrap_or_else(|_| panic!("Zeitüberschreitung (30 s): {what}"))
}

async fn start_suggest(app: &os_app::App) -> String {
    let v = step(
        "ai.suggestRun",
        call(
            app,
            "ai.suggestRun",
            json!({ "confirmed": true, "elements": ["title"], "scope": { "kind": "all" } }),
        ),
    )
    .await;
    v["opId"]
        .as_str()
        .unwrap_or_else(|| panic!("ai.suggestRun liefert eine Operation: {v}"))
        .to_string()
}

// spec: AI-070 [M4]
// spec: AI-020 [M4]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn closing_or_replacing_the_crawl_file_aborts_a_suggestion_run_without_busy() {
    let _s = serial().await;
    let mock = Mock::start().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, ids) = suggest_site(&dir.path().join("site")).await;
    let h = suggest_home(&mock);
    let _release = ReleaseFirst(mock.server.addr());
    let mut cfg = profile(&site, &[]);
    cfg.ai.enabled = true;
    h.profile(&cfg);
    step("Crawl", crawl_to_end(&h.app, START)).await;
    let path = crawl_path(&h.app);
    let other = dir.path().join("other.ospider");

    // Request 1 wird beantwortet, Request 2 gehalten.
    mock.hold(2).await;
    let op = start_suggest(&h.app).await;
    let mut all = false;
    for _ in 0..600 {
        if !responses(&mock).is_empty() {
            all = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        if h.app.ops().active_statuses().is_empty() {
            break;
        }
    }
    assert!(
        all,
        "kein Vorschlags-Request; Operation: {:?}",
        step("Ergebnis der Operation", h.app.ops().wait(&op)).await
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    mock.release(Some(1)).await;
    step("Request 2", wait_responses(&mock, 2)).await;
    let log = responses(&mock);
    let first = address_of(&log[0].body, &ids)
        .unwrap_or_else(|| panic!("Adresse von Request 1: {}", log[0].body));
    let second = address_of(&log[1].body, &ids)
        .unwrap_or_else(|| panic!("Adresse von Request 2: {}", log[1].body));
    assert_ne!(
        first, second,
        "Vorbedingung: Request 2 gehört zu Eintrag 2 (keine Reparaturrunde von Eintrag 1)"
    );

    // Schließen gelingt ohne `busy` und ohne auf die gehaltene Antwort zu warten.
    let t0 = Instant::now();
    let closed = step("Schließen", close_during_run(&h.app, &mock)).await;
    let took = t0.elapsed();
    assert!(closed.is_ok(), "Schließen ohne busy: {closed:?}");
    assert!(
        took < Duration::from_secs(5),
        "Schließen wartet nicht ({took:?})"
    );
    let status = tokio::time::timeout(Duration::from_secs(10), h.app.ops().wait(&op))
        .await
        .expect("Lauf endet nach dem Schließen")
        .expect("Status");
    assert_ne!(status.state, OpState::Running, "Lauf abgebrochen");
    mock.release(None).await;

    // Nach dem erneuten Öffnen: Eintrag 1 mit Kandidaten und `Provisional`, Eintrag 2 offen ohne Protokollzeile, keine
    // offene Reservierung.
    assert!(
        count(&path, CANDIDATES, &first) >= 1,
        "Eintrag 1 mit gespeicherten Kandidaten"
    );
    assert_eq!(
        count(&path, PROVISIONAL, &first),
        1,
        "Eintrag 1 `Provisional = true`"
    );
    assert_eq!(
        count(&path, CANDIDATES, &second),
        0,
        "Eintrag 2 ohne Kandidaten"
    );
    assert_eq!(
        logged_rows_for(&path, &second),
        0,
        "Eintrag 2 ohne Protokollzeile"
    );
    assert_eq!(
        logged_rows_for(&path, &first),
        1,
        "Eintrag 1 mit seiner Protokollzeile"
    );
    let (consumption, reserved, logged) = budget_on_open(&path);
    assert_eq!(reserved, 0, "keine offene Reservierung");
    assert_eq!(consumption, logged);

    // Dasselbe mit Ersetzen der Sitzung: Öffnen eines anderen Crawls während eines gehaltenen Requests.
    std::fs::copy(&path, &other).unwrap();
    step("Öffnen", open(&h.app, &path)).await;
    let before = responses(&mock).len();
    mock.hold(1).await;
    let op = start_suggest(&h.app).await;
    step("Request im zweiten Lauf", wait_responses(&mock, before + 1)).await;
    let held = address_of(&responses(&mock)[before].body, &ids).expect("Adresse");
    let t0 = Instant::now();
    let replaced = step(
        "Ersetzen",
        try_call(
            &h.app,
            "crawl.open",
            json!({ "kind": "path", "path": other }),
        ),
    )
    .await;
    if replaced.is_err() {
        mock.release(None).await;
    }
    assert!(replaced.is_ok(), "Ersetzen ohne busy: {replaced:?}");
    assert!(t0.elapsed() < Duration::from_secs(5));
    let status = tokio::time::timeout(Duration::from_secs(10), h.app.ops().wait(&op))
        .await
        .expect("Lauf endet nach dem Ersetzen")
        .expect("Status");
    assert_ne!(status.state, OpState::Running, "Lauf abgebrochen");
    mock.release(None).await;
    step("Schließen am Ende", close(&h.app)).await;
    assert_eq!(
        logged_rows_for(&path, &held),
        0,
        "gehaltener Eintrag ohne Protokollzeile"
    );
    assert_eq!(budget_on_open(&path).1, 0, "keine offene Reservierung");
}

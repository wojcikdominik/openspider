// acceptance: independent
//! Unabhängige Abnahme S1c (OUT-275, AGENT-020): Zielschutz beim JavaScript-Rendering, „Blocked By = Private target“ in
//! der Ressourcenliste, keine Zählung in den Befunden zu blockierten Ressourcen, gleiches Verhalten mit `allow` und
//! `block`. Geschrieben nur aus `docs/spec/06-output-ops.md` (OUT-275, Klärungen 1–14), `docs/spec/10-agent-interface.md`
//! (AGENT-020) und `docs/plan/serverbetrieb.md`.
//!
//! Aufbau: Zwei Fixture-Server auf Loopback, beide zur Laufzeit im Temp-Ordner beschrieben.
//! * Server A trägt die Seiten des gelisteten Hosts `eigen.test:<portA>`.
//! * Server B ist der „zweite Server“ mit eigenem Request-Log. Er wird als wörtliche IP `127.0.0.1:<portB>` (anderer Port
//!   auf Loopback) und als nicht gelisteter Hostname `fremd.test:<portB>` angesprochen.
//!
//! `--resolve *.test=127.0.0.1` (ohne Port) legt alle `.test`-Namen auf Loopback. Kein Test verbindet nach außen.
//! Die Tests mit echtem Chromium heißen `requires_chromium_*` und folgen dem Muster der bestehenden Rendering-Tests
//! (`crates/os-render/tests/render_chromium.rs`): Ein fehlendes Chromium ist ein Fehler, nie ein stilles Überspringen.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Env, Run};
use os_model::{UrlId, Value};
use os_store::queries::app_support::{resource_extras, selected_links, LinkSelection};
use os_store::queries::PageReq;
use os_store::{CrawlFile, OpenMode};
use os_testsite::{SiteOptions, TestSite};

/// Statuswert einer abgelehnten URL (OUT-275, Ausgabe; derselbe Wert wie AGENT-020).
const BLOCKED: &str = "Blocked (private target)";
/// Wert der Spalte „Blocked By“ für abgelehnte Anfragen des Browsers (OUT-275, Ausgabe „Rendering“).
const PRIVATE_TARGET: &str = "Private target";

/// Ein Browser zur Zeit (wie in den bestehenden Rendering-Tests).
static CHROMIUM: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Proxy-Variablen, die nie aus der Umgebung des Testprozesses erben (OUT-275: ein wirksamer Proxy würde `block`
/// vor dem Crawl ablehnen).
const PROXY_VARS: [&str; 8] = [
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
    "NO_PROXY",
    "no_proxy",
];

// ---------------------------------------------------------------------------------------------------------------------
// Fixtures (zur Laufzeit im Temp-Ordner)

/// Pfade des zweiten Servers. Jeder Name kommt je Ziel (`ip-…` = `127.0.0.1:<portB>`, `name-…` = `fremd.test:<portB>`)
/// genau einmal vor, damit der Zähler je Pfad und Host eindeutig ist.
const B_PATHS: [&str; 18] = [
    // Seite `/ressourcen` – im HTML (vom Abruf und vom Browser gesehen)
    "/ip-statisch.js",
    "/name-statisch.js",
    "/ip-statisch.png",
    "/name-statisch.png",
    // Seite `/ressourcen` – nur der Browser (per Skript eingefügt bzw. `fetch`)
    "/ip-dynamisch.js",
    "/name-dynamisch.js",
    "/ip-dynamisch.png",
    "/name-dynamisch.png",
    "/ip-fetch.json",
    "/name-fetch.json",
    // Seite `/weiterleitung` – Ziele der Weiterleitungen
    "/ziel-name.js",
    "/ziel-ip.png",
    "/ziel-fetch.json",
    "/ziel-dyn.js",
    // Seite `/befunde-privat`
    "/b-ip.js",
    "/b-name.png",
    "/b-fetch.json",
    "/b-dyn.js",
];

/// Szenario des zweiten Servers: für jeden Pfad eine gültige Antwort, damit ein fälschlich durchgelassener Abruf
/// sichtbar Erfolg hätte.
fn scenario_b() -> String {
    let mut toml = String::from("# acc-s1c: zweiter Server (nur Zähler)\n");
    for path in B_PATHS {
        toml.push_str("\n[[route]]\n");
        toml.push_str(&format!("path = \"{path}\"\n"));
        if path.ends_with(".js") {
            toml.push_str("content_type = \"application/javascript\"\nbody = \"void 0;\\n\"\n");
        } else if path.ends_with(".png") {
            toml.push_str("png_size = 400\n");
        } else {
            toml.push_str("content_type = \"application/json\"\nbody = \"{}\"\n");
        }
        // CORS, damit `fetch` in der Gegenprobe auch im Browser gelingt (für den Zähler unerheblich).
        toml.push_str("[route.headers]\nAccess-Control-Allow-Origin = \"*\"\n");
    }
    toml
}

/// Szenario von Server A (Host `eigen.test`). `@PB@` steht für den Port des zweiten Servers.
const SCENARIO_A: &str = r#####"# acc-s1c: Seiten des gelisteten Hosts eigen.test
[[route]]
host = "eigen.test"
path = "/robots.txt"
content_type = "text/plain"
body = "User-agent: *\nDisallow: /gesperrt/\n"

# Prüfpunkte 1–3: Skript, Bild und fetch vom zweiten Server – im HTML und nur im Browser.
[[route]]
host = "eigen.test"
path = "/ressourcen"
content_type = "text/html; charset=utf-8"
body = '''<!doctype html><html><head><title>Roh</title>
<script src="http://127.0.0.1:@PB@/ip-statisch.js"></script>
<script src="http://fremd.test:@PB@/name-statisch.js"></script>
</head><body><h1>Ressourcen</h1>
<img src="http://127.0.0.1:@PB@/ip-statisch.png" alt="ip">
<img src="http://fremd.test:@PB@/name-statisch.png" alt="name">
<script>
document.title = "Gerendert";
var bases = [["ip", "http://127.0.0.1:@PB@"], ["name", "http://fremd.test:@PB@"]];
bases.forEach(function (b) {
  var s = document.createElement("script");
  s.src = b[1] + "/" + b[0] + "-dynamisch.js";
  document.head.appendChild(s);
  var i = new Image();
  i.alt = b[0];
  i.src = b[1] + "/" + b[0] + "-dynamisch.png";
  document.body.appendChild(i);
  fetch(b[1] + "/" + b[0] + "-fetch.json").catch(function () {});
});
</script>
</body></html>'''

# Prüfpunkt 4: Ressourcen des gelisteten Hosts leiten auf private Ziele weiter.
[[route]]
host = "eigen.test"
path = "/weiterleitung"
content_type = "text/html; charset=utf-8"
body = '''<!doctype html><html><head><title>Roh</title>
<script src="/w-name.js"></script>
</head><body><h1>Weiterleitung</h1>
<img src="/w-ip.png" alt="w">
<script>
document.title = "Gerendert";
var s = document.createElement("script");
s.src = "/w-dyn.js";
document.head.appendChild(s);
fetch("/w-fetch").catch(function () {});
</script>
</body></html>'''

[[route]]
host = "eigen.test"
path = "/w-name.js"
status = 302
location = "http://fremd.test:@PB@/ziel-name.js"

[[route]]
host = "eigen.test"
path = "/w-ip.png"
status = 302
location = "http://127.0.0.1:@PB@/ziel-ip.png"

[[route]]
host = "eigen.test"
path = "/w-fetch"
status = 302
location = "http://127.0.0.1:@PB@/ziel-fetch.json"

[[route]]
host = "eigen.test"
path = "/w-dyn.js"
status = 302
location = "http://fremd.test:@PB@/ziel-dyn.js"

# Prüfpunkt 5: eine Seite nur mit abgelehnten Ressourcen, eine mit einer per robots.txt gesperrten Ressource.
[[route]]
host = "eigen.test"
path = "/befunde"
content_type = "text/html; charset=utf-8"
body = '''<!doctype html><html><head><title>Befunde</title></head><body><h1>Befunde</h1>
<a href="/befunde-privat">Privat</a>
<a href="/befunde-robots">Robots</a>
</body></html>'''

[[route]]
host = "eigen.test"
path = "/befunde-privat"
content_type = "text/html; charset=utf-8"
body = '''<!doctype html><html><head><title>Privat</title>
<script src="http://127.0.0.1:@PB@/b-ip.js"></script>
</head><body><h1>Privat</h1>
<img src="http://fremd.test:@PB@/b-name.png" alt="b">
<script>
var s = document.createElement("script");
s.src = "http://fremd.test:@PB@/b-dyn.js";
document.head.appendChild(s);
fetch("http://127.0.0.1:@PB@/b-fetch.json").catch(function () {});
</script>
</body></html>'''

[[route]]
host = "eigen.test"
path = "/befunde-robots"
content_type = "text/html; charset=utf-8"
body = '''<!doctype html><html><head><title>Robots</title>
<script src="/gesperrt/app.js"></script>
</head><body><h1>Robots</h1></body></html>'''

[[route]]
host = "eigen.test"
path = "/gesperrt/app.js"
content_type = "application/javascript"
body = "void 0;\n"

# Prüfpunkt 6: mehrere Seiten nur auf dem gelisteten Host (Links, Weiterleitung, 404, Bild, Stylesheet, JS-Link).
[[route]]
host = "eigen.test"
path = "/gleich/"
content_type = "text/html; charset=utf-8"
body = '''<!doctype html><html><head><title>Start</title>
<meta name="description" content="Startseite">
<link rel="canonical" href="http://eigen.test:{{PORT}}/gleich/">
</head><body><h1>Start</h1><h2>Unter</h2>
<p>Ein paar Worte auf der Startseite.</p>
<a href="/gleich/a">A</a>
<a href="/gleich/b">B</a>
<a href="/gleich/alt">Alt</a>
<a href="/gleich/fehlt">Fehlt</a>
<a href="/gleich/a" rel="nofollow">A nofollow</a>
</body></html>'''

[[route]]
host = "eigen.test"
path = "/gleich/a"
content_type = "text/html; charset=utf-8"
body = '''<!doctype html><html><head><title>Seite A</title>
<link rel="stylesheet" href="/gleich/stil.css">
</head><body><h1>A</h1>
<img src="/gleich/bild.png" alt="Bild">
<a href="/gleich/c">C</a>
<a href="/gleich/">Zurück</a>
</body></html>'''

[[route]]
host = "eigen.test"
path = "/gleich/b"
content_type = "text/html; charset=utf-8"
body = '''<!doctype html><html><head><title>Seite B roh</title></head><body><h1>B</h1>
<div id="ziel"></div>
<script>
document.title = "Seite B gerendert";
var a = document.createElement("a");
a.href = "/gleich/js-seite";
a.textContent = "JS-Seite";
document.getElementById("ziel").appendChild(a);
</script>
</body></html>'''

[[route]]
host = "eigen.test"
path = "/gleich/c"
content_type = "text/html; charset=utf-8"
body = '<!doctype html><html><head><title>Seite C</title></head><body><h1>C</h1></body></html>'

[[route]]
host = "eigen.test"
path = "/gleich/js-seite"
content_type = "text/html; charset=utf-8"
body = '<!doctype html><html><head><title>JS-Seite</title></head><body><h1>JS</h1></body></html>'

[[route]]
host = "eigen.test"
path = "/gleich/alt"
status = 301
location = "/gleich/a"

[[route]]
host = "eigen.test"
path = "/gleich/fehlt"
status = 404
content_type = "text/html; charset=utf-8"
body = '<!doctype html><html><head><title>Fehlt</title></head><body>404</body></html>'

[[route]]
host = "eigen.test"
path = "/gleich/stil.css"
content_type = "text/css"
body = "h1 { color: #333; }\n"

[[route]]
host = "eigen.test"
path = "/gleich/bild.png"
png_size = 600
"#####;

/// Beide Fixture-Server mit ihren Temp-Ordnern (die Ordner leben so lange wie die Server).
struct Sites {
    a: TestSite,
    b: TestSite,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

impl Sites {
    async fn start() -> Sites {
        let dir_b = tempfile::tempdir().unwrap();
        std::fs::write(dir_b.path().join("scenario.toml"), scenario_b()).unwrap();
        let b = TestSite::start_dir_with(
            dir_b.path(),
            SiteOptions {
                port: 0,
                log_requests: true,
            },
        )
        .await
        .expect("zweiter Fixture-Server startbar");
        let dir_a = tempfile::tempdir().unwrap();
        std::fs::write(
            dir_a.path().join("scenario.toml"),
            SCENARIO_A.replace("@PB@", &b.port().to_string()),
        )
        .unwrap();
        let a = TestSite::start_dir_with(
            dir_a.path(),
            SiteOptions {
                port: 0,
                log_requests: true,
            },
        )
        .await
        .expect("Fixture-Server A startbar");
        Sites {
            a,
            b,
            _dirs: (dir_a, dir_b),
        }
    }

    fn pa(&self) -> u16 {
        self.a.port()
    }

    fn pb(&self) -> u16 {
        self.b.port()
    }

    /// Eintrag der Positivliste für Server A.
    fn listed_a(&self) -> String {
        format!("eigen.test:{}", self.pa())
    }

    fn url_a(&self, path: &str) -> String {
        format!("http://eigen.test:{}{path}", self.pa())
    }

    /// Alle Requests am zweiten Server (Host, Pfad), für Fehlermeldungen.
    fn b_log(&self) -> Vec<(String, String)> {
        self.b
            .requests()
            .iter()
            .map(|r| (r.host.clone(), r.path_and_query.clone()))
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Aufruf des Binaries

/// Bereinigte Umgebung: eigener Datenordner (aus `Env`), keine geerbten `OPENSPIDER_*`- und Proxy-Variablen. Nur der
/// Pfad zum Browser (`OPENSPIDER_CHROMIUM`) darf durchgereicht werden – er ändert am Zielschutz nichts und ist der
/// dokumentierte Weg, Chromium vorzugeben.
fn command(env: &Env) -> Command {
    let mut cmd = env.command();
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy().into_owned();
        let keep = matches!(
            key.as_str(),
            "OPENSPIDER_HOME" | "OPENSPIDER_SECRET_STORE" | "OPENSPIDER_CHROMIUM"
        );
        if (key.starts_with("OPENSPIDER_") && !keep) || key.to_ascii_lowercase().ends_with("_proxy")
        {
            cmd.env_remove(&key);
        }
    }
    for name in PROXY_VARS {
        cmd.env_remove(name);
    }
    cmd
}

async fn run(env: &Env, args: Vec<String>) -> Run {
    let mut cmd = command(env);
    cmd.args(&args);
    tokio::task::spawn_blocking(move || Run::from_output(cmd.output().expect("Binary startbar")))
        .await
        .unwrap()
}

/// Wie die bestehenden Rendering-Tests: Chromium muss da sein (Auswahl des Produkts: Konfiguration,
/// `OPENSPIDER_CHROMIUM`, bereitgestelltes Chromium, System). Gibt den Pfad für den Bericht aus.
fn requires_chromium() {
    let found = os_render::provision::resolve(None)
        .expect("requires_chromium: install Chrome or set OPENSPIDER_CHROMIUM");
    eprintln!("S1C-CHROMIUM: {}", found.path.display());
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Allow,
    Block,
}

/// Argumente eines Crawls. `listed` sind die Einträge der Positivliste; sie werden in beiden Modi übergeben (ohne
/// `block` bleiben sie nach Klärung 14 ohne Wirkung), damit sich zwei Läufe nur im Schalter unterscheiden.
fn crawl_args(
    mode: Mode,
    listed: &[String],
    start: &str,
    render: bool,
    extra: &[String],
) -> Vec<String> {
    let mut v: Vec<String> = vec![
        "--private-targets".into(),
        match mode {
            Mode::Allow => "allow",
            Mode::Block => "block",
        }
        .into(),
        "--resolve".into(),
        "*.test=127.0.0.1".into(),
        "--set".into(),
        "robots.retries=0".into(),
    ];
    for entry in listed {
        v.push("--allow-private-host".into());
        v.push(entry.clone());
    }
    if render {
        for s in ["rendering.mode=javascript", "rendering.ajax_timeout_s=1.5"] {
            v.push("--set".into());
            v.push(s.into());
        }
    }
    v.extend(extra.iter().cloned());
    v.push("--crawl".into());
    v.push(start.into());
    v
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn crawl_file(env: &Env) -> PathBuf {
    let files = env.crawl_files();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

// ---------------------------------------------------------------------------------------------------------------------
// Lesen über die öffentliche Schnittstelle (`q_`-Sichten, Abfragen der Ressourcenliste)

fn cell(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Text(s) => s.clone(),
        other => format!("{other:?}"),
    }
}

/// (Statuscode, Status, Titel 1) je Adresse aus `q_urls`.
fn urls(path: &Path) -> BTreeMap<String, (Option<i64>, String, String)> {
    let crawl = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = crawl
        .conn()
        .prepare(
            "SELECT address, status_code, COALESCE(status, ''), COALESCE(title_1, '') FROM q_urls",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))
        .unwrap()
        .collect::<Result<BTreeMap<String, (Option<i64>, String, String)>, _>>()
        .unwrap();
    rows
}

/// Ressourcenliste der Seite (UI-036): Zieladresse → Werte von „Blocked By“ (öffentliche Abfragen
/// `selected_links` mit `resources` und `resource_extras`).
fn resource_list(path: &Path, page: &str) -> BTreeMap<String, BTreeSet<String>> {
    let crawl = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let conn = crawl.conn();
    let id: i64 = conn
        .query_row(
            "SELECT url_id FROM q_urls WHERE address = ?1",
            [page],
            |r| r.get(0),
        )
        .unwrap_or_else(|e| panic!("{page} fehlt in q_urls: {e}"));
    let selection = LinkSelection {
        url_ids: vec![UrlId(id)],
        resources: true,
        include_uncrawlable: true,
        ..Default::default()
    };
    let table = selected_links(conn, &selection, &PageReq::new(0, 500)).unwrap();
    let extras = resource_extras(conn, &table.keys).unwrap();
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (row, extra) in table.rows.iter().zip(extras.iter()) {
        out.entry(cell(&row[2]))
            .or_default()
            .insert(cell(&extra[2]));
    }
    out
}

/// Alle Zeilen einer `q_`-Sicht als sortierte Liste, ohne die genannten Spalten. Jede Zeile ist `Spalte=Wert` je
/// verbliebener Spalte; der Vergleich ist damit unabhängig von der Reihenfolge der Zeilen.
fn view_rows(path: &Path, view: &str, skip: &[&str]) -> (Vec<String>, Vec<String>) {
    let crawl = CrawlFile::open(path, OpenMode::ReadOnly).unwrap();
    let mut stmt = crawl
        .conn()
        .prepare(&format!("SELECT * FROM {view}"))
        .unwrap();
    let names: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
    let keep: Vec<usize> = (0..names.len())
        .filter(|i| !skip.contains(&names[*i].as_str()))
        .collect();
    let mut rows: Vec<String> = stmt
        .query_map([], |r| {
            Ok(keep
                .iter()
                .map(|&i| format!("{}={:?}", names[i], r.get_ref(i).unwrap()))
                .collect::<Vec<_>>()
                .join(" | "))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    rows.sort();
    let kept = keep.iter().map(|&i| names[i].clone()).collect();
    (kept, rows)
}

// ---------------------------------------------------------------------------------------------------------------------
// Prüfpunkte 1–3: Rendering unter `block`, Gegenprobe mit `allow`, gelisteter zweiter Hostname

/// Pfade von `/ressourcen`, die nur der Browser anfragt (per Skript eingefügt oder `fetch`).
const BROWSER_ONLY: [&str; 3] = ["dynamisch.js", "dynamisch.png", "fetch.json"];
/// Pfade von `/ressourcen`, die im HTML stehen.
const IN_HTML: [&str; 2] = ["statisch.js", "statisch.png"];

// spec: OUT-275
// spec: CRAWL-123
// OUT-275 „Akzeptanzkriterien“, Rendering: „Eine Seite des erlaubten Hosts lädt ein Skript, ein Bild und einen
// `fetch`-Aufruf von `http://127.0.0.1:<port2>/` → der zweite Fixture-Server zählt 0 Requests, die drei Ressourcen stehen
// mit „Blocked By = Private target“ in der Ressourcenliste, die Seite ist ausgewertet.“ Dazu „Geltung als Regel“: alle
// Anfragen des Browsers beim JavaScript-Rendering; „Maßgeblich ist der Hostname der jeweiligen Anfrage“ (nicht gelisteter
// `fremd.test` auf Loopback). Ausgabe „Rendering“: abgelehnte Anfragen werden abgebrochen, die Seite wird ausgewertet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_block_refuses_browser_requests_to_private_targets() {
    let _browser = CHROMIUM.lock().await;
    requires_chromium();
    let sites = Sites::start().await;
    let pb = sites.pb();
    let env = Env::new();
    let page = sites.url_a("/ressourcen");
    let out = run(
        &env,
        crawl_args(
            Mode::Block,
            &[sites.listed_a()],
            &page,
            true,
            &strings(&["--set", "threads=1"]),
        ),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());

    // 0 Requests am zweiten Server, unter beiden Namen.
    assert!(
        sites.b.requests().is_empty(),
        "zweiter Server bekam Requests: {:#?}",
        sites.b_log()
    );

    // Die Seite selbst ist abgerufen, gerendert und ausgewertet (Titel aus dem gerenderten DOM).
    let path = crawl_file(&env);
    let rows = urls(&path);
    let (code, _, title) = rows
        .get(&page)
        .unwrap_or_else(|| panic!("{page} fehlt: {rows:#?}"));
    assert_eq!(*code, Some(200), "{rows:#?}");
    assert_eq!(
        title, "Gerendert",
        "Seite nicht gerendert ausgewertet: {rows:#?}"
    );

    // Ressourcenliste der Seite: jede Ressource des zweiten Servers trägt „Private target“.
    let list = resource_list(&path, &page);
    let mut problems = Vec::new();
    for host in ["127.0.0.1", "fremd.test"] {
        let kind = if host == "127.0.0.1" { "ip" } else { "name" };
        for suffix in IN_HTML.iter().chain(BROWSER_ONLY.iter()) {
            let url = format!("http://{host}:{pb}/{kind}-{suffix}");
            match list.get(&url) {
                Some(values) if values.len() == 1 && values.contains(PRIVATE_TARGET) => {}
                Some(values) => problems.push(format!("{url}: Blocked By = {values:?}")),
                None => problems.push(format!("{url}: fehlt in der Ressourcenliste")),
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{problems:#?}\nRessourcenliste: {list:#?}\nq_urls: {rows:#?}"
    );

    // In `q_urls` stehen abgelehnte Ziele, soweit vorhanden, mit Statuscode 0 und „Blocked (private target)“.
    for (address, (code, status, _)) in &rows {
        if address.contains(&format!(":{pb}/")) {
            assert_eq!(
                (*code, status.as_str()),
                (Some(0), BLOCKED),
                "{address}: {rows:#?}"
            );
        }
    }
}

// spec: OUT-275
// spec: CRAWL-123
// Gegenprobe zu Prüfpunkt 1 (damit die Nullen nicht an der Fixture liegen): derselbe Crawl mit `allow` → der zweite
// Server bekommt die Anfragen, auch die, die nur der Browser stellt. OUT-275: „Ohne Schalter ändert sich nichts“, `allow`
// ist der Standard; CRAWL-123: „Der Renderer verwendet dieselbe Zuordnung“ (`fremd.test` → Loopback).
// Hier: Skripte und Bilder (im HTML und per Skript eingefügt).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_allow_counterproof_reaches_the_second_server() {
    let _browser = CHROMIUM.lock().await;
    requires_chromium();
    counterproof(&[
        "statisch.js",
        "statisch.png",
        "dynamisch.js",
        "dynamisch.png",
    ])
    .await;
}

// spec: OUT-275
// spec: CRAWL-123
// Gegenprobe für den `fetch`-Aufruf aus Prüfpunkt 1 (OUT-275, Kriterium „Rendering“: „einen `fetch`-Aufruf von
// `http://127.0.0.1:<port2>/`“). Getrennt, damit ein Ausfall nur dieses Teils eindeutig benannt ist.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_allow_counterproof_fetch_reaches_the_second_server() {
    let _browser = CHROMIUM.lock().await;
    requires_chromium();
    counterproof(&["fetch.json"]).await;
}

async fn counterproof(suffixes: &[&str]) {
    let sites = Sites::start().await;
    let pb = sites.pb();
    let env = Env::new();
    let page = sites.url_a("/ressourcen");
    let out = run(
        &env,
        crawl_args(
            Mode::Allow,
            &[],
            &page,
            true,
            &strings(&["--set", "threads=1"]),
        ),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    let mut missing = Vec::new();
    for (host, kind) in [("127.0.0.1", "ip"), ("fremd.test", "name")] {
        for suffix in suffixes {
            let path = format!("/{kind}-{suffix}");
            if sites.b.count(host, &path) == 0 {
                missing.push(format!("{host}{path}"));
            }
        }
    }
    let file = crawl_file(&env);
    let rows = urls(&file);
    // Für die Fehlermeldung: was die Ressourcenliste zu den fehlenden Abrufen sagt.
    let list = resource_list(&file, &page);
    let seen: BTreeMap<&String, &BTreeSet<String>> = list
        .iter()
        .filter(|(url, _)| url.contains(&format!(":{pb}/")))
        .collect();
    assert!(
        missing.is_empty(),
        "ohne Schutz nicht angefragt: {missing:#?}\nLog B: {:#?}\nRessourcenliste (zweiter Server): {seen:#?}\nq_urls: {rows:#?}\n{}",
        sites.b_log(),
        out.dump()
    );
    assert_eq!(rows.get(&page).map(|r| r.2.as_str()), Some("Gerendert"));
}

// spec: OUT-275
// Positivliste mit einem zweiten Eintrag `fremd.test:<portB>` („Ein Eintrag … `host:port`“, „jeder andere Port braucht
// einen eigenen Eintrag“): die Ressourcen über diesen Namen lädt der Browser; die wörtliche IP bleibt gesperrt (IP-Adressen
// lassen sich nicht listen; „Maßgeblich ist der Hostname der jeweiligen Anfrage“).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_listed_second_hostname_is_loaded() {
    let _browser = CHROMIUM.lock().await;
    requires_chromium();
    let sites = Sites::start().await;
    let pb = sites.pb();
    let env = Env::new();
    let page = sites.url_a("/ressourcen");
    let out = run(
        &env,
        crawl_args(
            Mode::Block,
            &[sites.listed_a(), format!("fremd.test:{pb}")],
            &page,
            true,
            &strings(&["--set", "threads=1"]),
        ),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    let mut missing = Vec::new();
    for suffix in IN_HTML.iter().chain(BROWSER_ONLY.iter()) {
        let path = format!("/name-{suffix}");
        if sites.b.count("fremd.test", &path) == 0 {
            missing.push(path);
        }
    }
    assert!(
        missing.is_empty(),
        "gelistete Ressourcen nicht geladen: {missing:#?}\nLog B: {:#?}\n{}",
        sites.b_log(),
        out.dump()
    );
    let ip_requests: Vec<_> = sites
        .b_log()
        .into_iter()
        .filter(|(host, _)| host != "fremd.test")
        .collect();
    assert!(ip_requests.is_empty(), "{ip_requests:#?}");

    let path = crawl_file(&env);
    let list = resource_list(&path, &page);
    for suffix in IN_HTML.iter().chain(BROWSER_ONLY.iter()) {
        let url = format!("http://fremd.test:{pb}/name-{suffix}");
        if let Some(values) = list.get(&url) {
            assert!(!values.contains(PRIVATE_TARGET), "{url}: {values:?}");
        }
        let url = format!("http://127.0.0.1:{pb}/ip-{suffix}");
        assert_eq!(
            list.get(&url)
                .map(|v| v.iter().cloned().collect::<Vec<_>>()),
            Some(vec![PRIVATE_TARGET.to_string()]),
            "{url}: {list:#?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Prüfpunkt 4: Weiterleitung einer nachgeladenen Ressource

// spec: OUT-275
// AGENT-020 „Geprüft wird … bei jeder Verbindung (auch nach Weiterleitungen und für Ressourcen)“; OUT-275 „Leitet ein
// gelisteter Host auf einen anderen Hostnamen weiter, wird dieser neu geprüft“ und „alle Anfragen des Browsers“: Ressourcen
// des gelisteten Hosts (Skript, Bild, nachgeladenes Skript, `fetch`) leiten per 302 auf `fremd.test:<portB>` bzw.
// `127.0.0.1:<portB>` weiter → 0 Requests am zweiten Server; die Weiterleitungsquellen erreichen Server A (der Browser lief).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_redirected_resources_never_reach_private_targets() {
    let _browser = CHROMIUM.lock().await;
    requires_chromium();
    let sites = Sites::start().await;
    let env = Env::new();
    let page = sites.url_a("/weiterleitung");
    let out = run(
        &env,
        crawl_args(
            Mode::Block,
            &[sites.listed_a()],
            &page,
            true,
            &strings(&["--set", "threads=1"]),
        ),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    // Nur der Browser fragt `/w-fetch` und `/w-dyn.js` an: Belegt, dass die Seite gerendert wurde.
    for path in ["/w-fetch", "/w-dyn.js"] {
        assert!(
            sites.a.count("eigen.test", path) >= 1,
            "{path} nicht angefragt – Browser lief nicht? {:#?}\n{}",
            sites
                .a
                .requests()
                .iter()
                .map(|r| (r.host.clone(), r.path_and_query.clone()))
                .collect::<Vec<_>>(),
            out.dump()
        );
    }
    assert!(
        sites.b.requests().is_empty(),
        "Weiterleitung erreichte ein privates Ziel: {:#?}",
        sites.b_log()
    );
    let rows = urls(&crawl_file(&env));
    assert_eq!(
        rows.get(&page).map(|r| (r.0, r.2.as_str())),
        Some((Some(200), "Gerendert")),
        "{rows:#?}"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Prüfpunkt 5: keine Zählung in den Befunden zu blockierten Ressourcen

/// Sucht im Ausgabeordner die eine CSV-Datei, deren Name alle `needles` enthält und keinen der `not`.
fn export_file(dir: &Path, needles: &[&str], not: &[&str]) -> PathBuf {
    let names = common::file_names(dir);
    let hits: Vec<&String> = names
        .iter()
        .filter(|n| {
            let l = n.to_ascii_lowercase();
            l.ends_with(".csv")
                && needles.iter().all(|x| l.contains(x))
                && !not.iter().any(|x| l.contains(x))
        })
        .collect();
    assert_eq!(hits.len(), 1, "{needles:?} in {names:#?}");
    dir.join(hits[0])
}

// spec: OUT-275
// spec: CRAWL-083
// spec: TECH-102
// OUT-275 Ausgabe „Rendering“ und offener Punkt 7 (vorläufige Festlegung): Ressourcen mit „Blocked By = Private target“
// „zählen nicht in die Befunde zu blockierten Ressourcen (CRAWL-083, TECH-102); sie stehen nur in der Ressourcenliste der
// Seite“. Geprüft über die CLI-Exporte der Befunde: Filter „JavaScript › Pages With Blocked Resources“ (TECH-102),
// „Response Codes › Blocked Resource“ (CRAWL-083) und Massenexport „JavaScript:Blocked Resources“ (TECH-102, Export
// „Blocked Resources“). Positivkontrolle: eine per robots.txt gesperrte Ressource derselben Crawls erscheint dort.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_private_target_resources_are_no_blocked_resource_findings() {
    let _browser = CHROMIUM.lock().await;
    requires_chromium();
    let sites = Sites::start().await;
    let pb = sites.pb();
    let env = Env::new();
    let start = sites.url_a("/befunde");
    let out_dir = env.out();
    let out = run(
        &env,
        crawl_args(
            Mode::Block,
            &[sites.listed_a()],
            &start,
            true,
            &strings(&[
                "--set",
                "threads=1",
                "--export-tabs",
                "JavaScript:Pages With Blocked Resources,Response Codes:Blocked Resource",
                "--bulk-export",
                "JavaScript:Blocked Resources",
                "--output-folder",
                &out_dir.to_string_lossy(),
            ]),
        ),
    )
    .await;
    assert_eq!(out.code, 0, "{}", out.dump());
    assert!(sites.b.requests().is_empty(), "{:#?}", sites.b_log());
    // Die private Seite wurde gerendert (Ressourcenliste hat die abgelehnten Ressourcen) – sonst prüft der Rest nichts.
    let privat = sites.url_a("/befunde-privat");
    let list = resource_list(&crawl_file(&env), &privat);
    for url in [
        format!("http://127.0.0.1:{pb}/b-ip.js"),
        format!("http://fremd.test:{pb}/b-name.png"),
        format!("http://fremd.test:{pb}/b-dyn.js"),
        format!("http://127.0.0.1:{pb}/b-fetch.json"),
    ] {
        assert!(
            list.get(&url).is_some_and(|v| v.contains(PRIVATE_TARGET)),
            "{url}: {list:#?}"
        );
    }

    let marker = format!(":{pb}/");
    let pages = export_file(&out_dir, &["pages_with_blocked_resources"], &[]);
    let resources = export_file(&out_dir, &["response_codes", "blocked_resource"], &[]);
    let bulk = export_file(
        &out_dir,
        &["blocked_resources"],
        &["pages_with", "response_codes"],
    );
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();

    // TECH-102: die Seite mit der robots-Sperre ist ein Befund, die Seite nur mit abgelehnten Ressourcen nicht.
    let text = read(&pages);
    assert!(
        text.contains("/befunde-robots"),
        "{}:\n{text}",
        pages.display()
    );
    assert!(
        !text.contains("/befunde-privat"),
        "{}:\n{text}",
        pages.display()
    );

    // CRAWL-083: die robots-Ressource ist eine blockierte Ressource, keine Ressource des zweiten Servers.
    let text = read(&resources);
    assert!(
        text.contains("/gesperrt/app.js"),
        "{}:\n{text}",
        resources.display()
    );
    assert!(!text.contains(&marker), "{}:\n{text}", resources.display());

    // Export „Blocked Resources“: dasselbe je Seite und Ressource.
    let text = read(&bulk);
    assert!(
        text.contains("/gesperrt/app.js"),
        "{}:\n{text}",
        bulk.display()
    );
    assert!(!text.contains(&marker), "{}:\n{text}", bulk.display());
    assert!(
        !text.contains("/befunde-privat"),
        "{}:\n{text}",
        bulk.display()
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Prüfpunkt 6: gleiches Verhalten

/// Ausgenommene Spalten beim Vergleich von `allow` und `block`:
/// * `q_urls.url_id`, `q_links.source_url_id`, `q_links.target_url_id`: Schlüssel der Datei, laut `q_columns` „stabil
///   innerhalb der Datei, nicht über Crawls hinweg“; die Zeilen werden stattdessen über Adressen verglichen.
/// * `q_urls.response_time`: gemessene Laufzeit des Abrufs.
/// * `q_urls.crawl_timestamp`: Zeitpunkt des Abrufs.
///
/// Alle übrigen Spalten (auch `hash`, `size_bytes`, `transferred_bytes`, `last_modified`, `crawl_depth`, Zähler der
/// Links) müssen gleich sein: Beide Läufe gehen gegen denselben Server mit denselben Antworten.
const VOLATILE: [&str; 5] = [
    "url_id",
    "source_url_id",
    "target_url_id",
    "response_time",
    "crawl_timestamp",
];

async fn equal_behaviour(render: bool) {
    let sites = Sites::start().await;
    let start = sites.url_a("/gleich/");
    let extra = if render {
        // Kriterium: „ein Rendering-Lauf mit mehr als einem Tab“.
        strings(&["--set", "threads=2", "--set", "rendering.tabs=2"])
    } else {
        strings(&["--set", "threads=1"])
    };
    let mut files = Vec::new();
    let mut envs = Vec::new();
    for mode in [Mode::Allow, Mode::Block] {
        let env = Env::new();
        let out = run(
            &env,
            crawl_args(mode, &[sites.listed_a()], &start, render, &extra),
        )
        .await;
        assert_eq!(out.code, 0, "{}", out.dump());
        files.push(crawl_file(&env));
        envs.push(env);
    }
    assert!(sites.b.requests().is_empty());

    // Selbstkontrolle der Fixture: der Crawl hat alle Seiten, mit Rendering auch die nur per JS verlinkte.
    let rows = urls(&files[0]);
    for p in [
        "/gleich/",
        "/gleich/a",
        "/gleich/b",
        "/gleich/c",
        "/gleich/fehlt",
        "/gleich/alt",
    ] {
        assert!(rows.contains_key(&sites.url_a(p)), "{p}: {rows:#?}");
    }
    assert_eq!(
        rows.contains_key(&sites.url_a("/gleich/js-seite")),
        render,
        "{rows:#?}"
    );

    for view in ["q_urls", "q_links"] {
        let (cols_allow, allow) = view_rows(&files[0], view, &VOLATILE);
        let (cols_block, block) = view_rows(&files[1], view, &VOLATILE);
        assert_eq!(cols_allow, cols_block, "{view}");
        assert!(!allow.is_empty(), "{view} leer");
        let only_allow: Vec<_> = allow.iter().filter(|r| !block.contains(r)).collect();
        let only_block: Vec<_> = block.iter().filter(|r| !allow.contains(r)).collect();
        assert!(
            allow == block,
            "{view} (Rendering {render}) unterscheidet sich.\nnur allow: {only_allow:#?}\nnur block: {only_block:#?}"
        );
    }
}

// spec: OUT-275
// OUT-275 „Sonst ändert der Schutz nichts: Abruf und Rendering verhalten sich mit `block` genauso wie ohne“ und Kriterium
// „Gleiches Verhalten“: derselbe Fixture-Crawl mit `allow` und mit `block` liefert dieselben Zeilen in `q_urls` und
// `q_links` – hier ohne Rendering. Die Fixture-Adressen sind über die Positivliste erreichbar (der Hostname ist gelistet),
// nicht über die Testschnittstelle (die ist vom Binary aus nicht erreichbar).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn allow_and_block_with_listed_host_give_the_same_rows_without_rendering() {
    equal_behaviour(false).await;
}

// spec: OUT-275
// Wie oben, mit JavaScript-Rendering und zwei Tabs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requires_chromium_allow_and_block_with_listed_host_give_the_same_rows_with_rendering() {
    let _browser = CHROMIUM.lock().await;
    requires_chromium();
    equal_behaviour(true).await;
}

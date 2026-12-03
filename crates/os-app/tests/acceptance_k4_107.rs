//! Unabhängige Abnahme fix/view-maintenance-throttle (05 UI-018, Nachtrag 02.12.2026, Klärung K4-107; 05 UI-011): Scheitert
//! die automatische Aktualisierung einer offenen Ansicht, wird sie gedrosselt wiederholt – frühestens nach
//! max(2 s, 3 × Dauer des letzten Versuchs), nur solange Änderungen nachkommen, danach genau ein weiterer Versuch; das
//! Protokoll vermerkt Eintritt und Verlassen je einmal; Ansichten ohne Fehler verhalten sich unverändert; Schließen und
//! Beenden warten nicht auf die Pause.
//!
//! Aufbau: Crawl-Datei `fx-ui-basic` (gemeinsame Fixture `cmd_catalog_fixture.rs`) in einer App mit manueller Uhr; neue
//! bzw. geänderte URLs kommen über den Änderungsfeed (`session::feed::refresh`) zu den offenen Ansichten. Fehlschläge
//! einmal über den Testhaken `views::set_maintenance_hook_for_tests` (er zählt außerdem jeden Lauf und kann die gemessene
//! Dauer eines Laufs über die manuelle Uhr verlängern), einmal **echt ohne Haken**: eine Regex-Suche, die an einer neuen
//! URL die Schrittgrenze erreicht (`os_analyze::search::eval`, `backtrack_limit`). „Protokoll“ ist die Logdatei der App
//! (`logs/openspider.log`, Standard-Loglevel `info`): Die erste App dieses Testprozesses legt den Logger an.
//!
//! Zeit nur über Zählungen, Reihenfolgen, Mindestabstände (untere Grenzen) und großzügige Wartepunkte; keine feste
//! Wanduhr-Obergrenze. Erwartungen ausschließlich aus der Spec; Produktcode nur gelesen, um Schnittstellen zu finden.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
#[path = "cmd_catalog_fixture.rs"]
mod fixture;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use fixture::Fx;
use os_app::dto::{CmdError, ErrorCode, OpState};
use os_app::{pool::CrawlKey, App, AppConfig, CallCtx, WindowId};
use os_model::{ManualClock, SeededIds, Timestamp};
use serde_json::{json, Value};

const SUSPENDED: &str = "Aktualisierung der Ansicht ausgesetzt";
const RESUMED: &str = "Aktualisierung der Ansicht fortgesetzt";

static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Logdatei des Prozesses: die erste App legt den globalen Logger an (`logging::init_for_app`), alle weiteren Apps
/// schreiben dorthin. Deshalb entsteht hier zuerst eine eigene App mit Standardeinstellungen.
fn log_file() -> PathBuf {
    static LOG: OnceLock<PathBuf> = OnceLock::new();
    LOG.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("acc-k4107-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = AppConfig::new(&dir);
        let path = config.paths.logs.join("openspider.log");
        let app = App::new(config).expect("Logger-App");
        tracing::info!("acc-k4107 Logger bereit");
        std::mem::forget(app);
        path
    })
    .clone()
}

/// Protokoll ab Byte `from`.
fn log_since(from: u64) -> Vec<String> {
    let text = std::fs::read(log_file()).unwrap_or_default();
    let from = (from as usize).min(text.len());
    String::from_utf8_lossy(&text[from..])
        .lines()
        .map(str::to_string)
        .collect()
}

fn log_len() -> u64 {
    std::fs::metadata(log_file()).map(|m| m.len()).unwrap_or(0)
}

/// Einträge `message` zur Ansicht `view` (Reihenfolge wie im Protokoll).
fn entries(lines: &[String], message: &str, view: &str) -> Vec<String> {
    lines
        .iter()
        .filter(|l| l.contains(message) && l.contains(view))
        .cloned()
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Aufbau

struct Env {
    fx: Fx,
    clock: Arc<ManualClock>,
    _home: tempfile::TempDir,
    probe: Arc<Probe>,
    seq: Mutex<u64>,
    ticks: Mutex<HashMap<String, (u64, Option<u64>)>>,
}

/// Haken: zählt jeden Lauf je Ansicht und lässt die Läufe der Ansichten in `fail` scheitern (Wert: Verlängerung der
/// gemessenen Laufdauer über die manuelle Uhr).
#[derive(Default)]
struct Probe {
    calls: Mutex<Vec<(String, Instant)>>,
    fail: Mutex<HashMap<String, Duration>>,
}

impl Probe {
    fn runs(&self, view: &str) -> Vec<Instant> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(v, _)| v == view)
            .map(|(_, t)| *t)
            .collect()
    }
    fn fail(&self, view: &str, extra: Duration) {
        self.fail.lock().unwrap().insert(view.to_string(), extra);
    }
    fn heal(&self, view: &str) {
        self.fail.lock().unwrap().remove(view);
    }
}

fn main() -> WindowId {
    WindowId("main".into())
}

async fn setup(hook: bool) -> Env {
    log_file();
    let clock = Arc::new(ManualClock::new(Timestamp::UNIX_EPOCH));
    let mut fx = Fx::new();
    let home = tempfile::tempdir().unwrap();
    let app = App::new(
        AppConfig::new(home.path())
            .with_ids(Arc::new(SeededIds::new(7)))
            .with_clock(clock.clone()),
    )
    .unwrap();
    app.register_crawl(CrawlKey("fx-ui-basic".into()), fx.path.clone());
    app.sessions()
        .set_current(main(), fx.app.sessions().current(&main()).unwrap());
    fx.app = app;
    let probe = Arc::new(Probe::default());
    if hook {
        let (p, c) = (probe.clone(), clock.clone());
        let hook: os_app::views::MaintenanceHook = Arc::new(move |id: &str| {
            p.calls
                .lock()
                .unwrap()
                .push((id.to_string(), Instant::now()));
            let extra = p.fail.lock().unwrap().get(id).copied();
            extra.map(|d| {
                if !d.is_zero() {
                    c.advance(d);
                }
                CmdError::new(ErrorCode::Timeout, "err-search-timeout")
            })
        });
        os_app::views::set_maintenance_hook_for_tests(&fx.app, Some(hook));
    }
    let env = Env {
        fx,
        clock,
        _home: home,
        probe,
        seq: Mutex::new(42),
        ticks: Mutex::default(),
    };
    // Erster Feed-Durchlauf: Ausgangsstand des Cursors.
    env.refresh().await;
    while env.fx.app.assemble_tick().is_some() {}
    env
}

impl Env {
    async fn call(&self, name: &str, args: Value) -> Value {
        self.fx.call(name, args).await
    }
    async fn try_call(&self, name: &str, args: Value) -> Result<Value, CmdError> {
        self.fx
            .app
            .dispatch(CallCtx::for_window("main"), name, args)
            .await
    }

    /// Änderungsfeed einmal durchlaufen (die manuelle Uhr rückt dafür 1 s vor).
    async fn refresh(&self) {
        self.clock.advance(Duration::from_secs(1));
        let s = self.fx.app.sessions().current(&main()).unwrap();
        os_app::session::feed::refresh(&self.fx.app, &s)
            .await
            .unwrap();
    }

    fn next_seq(&self) -> u64 {
        let mut s = self.seq.lock().unwrap();
        *s += 1;
        *s
    }

    /// Neue interne HTML-URL mit eigener Änderungsnummer.
    fn insert(&self, id: i64, path: &str) {
        let seq = self.next_seq();
        self.fx.write(&format!(
            "INSERT INTO urls(id,url,address,origin,is_internal,in_tables,state,discovered_via,folder_depth,url_length,content_class,status_code,status,indexability,crawl_depth,title_1,title_1_len,title_count,meta_desc_count,word_count,http_version,response_time_ms,canonical_self,effective_index,change_seq) \
             VALUES ({id},'https://site.test{path}','https://site.test{path}','https://site.test',1,1,'done','link',1,30,'HTML',200,'OK','Indexable',1,'T',1,1,0,10,'HTTP/2',10,1,1,{seq}); \
             INSERT OR IGNORE INTO url_counters(url_id) VALUES ({id}); \
             UPDATE crawl_meta SET value='{seq}' WHERE key='change_seq';"
        ));
    }

    /// Adresse einer vorhandenen URL ändern (neue Änderungsnummer).
    fn readdress(&self, id: i64, path: &str) {
        let seq = self.next_seq();
        self.fx.write(&format!(
            "UPDATE urls SET url='https://site.test{path}', address='https://site.test{path}', change_seq={seq} WHERE id={id}; \
             UPDATE crawl_meta SET value='{seq}' WHERE key='change_seq';"
        ));
    }

    async fn open(&self, spec: Value) -> Value {
        self.fx.open(spec, json!(["Address"])).await
    }

    /// Neueste angekündigte Version und Zeilenzahl je Ansicht (aus den Ticks).
    fn poll_ticks(&self) {
        while let Some(tick) = self.fx.app.assemble_tick() {
            let mut t = self.ticks.lock().unwrap();
            for v in tick.views {
                t.insert(v.view_id.clone(), (v.version, v.total));
            }
        }
    }

    fn announced(&self, view: &str) -> Option<(u64, Option<u64>)> {
        self.poll_ticks();
        self.ticks.lock().unwrap().get(view).copied()
    }

    /// Wartet (höchstens `limit`), bis die Ansicht `total` Zeilen angekündigt hat.
    async fn wait_total(&self, view: &str, total: u64, limit: Duration) -> bool {
        let start = Instant::now();
        loop {
            if self.announced(view).and_then(|(_, t)| t) == Some(total) {
                return true;
            }
            if start.elapsed() >= limit {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Alle Zeilenschlüssel der Ansicht in ihrer zuletzt angekündigten Version (sonst der Version des Griffs).
    async fn keys(&self, h: &Value) -> Vec<i64> {
        let id = h["viewId"].as_str().unwrap();
        let version = self
            .announced(id)
            .map(|(v, _)| json!(v))
            .unwrap_or_else(|| h["version"].clone());
        let r = self
            .call(
                "view.rows",
                json!({"viewId": id, "version": version, "offset": 0, "limit": 500, "columns": []}),
            )
            .await;
        r["rowKeys"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_i64().unwrap())
            .collect()
    }
}

fn spec(search: Value) -> Value {
    json!({"kind": "tab", "tab": "Internal", "filter": "All", "search": search, "sort": [], "segment": null, "compare": null})
}

fn simple(text: &str) -> Value {
    json!({"kind": "simple", "text": text})
}

fn regex(pattern: &str) -> Value {
    json!({"kind": "rules", "caseSensitive": false, "tree":
        {"kind": "group", "op": "and", "children": [{"kind": "cond", "column": "Address", "op": "regex", "value": pattern}]}})
}

fn view_id(h: &Value) -> String {
    h["viewId"].as_str().unwrap().to_string()
}

async fn wait_for(what: &str, limit: Duration, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < limit, "Wartepunkt überschritten: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn gaps(runs: &[Instant]) -> Vec<Duration> {
    runs.windows(2).map(|w| w[1] - w[0]).collect()
}

fn alive_tasks() -> usize {
    tokio::runtime::Handle::current()
        .metrics()
        .num_alive_tasks()
}

/// Wartet `d` (nur als Untergrenze für Abwesenheitsprüfungen).
async fn idle(d: Duration) {
    tokio::time::sleep(d).await;
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 1: höchstens ein Suchlauf je Drosselfenster, Warnung genau einmal je Aussetzen

// spec: UI-018
// spec: UI-011
// acceptance: independent
// Ansicht mit aktiver Suche, deren Aktualisierung scheitert (Frist gerissen, über den Haken), während alle 250 ms eine
// Änderung eintrifft: zwischen zwei Läufen liegen mindestens 2 s; es wird weiter versucht, solange Änderungen kommen;
// nach der letzten Änderung folgen höchstens zwei Läufe (siehe Unklarheit im Bericht: der Lauf, der die letzte Änderung
// verarbeitet, und der eine weitere Versuch) und danach keiner mehr; das Protokoll enthält die Warnung mit Fehlercode genau
// einmal und kein „fortgesetzt“.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn failing_view_runs_at_most_once_per_window_while_changes_arrive() {
    let _s = SERIAL.lock().await;
    let env = setup(true).await;
    let from = log_len();
    let h = env.open(spec(simple("site.test"))).await;
    let id = view_id(&h);
    env.probe.fail(&id, Duration::ZERO);
    let start = Instant::now();
    let mut n = 100;
    while start.elapsed() < Duration::from_secs(7) {
        env.insert(n, &format!("/live/{n}"));
        env.refresh().await;
        n += 1;
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let last_change = Instant::now();
    idle(Duration::from_secs(9)).await;
    let runs = env.probe.runs(&id);
    let during: Vec<_> = runs.iter().filter(|t| **t < last_change).collect();
    let after: Vec<_> = runs.iter().filter(|t| **t >= last_change).collect();
    eprintln!(
        "K4-107 Kriterium 1: {} Änderungen, {} Läufe währenddessen, {} danach; Abstände {:?}",
        n - 100,
        during.len(),
        after.len(),
        gaps(&runs)
    );
    for g in gaps(&runs) {
        assert!(
            g >= Duration::from_millis(1900),
            "zwei Läufe im selben Drosselfenster (Abstand {g:?}): {:?}",
            gaps(&runs)
        );
    }
    assert!(
        during.len() >= 2,
        "solange Änderungen nachkommen, wird wiederholt: {} Läufe",
        during.len()
    );
    assert!(
        during.len() <= 5,
        "höchstens ein Lauf je Drosselfenster: {} Läufe in 7 s",
        during.len()
    );
    assert!(
        (1..=2).contains(&after.len()),
        "nach der letzten Änderung ein weiterer Versuch, danach keiner: {} Läufe",
        after.len()
    );
    let lines = log_since(from);
    let warned = entries(&lines, SUSPENDED, &id);
    assert_eq!(
        warned.len(),
        1,
        "Warnung genau einmal je Aussetzen: {warned:#?}"
    );
    assert!(
        warned[0].contains("WARN") && warned[0].contains("code=") && warned[0].contains("Timeout"),
        "Warnung mit Fehlercode: {}",
        warned[0]
    );
    assert!(entries(&lines, RESUMED, &id).is_empty());
    // Die Ansicht blieb auf dem letzten Stand (kein Lauf gelang).
    assert!(env
        .announced(&id)
        .is_none_or(|(_, t)| t == h["total"].as_u64()));
}

// spec: UI-018
// acceptance: independent
// Eine einzelne Änderung, Aktualisierung scheitert: genau zwei Läufe (der Lauf der Änderung und genau ein weiterer
// Versuch), danach kein weiterer bis zur nächsten Änderung; mit der nächsten Änderung wird wieder versucht.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn single_change_gets_exactly_one_further_attempt() {
    let _s = SERIAL.lock().await;
    let env = setup(true).await;
    let from = log_len();
    let h = env.open(spec(simple("site.test"))).await;
    let id = view_id(&h);
    env.probe.fail(&id, Duration::ZERO);
    env.insert(30, "/eins");
    env.refresh().await;
    wait_for("zwei Läufe", Duration::from_secs(20), || {
        env.probe.runs(&id).len() >= 2
    })
    .await;
    idle(Duration::from_secs(7)).await;
    let runs = env.probe.runs(&id);
    assert_eq!(
        runs.len(),
        2,
        "genau ein weiterer Versuch: {:?}",
        gaps(&runs)
    );
    assert!(
        gaps(&runs)[0] >= Duration::from_millis(1900),
        "{:?}",
        gaps(&runs)
    );
    // Neue Änderung → wieder ein Versuch (und noch einer), Warnung weiterhin nur einmal.
    env.insert(31, "/zwei");
    env.refresh().await;
    wait_for(
        "neuer Versuch nach neuer Änderung",
        Duration::from_secs(20),
        || env.probe.runs(&id).len() >= 3,
    )
    .await;
    let lines = log_since(from);
    assert_eq!(entries(&lines, SUSPENDED, &id).len(), 1, "{lines:#?}");
}

// spec: UI-018
// acceptance: independent
// „3 × Dauer des letzten Versuchs“: dauert ein gescheiterter Lauf (gemessen auf der Uhr der App) 1 s, beginnt der nächste
// frühestens 3 s später.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_is_three_times_the_last_run() {
    let _s = SERIAL.lock().await;
    let env = setup(true).await;
    let h = env.open(spec(simple("site.test"))).await;
    let id = view_id(&h);
    env.probe.fail(&id, Duration::from_secs(1));
    env.insert(30, "/eins");
    env.refresh().await;
    wait_for("zwei Läufe", Duration::from_secs(30), || {
        env.probe.runs(&id).len() >= 2
    })
    .await;
    let g = gaps(&env.probe.runs(&id))[0];
    assert!(
        g >= Duration::from_millis(2900),
        "Pause max(2 s, 3 × 1 s) = 3 s unterschritten: {g:?}"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 2: Erholung, nichts verloren, Ende des Aussetzens einmal protokolliert, mehrere Episoden

// spec: UI-018
// acceptance: independent
// Während des Aussetzens kommen fünf URLs dazu; danach gelingt die Aktualisierung wieder (nächste Änderung): die Ansicht
// zeigt genau den Stand einer frisch geöffneten Ansicht (keine fehlende, keine doppelte Zeile), das Protokoll vermerkt das
// Ende genau einmal, nach dem Eintritt. Zweite Episode: wieder genau ein Eintritt und ein Ende.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn recovery_shows_the_fresh_state_and_logs_each_episode_once() {
    let _s = SERIAL.lock().await;
    let env = setup(true).await;
    let from = log_len();
    let s = spec(simple("site.test"));
    let h = env.open(s.clone()).await;
    let id = view_id(&h);
    let base = h["total"].as_u64().unwrap();
    for episode in 0..2i64 {
        env.probe.fail(&id, Duration::ZERO);
        let runs_before = env.probe.runs(&id).len();
        let first = 40 + episode * 10;
        for k in 0..5 {
            env.insert(first + k, &format!("/e{episode}/{k}"));
            env.refresh().await;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        wait_for(
            "gescheiterter Lauf der Episode",
            Duration::from_secs(20),
            || {
                env.probe.runs(&id).len() > runs_before
                    && entries(&log_since(from), SUSPENDED, &id).len() == episode as usize + 1
            },
        )
        .await;
        let shown = env.announced(&id).and_then(|(_, t)| t);
        let expected_before = base + 6 * episode as u64;
        assert!(
            shown.is_none_or(|t| t == expected_before),
            "während des Aussetzens bleibt der letzte Stand: {shown:?}"
        );
        env.probe.heal(&id);
        env.insert(first + 5, &format!("/e{episode}/5"));
        env.refresh().await;
        let want = base + 6 * (episode as u64 + 1);
        assert!(
            env.wait_total(&id, want, Duration::from_secs(20)).await,
            "nach dem ersten Erfolg der aktuelle Stand ({want} Zeilen), angekündigt: {:?}",
            env.announced(&id)
        );
        let mut keys = env.keys(&h).await;
        let fresh = env.open(s.clone()).await;
        let mut fresh_keys = env.keys(&fresh).await;
        env.call("view.close", json!({"viewId": fresh["viewId"]}))
            .await;
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(n, keys.len(), "doppelte Zeile");
        fresh_keys.sort_unstable();
        assert_eq!(keys, fresh_keys, "gleich einer frisch geöffneten Ansicht");
        for k in first..first + 6 {
            assert!(keys.contains(&k), "liegen gebliebene Zeile {k} fehlt");
        }
    }
    let lines = log_since(from);
    let order: Vec<&str> = lines
        .iter()
        .filter(|l| l.contains(&id))
        .filter_map(|l| {
            if l.contains(SUSPENDED) {
                Some("ausgesetzt")
            } else if l.contains(RESUMED) {
                Some("fortgesetzt")
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        order,
        ["ausgesetzt", "fortgesetzt", "ausgesetzt", "fortgesetzt"],
        "je Episode genau ein Eintritt und ein Ende"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Echter Fehlschlag ohne Haken: Regex-Schrittgrenze

// spec: UI-018
// spec: UI-011
// acceptance: independent
// Ohne Testhaken: Ansicht mit Regex-Suche `^https://site.test/(a|aa)+\1$` (Rückverweis, fancy-regex). Eine neue URL
// `/a…ab` (40 × a) lässt die Pflege an der Schrittgrenze scheitern → Protokoll „ausgesetzt“ mit Fehlercode genau einmal; die
// Ansicht bleibt auf ihrem Stand, auch wenn eine passende URL `/aaaa` dazukommt. Eine vom Nutzer ausgelöste Suche mit
// demselben Ausdruck meldet weiterhin sofort „Ausdruck zu aufwendig“ (zweimal hintereinander). Wird die problematische
// URL geändert (`/aaaaaa`), zeigt die Ansicht den aktuellen Stand (beide passenden URLs), das Protokoll vermerkt das Ende.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn real_regex_step_limit_failure_without_hook() {
    let _s = SERIAL.lock().await;
    let env = setup(false).await;
    let from = log_len();
    let pattern = r"^https://site.test/(a|aa)+\1$";
    let h = env.open(spec(regex(pattern))).await;
    let id = view_id(&h);
    assert_eq!(h["total"], 0, "Vorbedingung: keine passende URL");
    env.insert(22, &format!("/{}b", "a".repeat(40)));
    env.refresh().await;
    wait_for("Warnung im Protokoll", Duration::from_secs(30), || {
        !entries(&log_since(from), SUSPENDED, &id).is_empty()
    })
    .await;
    env.insert(23, "/aaaa");
    env.refresh().await;
    idle(Duration::from_secs(5)).await;
    assert!(
        env.announced(&id).is_none_or(|(_, t)| t == Some(0)),
        "ausgesetzt: die Ansicht bleibt auf ihrem Stand: {:?}",
        env.announced(&id)
    );
    // Vom Nutzer ausgelöste Suche (andere Ansicht): unverändert sofort mit Hinweis.
    let other = env.open(spec(Value::Null)).await;
    for attempt in 0..2 {
        let result = env
            .try_call(
                "view.update",
                json!({"viewId": other["viewId"], "spec": spec(regex(pattern))}),
            )
            .await;
        let e = match result {
            Err(e) => e,
            Ok(v) if v["state"] == "building" => {
                let op = v["op"]["opId"].as_str().unwrap().to_string();
                let status =
                    tokio::time::timeout(Duration::from_secs(60), env.fx.app.ops().wait(&op))
                        .await
                        .expect("Operation endet")
                        .expect("Status");
                assert_eq!(status.state, OpState::Failed, "{status:?}");
                status.error.expect("Fehler der Suche")
            }
            Ok(v) => panic!("Versuch {attempt}: Nutzersuche ohne Hinweis: {v}"),
        };
        assert!(
            format!("{e:?}").contains("Ausdruck zu aufwendig"),
            "Versuch {attempt}: Hinweis „Ausdruck zu aufwendig“: {e:?}"
        );
    }
    // Problematische URL ändern → Ansicht wieder aktuell.
    env.readdress(22, "/aaaaaa");
    env.refresh().await;
    assert!(
        env.wait_total(&id, 2, Duration::from_secs(30)).await,
        "nach dem Erfolg der aktuelle Stand: {:?}",
        env.announced(&id)
    );
    let mut keys = env.keys(&h).await;
    keys.sort_unstable();
    assert_eq!(keys, vec![22, 23]);
    let fresh = env.open(spec(regex(pattern))).await;
    assert_eq!(fresh["total"], 2, "gleich einer frisch geöffneten Ansicht");
    let lines = log_since(from);
    let warned = entries(&lines, SUSPENDED, &id);
    assert_eq!(warned.len(), 1, "genau eine Warnung: {warned:#?}");
    assert!(
        warned[0].contains("WARN") && warned[0].contains("code="),
        "Warnung mit Fehlercode: {}",
        warned[0]
    );
    assert_eq!(entries(&lines, RESUMED, &id).len(), 1, "{lines:#?}");
}

// ---------------------------------------------------------------------------------------------------------------
// Kriterium 3 und mehrere Ansichten

// spec: UI-018
// acceptance: independent
// Zwei Ansichten: A scheitert mit langer Pause (gemessene Dauer 20 s → Pause 60 s), B (eine ohne Suche, eine mit Suche
// innerhalb der Frist) gelingt. Jede Änderung erscheint in B, während A noch in ihrer Pause liegt (kein zusätzliches Warten
// für B); B läuft je Änderung, ohne Protokolleintrag; A läuft in dieser Zeit genau einmal.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn healthy_views_stay_current_while_another_is_suspended() {
    let _s = SERIAL.lock().await;
    let env = setup(true).await;
    let from = log_len();
    let a = env.open(spec(simple("site.test"))).await;
    let b = env.open(spec(Value::Null)).await;
    let c = env.open(spec(simple("/neu/"))).await;
    let (ia, ib, ic) = (view_id(&a), view_id(&b), view_id(&c));
    env.probe.fail(&ia, Duration::from_secs(20));
    let (tb, tc) = (b["total"].as_u64().unwrap(), c["total"].as_u64().unwrap());
    for k in 0..4u64 {
        env.insert(60 + k as i64, &format!("/neu/{k}"));
        env.refresh().await;
        assert!(
            env.wait_total(&ib, tb + k + 1, Duration::from_secs(15))
                .await,
            "B (ohne Suche) nach Änderung {k}: {:?}",
            env.announced(&ib)
        );
        assert!(
            env.wait_total(&ic, tc + k + 1, Duration::from_secs(15))
                .await,
            "C (Suche in der Frist) nach Änderung {k}: {:?}",
            env.announced(&ic)
        );
        assert_eq!(
            env.probe.runs(&ia).len(),
            1,
            "A liegt in ihrer Pause (60 s), während B und C aktuell bleiben"
        );
    }
    assert!(env.probe.runs(&ib).len() >= 4, "B läuft je Änderung");
    assert!(env.probe.runs(&ic).len() >= 4, "C läuft je Änderung");
    let lines = log_since(from);
    assert_eq!(entries(&lines, SUSPENDED, &ia).len(), 1);
    for v in [&ib, &ic] {
        assert!(
            entries(&lines, SUSPENDED, v).is_empty(),
            "keine Warnung für {v}"
        );
        assert!(entries(&lines, RESUMED, v).is_empty());
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Neue Abfrage, Schließen, Beenden während der Pause

// spec: UI-018
// spec: UI-011
// acceptance: independent
// Während A in einer langen Pause liegt (60 s), ändert der Nutzer den Suchausdruck: die neue Abfrage wirkt sofort (Stand
// wie eine frisch geöffnete Ansicht), und eine danach eintreffende Änderung erscheint, ohne die Pause der alten Abfrage
// abzuwarten (Wartepunkt 20 s ≪ 60 s).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn new_query_during_pause_is_not_held_by_the_old_pause() {
    let _s = SERIAL.lock().await;
    let env = setup(true).await;
    let a = env.open(spec(simple("site.test"))).await;
    let id = view_id(&a);
    env.probe.fail(&id, Duration::from_secs(20));
    env.insert(30, "/x/a");
    env.refresh().await;
    wait_for("erster gescheiterter Lauf", Duration::from_secs(15), || {
        env.probe.runs(&id).len() == 1
    })
    .await;
    env.probe.heal(&id);
    let updated = env
        .call(
            "view.update",
            json!({"viewId": id, "spec": spec(simple("blog"))}),
        )
        .await;
    let fresh = env.open(spec(simple("blog"))).await;
    assert_eq!(
        updated["total"], fresh["total"],
        "neue Abfrage wirkt sofort"
    );
    env.call("view.close", json!({"viewId": fresh["viewId"]}))
        .await;
    let want = updated["total"].as_u64().unwrap() + 1;
    env.insert(31, "/blog/neu");
    env.refresh().await;
    let shown = env.wait_total(&id, want, Duration::from_secs(20)).await;
    assert!(
        shown,
        "Änderung nach der neuen Abfrage wartet auf die Pause der alten (60 s): angekündigt {:?}, Läufe {}",
        env.announced(&id),
        env.probe.runs(&id).len()
    );
}

// spec: UI-018
// acceptance: independent
// Ansicht während der Pause schließen: die wartende Aufgabe endet (Zahl der lebenden Aufgaben der Laufzeit zurück auf den
// Stand vor dem Fehlschlag), kein weiterer Lauf trotz neuer Änderungen, keine Warnung danach.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn closing_the_view_during_pause_ends_it() {
    let _s = SERIAL.lock().await;
    let env = setup(true).await;
    let a = env.open(spec(simple("site.test"))).await;
    let id = view_id(&a);
    env.insert(29, "/vorher");
    env.refresh().await;
    wait_for("Lauf vor dem Fehlschlag", Duration::from_secs(15), || {
        env.probe.runs(&id).len() == 1
    })
    .await;
    idle(Duration::from_millis(500)).await;
    let baseline = alive_tasks();
    env.probe.fail(&id, Duration::from_secs(20));
    env.insert(30, "/eins");
    env.refresh().await;
    wait_for("gescheiterter Lauf", Duration::from_secs(15), || {
        env.probe.runs(&id).len() == 2
    })
    .await;
    let during = alive_tasks();
    env.call("view.close", json!({"viewId": id})).await;
    let after_close = log_len();
    let start = Instant::now();
    while alive_tasks() > baseline {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "hängende Aufgabe nach dem Schließen: lebend {} (vor dem Fehlschlag {baseline}, in der Pause {during})",
            alive_tasks()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    for k in 0..3 {
        env.insert(31 + k, &format!("/danach/{k}"));
        env.refresh().await;
    }
    idle(Duration::from_secs(3)).await;
    assert_eq!(
        env.probe.runs(&id).len(),
        2,
        "kein weiterer Lauf nach dem Schließen"
    );
    let lines = log_since(after_close);
    assert!(
        entries(&lines, SUSPENDED, &id).is_empty() && entries(&lines, RESUMED, &id).is_empty(),
        "kein Protokolleintrag nach dem Schließen: {lines:#?}"
    );
}

// spec: UI-018
// acceptance: independent
// Crawl schließen („Leeren“) während der Pause: keine hängende Aufgabe, kein weiterer Lauf, keine Warnung danach.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn closing_the_crawl_during_pause_ends_it() {
    let _s = SERIAL.lock().await;
    let env = setup(true).await;
    let a = env.open(spec(simple("site.test"))).await;
    let id = view_id(&a);
    idle(Duration::from_millis(500)).await;
    let baseline = alive_tasks();
    env.probe.fail(&id, Duration::from_secs(20));
    env.insert(30, "/eins");
    env.refresh().await;
    wait_for("gescheiterter Lauf", Duration::from_secs(15), || {
        env.probe.runs(&id).len() == 1
    })
    .await;
    env.call("crawl.clear", Value::Null).await;
    let after_close = log_len();
    let start = Instant::now();
    while alive_tasks() > baseline {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "hängende Aufgabe nach dem Schließen des Crawls: lebend {} (vorher {baseline})",
            alive_tasks()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    env.insert(31, "/danach");
    idle(Duration::from_secs(3)).await;
    assert_eq!(env.probe.runs(&id).len(), 1, "kein weiterer Lauf");
    let lines = log_since(after_close);
    assert!(
        entries(&lines, SUSPENDED, &id).is_empty() && entries(&lines, RESUMED, &id).is_empty(),
        "{lines:#?}"
    );
}

// spec: UI-018
// acceptance: independent
// Beenden der App-Schicht während der Pause (60 s): `quit::confirm` kehrt zurück, ohne die Pause abzuwarten (Wartepunkt
// 20 s), und die App wird danach abgebaut.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quitting_during_pause_returns_promptly() {
    let _s = SERIAL.lock().await;
    let env = setup(true).await;
    let a = env.open(spec(simple("site.test"))).await;
    let id = view_id(&a);
    env.probe.fail(&id, Duration::from_secs(20));
    env.insert(30, "/eins");
    env.refresh().await;
    wait_for("gescheiterter Lauf", Duration::from_secs(15), || {
        env.probe.runs(&id).len() == 1
    })
    .await;
    let weak = env.fx.app.downgrade();
    let quit = tokio::time::timeout(
        Duration::from_secs(20),
        os_app::quit::confirm(&env.fx.app, true),
    )
    .await;
    assert!(quit.is_ok(), "Beenden wartet auf die Pause der Ansicht");
    quit.unwrap().expect("Beenden");
    let Env { fx, .. } = env;
    let Fx { app, .. } = fx;
    drop(app);
    let start = Instant::now();
    while weak.upgrade().is_some() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "App nach dem Beenden nicht abgebaut"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

//! Unabhängige Abnahme M4-V01b (os-app): KI-Filter `Title Not Matching Content (AI)` und `Meta Description Not Matching
//! Content (AI)` im Standard-Geltungsbereich der Vorschläge (08 AI-070, Nachtrag 29.11.2026, K4-61; AI-071, AI-072),
//! Schwellwert `true_at` nach AI-037 (Standard 0,5; AI-030, Nachtrag K4-45: `thresholds` optional), Quelle des
//! Schwellwerts (aktive Definition, nicht die Kopie in `ai_questions`; AI-031, Nachtrag K4-63: bei gleicher `id` gewinnt
//! die Systemfrage), Pflichtfelder der Systemfragen AI-054/AI-055.
//!
//! Öffentlicher Weg: Crawl der Fixture-Site `tests/fixtures/ai/v01b-acceptance/site/` (Host `ai.test`, |G| = 22,
//! |S| = 20; Tabelle in der `scenario.toml`), KI-Lauf `ai.decisionsRun` gegen den ai-mock mit den **mitgelieferten**
//! Systemfragen (nur über ihre `id` aktiv) und den Antworten aus `tests/fixtures/ai/v01b-acceptance/mock-answers/`
//! (Antworten der Engine, keine von Hand eingesetzten), danach `ai.suggestPlan` (Voranschlag) bzw. `ai.suggestRun`.
//! Wo der öffentliche Weg einen Zustand nicht erreicht (Fehlerstatus mit gespeicherter Antwort, Antwort an einer URL
//! außerhalb von S, Schwellwert in der Kopie in `ai_questions`), wird eine vom Lauf geschriebene Antwortzeile in der
//! geschlossenen Crawl-Datei umgesetzt und die Datei wieder geöffnet; das ist im Test jeweils benannt.
//!
//! Erwartungen ausschließlich aus der Spec; der Produktivcode wurde nur gelesen, um die Commands und Tabellen zu finden.
//! Technik (Einwilligung, Crawl, Commands, Crawl-Datei lesen): `acceptance_d05_support`.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_d05_support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acceptance_d05_support::{
    call, close, crawl_path, crawl_to_end, grant_consent, open, outcome, profile, repo_file, ro,
    serial, status_of, try_call, ALL_FIELDS, START, TEST_KEY,
};
use os_ai::policy::{ConsentGate, ConsentKey, FieldSet};
use os_ai::run::{FileConsentStore, CONSENT_FILE};
use os_app::{App, AppConfig};
use os_fetch::secrets::MemorySecretStore;
use os_model::budget::MicroUsd;
use os_model::config::ProviderEndpoint;
use os_model::settings::AppSettings;
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};
use os_testsite::mocks::ai::{AiMock, RequestRecord};
use os_testsite::mocks::MockServer;
use os_testsite::{SiteOptions, TestSite};
use serde_json::{json, Value};

const HOST: &str = "http://ai.test";
const TITLE_Q: &str = "title-matches-content";
const META_Q: &str = "meta-description-matches-content";
const FIXTURE: &str = "tests/fixtures/ai/v01b-acceptance";

/// Title-Problemfilter ohne KI (ONPAGE): `/t-long-low` (Over 60 Characters), `/t-short` (Below 30 Characters).
const TITLE_ONPAGE: [&str; 2] = ["/t-long-low", "/t-short"];
/// Meta-Description-Problemfilter ohne KI: `/m-short` (Below 70 Characters).
const META_ONPAGE: [&str; 1] = ["/m-short"];
/// `title-matches-content` nach AI-037 `false` (p < 0,5) und in S: 0,08; 0,4999; 0,4 (unsicher); `/t-long-low` 0,08
/// steht zusätzlich in einem Problemfilter.
const TITLE_FALSE: [&str; 4] = ["/t-low", "/t-below", "/t-unsure-false", "/t-long-low"];
/// `meta-description-matches-content` nach AI-037 `false` und in S: 0,08; 0,4999.
const META_FALSE: [&str; 2] = ["/m-low", "/m-below"];

fn addr(path: &str) -> String {
    format!("{HOST}{path}")
}

fn set(paths: &[&[&str]]) -> BTreeSet<String> {
    paths
        .iter()
        .flat_map(|p| p.iter())
        .map(|p| addr(p))
        .collect()
}

fn read_json(rel: &str) -> Value {
    let p = repo_file(rel);
    serde_json::from_str(
        &std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

// ---------------------------------------------------------------------------------------------------------------
// ai-mock mit den Antworten der Abnahme (eigener Ordner, nicht `mock-answers.d`)

struct V01bMock {
    mock: AiMock,
    server: MockServer,
}

impl V01bMock {
    async fn start() -> V01bMock {
        let mock = AiMock::from_fragments(repo_file(&format!("{FIXTURE}/mock-answers")))
            .expect("ai-mock mit den V01b-Antworten");
        let server = MockServer::start(mock.registrations())
            .await
            .expect("ai-mock startet");
        V01bMock { mock, server }
    }

    fn openai_base(&self) -> String {
        format!("{}/v1", self.server.base_url("openai"))
    }

    fn posts(&self, suffix: &str) -> Vec<RequestRecord> {
        self.mock
            .requests()
            .into_iter()
            .filter(|r| r.method == "POST" && r.path.ends_with(suffix))
            .collect()
    }

    /// Vorschlags-Requests (OpenAI Responses) für die Seite mit `MOCK-ID:<id>` (genauer Treffer der Kennung).
    fn responses_for(&self, mock_id: &str) -> usize {
        let needle = format!("MOCK-ID:{mock_id}");
        self.posts("/responses")
            .iter()
            .filter(|r| {
                r.body.match_indices(&needle).any(|(i, _)| {
                    !r.body[i + needle.len()..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_')
                })
            })
            .count()
    }
}

/// App mit eigenem Ordner: Schalter „KI (Vorschau)“ nach `preview`, OpenAI auf den ai-mock, Testschlüssel nur im
/// Arbeitsspeicher, Einwilligung (AI-018, hier Vorbedingung) für Entscheidungen und Vorschläge.
fn app_home(mock: &V01bMock, preview: bool) -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set("ai.openai", TEST_KEY);
    let config = AppConfig::new(dir.path());
    let mut s = AppSettings::default();
    s.general.language = os_model::UiLanguage::De;
    s.ai_app.preview_enabled = preview;
    s.ai_app.confirmation_threshold = MicroUsd(1_000_000);
    s.ai_app.provider_endpoints.insert(
        "openai".into(),
        ProviderEndpoint {
            base_url: Some(mock.openai_base()),
            concurrent_requests: 1,
            ..ProviderEndpoint::default()
        },
    );
    s.save(&config.paths.settings).unwrap();
    grant_consent(&config.paths.settings);
    let gate = ConsentGate::with_store(Arc::new(FileConsentStore::new(
        config.paths.settings.join(CONSENT_FILE),
    )))
    .unwrap();
    let fields = FieldSet::from_ids(ALL_FIELDS.iter().copied()).unwrap();
    for task in ["suggest-title", "suggest-meta"] {
        gate.grant(ConsentKey::new("openai", task, fields.clone()), 1, None)
            .unwrap();
    }
    let app = App::new(AppConfig::new(dir.path()).with_secrets(secrets)).expect("App startet");
    (dir, app)
}

async fn site() -> TestSite {
    TestSite::start_dir_with(
        repo_file(&format!("{FIXTURE}/site")),
        SiteOptions {
            port: 0,
            log_requests: true,
        },
    )
    .await
    .expect("V01b-Site startet")
}

/// Profil: KI an, Systemfragen AI-054/AI-055 nur über ihre `id` aktiv (K4-63), weitere Profilfragen `extra` (aktiv nach
/// `extra_active`), keine automatische Ausführung während des Crawls.
fn cfg(site: &TestSite, extra: Vec<Value>, extra_active: &[&str]) -> CrawlConfig {
    let mut c = profile(site, &[]);
    c.ai.enabled = true;
    c.ai.questions = extra;
    c.ai.active_questions = [TITLE_Q, META_Q]
        .iter()
        .chain(extra_active.iter())
        .map(|s| s.to_string())
        .collect();
    c.ai.auto_run.0 = false;
    c
}

struct Crawled {
    _dir: tempfile::TempDir,
    app: App,
    path: PathBuf,
    /// Adresse → URL-ID.
    ids: BTreeMap<String, i64>,
}

impl Crawled {
    fn id(&self, path: &str) -> i64 {
        *self
            .ids
            .get(&addr(path))
            .unwrap_or_else(|| panic!("{path} nicht gecrawlt: {:?}", self.ids.keys()))
    }
}

/// Profil speichern, Crawl bis „Fertig“.
async fn crawl(mock: &V01bMock, c: &CrawlConfig, preview: bool) -> Crawled {
    let (dir, app) = app_home(mock, preview);
    c.save_default(&app.config().paths.settings).unwrap();
    crawl_to_end(&app, START).await;
    let path = crawl_path(&app);
    let ids = url_ids(&path);
    let pages = ids.keys().filter(|a| !a.ends_with("/robots.txt")).count();
    assert_eq!(pages, 22, "|G| = 22: {:?}", ids.keys());
    Crawled {
        _dir: dir,
        app,
        path,
        ids,
    }
}

fn url_ids(path: &Path) -> BTreeMap<String, i64> {
    let f = ro(path);
    let mut stmt = f.conn().prepare("SELECT address, id FROM urls").unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .unwrap()
        .collect::<Result<BTreeMap<_, _>, _>>()
        .unwrap();
    rows
}

/// „KI-Analyse starten“ (bestätigt), eingeschränkt auf `tasks` (leer = alle aktiven Fragen).
async fn decisions(app: &App, tasks: &[&str]) -> Value {
    outcome(
        app,
        "ai.decisionsRun",
        json!({ "confirmed": true, "tasks": tasks }),
    )
    .await
    .expect("KI-Lauf")
}

/// Voranschlag (`ai.suggestPlan`) mit Standard-Geltungsbereich: Adressen je Element (`title`, `meta_description`); jede
/// URL höchstens einmal (AI-070).
async fn plan(c: &Crawled) -> BTreeMap<String, BTreeSet<String>> {
    let v = outcome(
        &c.app,
        "ai.suggestPlan",
        json!({ "elements": ["title", "meta_description"], "scope": { "kind": "default" } }),
    )
    .await
    .expect("ai.suggestPlan");
    scopes_of(c, &v)
}

fn scopes_of(c: &Crawled, v: &Value) -> BTreeMap<String, BTreeSet<String>> {
    let by_id: BTreeMap<i64, String> = c.ids.iter().map(|(a, i)| (*i, a.clone())).collect();
    let mut out = BTreeMap::new();
    for e in v["elements"].as_array().expect("elements") {
        let ids: Vec<i64> = e["urlIds"]
            .as_array()
            .expect("urlIds")
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect();
        let unique: BTreeSet<i64> = ids.iter().copied().collect();
        assert_eq!(unique.len(), ids.len(), "jede URL höchstens einmal: {e}");
        assert_eq!(e["entries"].as_u64(), Some(ids.len() as u64), "{e}");
        out.insert(
            e["element"].as_str().unwrap().to_string(),
            unique.iter().map(|i| by_id[i].clone()).collect(),
        );
    }
    out
}

fn title(s: &BTreeMap<String, BTreeSet<String>>) -> &BTreeSet<String> {
    s.get("title").expect("Element title im Voranschlag")
}

fn meta(s: &BTreeMap<String, BTreeSet<String>>) -> &BTreeSet<String> {
    s.get("meta_description")
        .expect("Element meta_description im Voranschlag")
}

fn status(c: &Crawled, path: &str, q: &str) -> Option<String> {
    status_of(&c.path, &addr(path), q)
}

/// Schreibt in die geschlossene Crawl-Datei (Zustand, den der öffentliche Weg nicht erreicht) und öffnet sie wieder.
async fn rewrite(c: &Crawled, sql: &str) {
    close(&c.app).await;
    {
        let f = CrawlFile::open(&c.path, OpenMode::ReadWrite).expect("Crawl-Datei schreibend");
        f.conn()
            .execute_batch(sql)
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }
    open(&c.app, &c.path).await;
}

/// SQL: Die vom Lauf geschriebene Antwortzeile von `src` (Frage `q`) wird mit Status `status` auch die Zeile von
/// `target` (gleiche Frage, Version, Antwort).
fn copy_answer(c: &Crawled, q: &str, src: &str, target: &str, status: &str) -> String {
    format!(
        "INSERT OR REPLACE INTO ai_answers (url_id, question_id, question_version, params_hash, params_json, \
         answer_json, raw_confidence, source, model, status, request_id) \
         SELECT {}, question_id, question_version, params_hash, params_json, answer_json, raw_confidence, source, \
         model, '{status}', NULL FROM ai_answers WHERE url_id = {} AND question_id = '{q}';",
        c.id(target),
        c.id(src)
    )
}

fn answer_json(c: &Crawled, path: &str, q: &str) -> Value {
    let f = ro(&c.path);
    let s: String = f
        .conn()
        .query_row(
            &format!(
                "SELECT answer_json FROM ai_answers WHERE url_id = {} AND question_id = ?1",
                c.id(path)
            ),
            [q],
            |r| r.get(0),
        )
        .unwrap_or_else(|e| panic!("Antwort {q} {path}: {e}"));
    serde_json::from_str(&s).unwrap()
}

/// Vorbedingung: Antworten der Engine für die Seiten der Tabelle (Status je Seite).
fn assert_run_statuses(c: &Crawled) {
    for p in [
        "/t-low",
        "/t-edge",
        "/t-below",
        "/t-unsure-false",
        "/t-unsure-true",
        "/t-long-low",
        "/c1",
    ] {
        assert_eq!(
            status(c, p, TITLE_Q).as_deref(),
            Some("Success"),
            "Vorbedingung {TITLE_Q} {p}"
        );
    }
    for p in ["/m-low", "/m-edge", "/m-below", "/c1"] {
        assert_eq!(
            status(c, p, META_Q).as_deref(),
            Some("Success"),
            "Vorbedingung {META_Q} {p}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Punkt 1: `false` nach AI-037 → im Standard-Geltungsbereich; `true` nicht; Grenzfall genau auf dem Schwellwert

// spec: AI-070 [M4]
// spec: AI-071 [M4]
// spec: AI-037 [M4]
// spec: AI-030 [M4]
// spec: AI-054 [M4]
// acceptance: independent
// Kriterien (AI-070, Nachtrag 29.11.2026, K4-61): „Lauf der Bibliotheksfragen AI-054 und AI-055 gegen den ai-mock,
// danach Title-Vorschläge mit Standard-Geltungsbereich: Die Seite mit unpassendem Title (Wahrscheinlichkeit 0,08) liegt
// im Geltungsbereich“ – hier ohne jeden anderen Problemfilter (`/t-low`); „Eine Antwort mit Wahrscheinlichkeit 0,50 bei
// `true_at` 0,5 bringt die URL nicht in den Geltungsbereich, 0,4999 schon.“ „`Uncertain` ändert daran nichts“: 0,4
// (unsicher, `false`) liegt darin, 0,6 (unsicher, `true`) nicht. Die Systemfrage hat keine `thresholds` → Standard 0,5
// (AI-030, Nachtrag K4-45). Eine URL in einem Problemfilter und mit `false` steht genau einmal darin.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn title_false_answer_enters_default_scope_edge_and_true_do_not() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let c = crawl(&mock, &cfg(&site, Vec::new(), &[]), true).await;
    decisions(&c.app, &[]).await;
    assert_run_statuses(&c);
    // Die Antwort steht in der Form der Engine in der Crawl-Datei (kein von Hand eingesetzter Wert).
    let a = answer_json(&c, "/t-low", TITLE_Q);
    assert_eq!(a["probability"].as_f64(), Some(0.08), "{a}");
    assert_eq!(
        answer_json(&c, "/t-edge", TITLE_Q)["probability"].as_f64(),
        Some(0.5)
    );

    let s = plan(&c).await;
    let want = set(&[&TITLE_ONPAGE, &TITLE_FALSE]);
    assert_eq!(title(&s), &want, "Title: Problemfilter ∪ AI-054 `false`");
    for p in ["/t-low", "/t-below", "/t-unsure-false"] {
        assert!(title(&s).contains(&addr(p)), "{p} im Geltungsbereich");
    }
    for p in ["/t-edge", "/t-unsure-true", "/", "/c1", "/m-low"] {
        assert!(
            !title(&s).contains(&addr(p)),
            "{p} nicht im Geltungsbereich"
        );
    }
}

// spec: AI-072 [M4]
// spec: AI-070 [M4]
// spec: AI-037 [M4]
// spec: AI-055 [M4]
// acceptance: independent
// „Dasselbe für die Seite mit unpassender Meta Description und die Meta-Description-Vorschläge“ (K4-61): 0,08 und 0,4999
// im Geltungsbereich, 0,5 nicht; Standard-Geltungsbereich AI-072 = Problemfilter ∪ `Meta Description Not Matching
// Content (AI)`. Punkt 4: Die Meta-Description-Frage wirkt nur auf Meta Description, die Title-Frage nur auf Title.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn meta_false_answer_enters_meta_scope_only_and_elements_stay_separate() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let c = crawl(&mock, &cfg(&site, Vec::new(), &[]), true).await;
    decisions(&c.app, &[]).await;
    assert_run_statuses(&c);
    let s = plan(&c).await;
    assert_eq!(
        meta(&s),
        &set(&[&META_ONPAGE, &META_FALSE]),
        "Meta Description: Problemfilter ∪ AI-055 `false`"
    );
    assert!(!meta(&s).contains(&addr("/m-edge")), "0,5 nicht");
    for p in TITLE_FALSE {
        if !META_ONPAGE.contains(&p) {
            assert!(
                !meta(&s).contains(&addr(p)),
                "Title-Frage wirkt nicht auf Meta: {p}"
            );
        }
    }
    for p in META_FALSE {
        assert!(
            !title(&s).contains(&addr(p)),
            "Meta-Frage wirkt nicht auf Title: {p}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Punkt 2: nur Antworten mit `Success` / `Success (cached)` zählen

// spec: AI-070 [M4]
// spec: AI-038 [M4]
// spec: AI-020 [M4]
// acceptance: independent
// K4-61: „… deren Antwort … den Status `Success` oder `Success (cached)` hat und nach AI-037 `false` ist“. Vom Lauf:
// `/t-refusal` (`Refusal`) und `/t-invalid` (Mock-Wahrscheinlichkeit 1,7 → Fehlerstatus) tragen nichts bei. Dazu wird
// die vom Lauf geschriebene `false`-Antwort von `/t-low` (0,08) bei `/c1` … `/c6` mit je einem anderen Status
// eingesetzt (die Engine schreibt bei diesen Status keine solche Antwort; Zustand über die Crawl-Datei): nur
// `Success (cached)` bringt die URL hinein, `Refusal`, `Error: 500 …`, `Error: Invalid output`, `Skipped (empty input)`,
// `Pending` nicht.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_success_answers_count() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let c = crawl(&mock, &cfg(&site, Vec::new(), &[]), true).await;
    decisions(&c.app, &[]).await;
    assert_run_statuses(&c);
    assert_eq!(
        status(&c, "/t-refusal", TITLE_Q).as_deref(),
        Some("Refusal"),
        "Vorbedingung"
    );
    let invalid = status(&c, "/t-invalid", TITLE_Q).unwrap_or_default();
    assert!(invalid.starts_with("Error"), "Vorbedingung: {invalid}");

    let variants = [
        ("/c1", "Refusal"),
        ("/c2", "Error: 500 Internal Server Error"),
        ("/c3", "Error: Invalid output"),
        ("/c4", "Skipped (empty input)"),
        ("/c5", "Pending"),
        ("/c6", "Success (cached)"),
    ];
    let sql: String = variants
        .iter()
        .flat_map(|(p, st)| {
            [
                copy_answer(&c, TITLE_Q, "/t-low", p, st),
                copy_answer(&c, META_Q, "/m-low", p, st),
            ]
        })
        .collect();
    rewrite(&c, &sql).await;
    for (p, st) in variants {
        assert_eq!(status(&c, p, TITLE_Q).as_deref(), Some(st), "Aufbau {p}");
    }

    let s = plan(&c).await;
    let want_title = set(&[&TITLE_ONPAGE, &TITLE_FALSE, &["/c6"]]);
    let want_meta = set(&[&META_ONPAGE, &META_FALSE, &["/c6"]]);
    assert_eq!(title(&s), &want_title, "Title");
    assert_eq!(meta(&s), &want_meta, "Meta Description");
    for p in [
        "/t-refusal",
        "/t-invalid",
        "/c1",
        "/c2",
        "/c3",
        "/c4",
        "/c5",
    ] {
        assert!(!title(&s).contains(&addr(p)), "{p}");
    }
}

// spec: AI-070 [M4]
// spec: AI-054 [M4]
// spec: AI-055 [M4]
// spec: AI-030 [M4]
// acceptance: independent
// Pflichtfelder (AI-054/AI-055, Nachträge K4-62): Seite ohne Antwort mit Erfolg trägt nichts bei – hier: Lauf nur mit
// der Title-Frage (`tasks`); für Meta Description gibt es keine Antwort, ihr Geltungsbereich bleibt der bisherige
// (Punkt 4: „ohne KI-Lauf … ändert sich nichts“, je Element). Die Title-Frage wirkt im selben Plan.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn element_without_answers_keeps_its_previous_scope() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let c = crawl(&mock, &cfg(&site, Vec::new(), &[]), true).await;
    decisions(&c.app, &[TITLE_Q]).await;
    assert_eq!(status(&c, "/m-low", META_Q), None, "keine Meta-Antwort");
    let s = plan(&c).await;
    assert_eq!(meta(&s), &set(&[&META_ONPAGE]), "Meta unverändert");
    assert_eq!(title(&s), &set(&[&TITLE_ONPAGE, &TITLE_FALSE]), "Title");
}

// ---------------------------------------------------------------------------------------------------------------
// Punkt 3: Grundmenge der Vorschläge (S)

// spec: AI-070 [M4]
// spec: AI-072 [M4]
// acceptance: independent
// Der Geltungsbereich bleibt in S (interne, indexierbare HTML-200-URLs; 08 Konventionen). Die Systemfragen haben den
// Standard-Geltungsbereich, eine URL außerhalb von S erhält vom Lauf `Skipped (scope)`; die `false`-Antwort von
// `/t-low` bzw. `/m-low` (0,08) wird bei `/noindex-low` (noindex) und `/gone` (404) mit `Success` eingesetzt (Zustand
// über die Crawl-Datei) → beide bleiben außerhalb, `/t-low` und `/m-low` darin.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn false_answers_outside_s_stay_outside() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let c = crawl(&mock, &cfg(&site, Vec::new(), &[]), true).await;
    decisions(&c.app, &[]).await;
    for p in ["/noindex-low", "/gone"] {
        for q in [TITLE_Q, META_Q] {
            assert_eq!(
                status(&c, p, q).as_deref(),
                Some("Skipped (scope)"),
                "Vorbedingung {q} {p}"
            );
        }
    }
    let sql: String = ["/noindex-low", "/gone"]
        .iter()
        .flat_map(|p| {
            [
                copy_answer(&c, TITLE_Q, "/t-low", p, "Success"),
                copy_answer(&c, META_Q, "/m-low", p, "Success"),
            ]
        })
        .collect();
    rewrite(&c, &sql).await;
    let s = plan(&c).await;
    assert_eq!(title(&s), &set(&[&TITLE_ONPAGE, &TITLE_FALSE]), "Title");
    assert_eq!(meta(&s), &set(&[&META_ONPAGE, &META_FALSE]), "Meta");
}

// ---------------------------------------------------------------------------------------------------------------
// Punkt 4: ohne KI-Lauf bzw. mit Schalter aus

// spec: AI-070 [M4]
// spec: AI-072 [M4]
// spec: UI-004 [M4]
// acceptance: independent
// Schalter „KI (Vorschau)“ aus: kein KI-Lauf möglich (kein Request), keine Antworten; nach dem Einschalten ohne KI-Lauf
// ist der Standard-Geltungsbereich genau die Vereinigung der Problemfilter (AI-070/AI-072), ohne KI-Teil.
// Regressionswächter (gegen den Stand vor dem Paket ebenfalls grün).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_preview_off_scope_is_the_onpage_union() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let c = crawl(&mock, &cfg(&site, Vec::new(), &[]), false).await;
    let r = outcome(&c.app, "ai.decisionsRun", json!({ "confirmed": true })).await;
    assert!(r.is_err(), "Schalter aus: kein KI-Lauf: {r:?}");
    let r = try_call(&c.app, "ai.suggestPlan", json!({})).await;
    assert!(r.is_err(), "Schalter aus: kein Voranschlag: {r:?}");
    assert!(mock.posts("/decisions").is_empty(), "kein Request");
    assert_eq!(status(&c, "/t-low", TITLE_Q), None);

    call(
        &c.app,
        "settings.set",
        json!({ "patch": { "aiApp": { "previewEnabled": true } } }),
    )
    .await;
    let s = plan(&c).await;
    assert_eq!(title(&s), &set(&[&TITLE_ONPAGE]), "Title ohne KI-Lauf");
    assert_eq!(meta(&s), &set(&[&META_ONPAGE]), "Meta ohne KI-Lauf");
}

// spec: AI-070 [M4]
// spec: AI-072 [M4]
// acceptance: independent
// Schalter an, Crawl ohne KI-Lauf (keine automatische Ausführung): Standard-Geltungsbereich = Vereinigung der
// Problemfilter; derselbe Crawl nach „KI-Analyse starten“ → zusätzlich die `false`-Seiten beider Fragen.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ai_part_appears_only_after_an_ai_run() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let c = crawl(&mock, &cfg(&site, Vec::new(), &[]), true).await;
    let s = plan(&c).await;
    assert_eq!(title(&s), &set(&[&TITLE_ONPAGE]), "Title ohne KI-Lauf");
    assert_eq!(meta(&s), &set(&[&META_ONPAGE]), "Meta ohne KI-Lauf");
    assert!(mock.posts("/decisions").is_empty(), "kein Request");

    decisions(&c.app, &[]).await;
    let s = plan(&c).await;
    assert_eq!(
        title(&s),
        &set(&[&TITLE_ONPAGE, &TITLE_FALSE]),
        "Title nach KI-Lauf"
    );
    assert_eq!(
        meta(&s),
        &set(&[&META_ONPAGE, &META_FALSE]),
        "Meta nach KI-Lauf"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Punkt 5: Voranschlag = Lauf; übernommene URLs bleiben ausgenommen

fn run_entries(c: &Crawled, element: &str) -> BTreeSet<String> {
    let f = ro(&c.path);
    let mut stmt = f
        .conn()
        .prepare(
            "SELECT DISTINCT u.address FROM ai_suggestions s JOIN urls u ON u.id = s.url_id \
             WHERE s.element = ?1 AND s.candidate = 0",
        )
        .unwrap();
    let rows = stmt
        .query_map([element], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<BTreeSet<_>, _>>()
        .unwrap();
    rows
}

fn review_status(c: &Crawled, path: &str, element: &str) -> Option<String> {
    ro(&c.path)
        .conn()
        .query_row(
            &format!(
                "SELECT review_status FROM ai_suggestions WHERE url_id = {} AND element = ?1 AND candidate = 0",
                c.id(path)
            ),
            [element],
            |r| r.get::<_, String>(0),
        )
        .ok()
}

// spec: AI-070 [M4]
// spec: AI-071 [M4]
// spec: AI-072 [M4]
// acceptance: independent
// Voranschlag und bestätigter Lauf (`ai.suggestRun`) haben dieselben Einträge je Element, einschließlich der Seiten aus
// den KI-Filtern. AI-071, Nachtrag K4-33 (ergänzt 28.11.2026): Nach „Übernehmen“ bei `/t-low` (Title) ist `/t-low` kein
// Eintrag mehr – weder im Voranschlag noch im Lauf (kein Request, `Review Status` bleibt), obwohl ihre Antwort weiter
// `false` ist.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn plan_and_run_match_and_accepted_url_stays_out() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let c = crawl(&mock, &cfg(&site, Vec::new(), &[]), true).await;
    decisions(&c.app, &[]).await;
    let planned = plan(&c).await;
    assert!(title(&planned).contains(&addr("/t-low")));
    assert!(meta(&planned).contains(&addr("/m-low")));
    outcome(
        &c.app,
        "ai.suggestRun",
        json!({ "confirmed": true, "elements": ["title", "meta_description"], "scope": { "kind": "default" } }),
    )
    .await
    .expect("Vorschlagslauf");
    assert_eq!(
        &run_entries(&c, "title"),
        title(&planned),
        "Title: Lauf = Voranschlag"
    );
    assert_eq!(
        &run_entries(&c, "meta_description"),
        meta(&planned),
        "Meta Description: Lauf = Voranschlag"
    );
    assert_eq!(
        mock.responses_for("v01b-t-low"),
        1,
        "ein Request für /t-low"
    );

    call(
        &c.app,
        "ai.suggestReview",
        json!({ "urlIds": [c.id("/t-low")], "element": "title", "action": "accept" }),
    )
    .await;
    assert_eq!(
        review_status(&c, "/t-low", "title").as_deref(),
        Some("accepted"),
        "Vorbedingung: übernommen"
    );
    let again = plan(&c).await;
    let mut want = title(&planned).clone();
    want.remove(&addr("/t-low"));
    assert_eq!(title(&again), &want, "übernommene URL nicht im Voranschlag");
    assert_eq!(meta(&again), meta(&planned));

    outcome(
        &c.app,
        "ai.suggestRun",
        json!({ "confirmed": true, "elements": ["title"], "scope": { "kind": "default" } }),
    )
    .await
    .expect("zweiter Vorschlagslauf");
    assert_eq!(
        mock.responses_for("v01b-t-low"),
        1,
        "kein weiterer Request für /t-low"
    );
    assert_eq!(
        review_status(&c, "/t-low", "title").as_deref(),
        Some("accepted")
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Punkt 6: Quelle des Schwellwerts

// spec: AI-070 [M4]
// spec: AI-031 [M4]
// spec: AI-037 [M4]
// acceptance: independent
// „Maßgeblich ist der Schwellwert der aktiven Frage“ (K4-61); „bei gleicher `id` gewinnt die Systemfrage: Ein
// Profileintrag in `ai.questions` mit der `id` einer Systemfrage wird nicht verwendet“ (AI-031, K4-63). Profil mit
// (a) Einträgen `title-matches-content` (`true_at` 0,05) und `meta-description-matches-content` (`true_at` 0,99) – nicht
// verwendet, es gilt der Standard 0,5 der Systemfragen; (b) einer aktiven Benutzerfrage mit eigener `id`
// (`v01b-title-strict`, `true_at` 0,05, Mock-Antwort 0,01 auf jeder Seite, also überall `false`) – sie wirkt nicht auf
// den Filter der Systemfrage. Ergebnis wie ohne diese Einträge.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn profile_entries_and_user_question_do_not_change_the_system_filter() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let extra = vec![
        read_json(&format!(
            "{FIXTURE}/profile/title-matches-content-true-at-0.05.json"
        )),
        read_json(&format!(
            "{FIXTURE}/profile/meta-description-matches-content-true-at-0.99.json"
        )),
        read_json(&format!(
            "{FIXTURE}/questions/v01b-title-strict.question.json"
        )),
    ];
    let c = crawl(&mock, &cfg(&site, extra, &["v01b-title-strict"]), true).await;
    decisions(&c.app, &[]).await;
    assert_run_statuses(&c);
    assert_eq!(
        status(&c, "/c1", "v01b-title-strict").as_deref(),
        Some("Success"),
        "Vorbedingung: Benutzerfrage gelaufen"
    );
    let s = plan(&c).await;
    assert_eq!(
        title(&s),
        &set(&[&TITLE_ONPAGE, &TITLE_FALSE]),
        "Title: true_at 0,5 der Systemfrage"
    );
    assert_eq!(
        meta(&s),
        &set(&[&META_ONPAGE, &META_FALSE]),
        "Meta: true_at 0,5 der Systemfrage"
    );
}

// spec: AI-070 [M4]
// spec: AI-031 [M4]
// acceptance: independent
// „… nicht die unveränderliche Kopie in `ai_questions`“ (K4-61). Die vom Lauf gespeicherte Kopie der Systemfragen erhält
// in der geschlossenen Crawl-Datei `thresholds.true_at` (Title 0,99, Meta Description 0,05; Version unverändert, wie bei
// einer Schwellwertänderung nach AI-031); der Geltungsbereich bleibt der mit 0,5 – `/c1` (0,95) kommt nicht hinein,
// `/m-low` (0,08) bleibt darin.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn thresholds_in_the_stored_copy_are_not_used() {
    let _s = serial().await;
    let site = site().await;
    let mock = V01bMock::start().await;
    let c = crawl(&mock, &cfg(&site, Vec::new(), &[]), true).await;
    decisions(&c.app, &[]).await;
    assert_run_statuses(&c);
    let mut sql = String::from("PRAGMA foreign_keys = OFF;");
    for (q, true_at) in [(TITLE_Q, 0.99), (META_Q, 0.05)] {
        let (version, def): (String, String) = ro(&c.path)
            .conn()
            .query_row(
                "SELECT version, definition_json FROM ai_questions WHERE id = ?1",
                [q],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap_or_else(|e| panic!("Kopie {q}: {e}"));
        let mut def: Value = serde_json::from_str(&def).unwrap();
        def["thresholds"] = json!({ "true_at": true_at });
        sql.push_str(&format!(
            "DELETE FROM ai_questions WHERE id = '{q}' AND version = '{version}'; \
             INSERT INTO ai_questions (id, version, definition_json) VALUES ('{q}', '{version}', '{}');",
            def.to_string().replace('\'', "''")
        ));
    }
    sql.push_str("PRAGMA foreign_keys = ON;");
    rewrite(&c, &sql).await;
    let stored: String = ro(&c.path)
        .conn()
        .query_row(
            "SELECT definition_json FROM ai_questions WHERE id = ?1",
            [TITLE_Q],
            |r| r.get(0),
        )
        .unwrap();
    assert!(stored.contains("0.99"), "Aufbau: {stored}");
    let s = plan(&c).await;
    assert_eq!(title(&s), &set(&[&TITLE_ONPAGE, &TITLE_FALSE]), "Title");
    assert_eq!(meta(&s), &set(&[&META_ONPAGE, &META_FALSE]), "Meta");
}

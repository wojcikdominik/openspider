//! Nachlauf der Dublettenprüfung (Stufe 2) nach 08 AI-071, Nachträge 28.11.2026 K4-32 (Zeitpunkt) und K4-33 (Umfang,
//! reservierte Werte, übernommene URLs außen vor), AI-076 („Zurücksetzen“ – nimmt wieder an Läufen teil) und AI-075
//! (Nachlauf nach einer Neuprüfung) – M4-N01 Auflage C13. Fixture `tests/fixtures/ai/suggest/` mit den Mock-Antworten aus
//! `tests/fixtures/ai/mock-answers.d/v01.json` (`/a/`: „Leichte Wanderschuhe für Damen und Herren“, „Wanderschuhe im Test:
//! die besten Modelle 2026“, „Wanderschuhe für jeden Weg – Ratgeber und Test“; `/b/`: „Leichte Wanderschuhe für Damen und
//! Herren“, „Rucksäcke für Wanderungen im großen Vergleich“, „Rucksack“), ai-mock über HTTP (Mock-Log), Szenario `hold`.
#[path = "suggest_support.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use os_ai::tasks::suggest::{
    self as sg, Checker, Element, ElementLimits, PageInput, ReviewAction, RuleSet, SuggestStore,
};
use os_model::budget::{BudgetLedger, BudgetLimits, MicroUsd};
use os_store::ai::suggestions::{self, ElementRecord, ReviewStatus};
use serde_json::json;
use support::*;

const LIGHT: &str = "Leichte Wanderschuhe für Damen und Herren";
const TEST: &str = "Wanderschuhe im Test: die besten Modelle 2026";
const EVERY: &str = "Wanderschuhe für jeden Weg – Ratgeber und Test";
const PACKS: &str = "Rucksäcke für Wanderungen im großen Vergleich";

fn dup(path: &str) -> String {
    format!("duplicate_candidate:{BASE}{path}")
}

fn only(paths: &[&str]) -> Vec<PageInput> {
    inputs(&pages(), &BTreeMap::new())
        .into_iter()
        .filter(|p| {
            paths
                .iter()
                .any(|path| p.address == format!("{BASE}{path}"))
        })
        .collect()
}

fn id_of(path: &str) -> i64 {
    pages().iter().position(|p| p.path == path).unwrap() as i64 + 1
}

fn record(kit: &Kit, path: &str) -> ElementRecord {
    kit.store
        .with(|f| suggestions::load(f.conn(), id_of(path), Element::Title.id()).unwrap())
        .unwrap()
}

fn first(r: &ElementRecord) -> &str {
    r.selected_candidate()
        .map(|c| c.value.as_str())
        .unwrap_or("")
}

fn violations_of<'a>(r: &'a ElementRecord, value: &str) -> &'a [String] {
    &r.candidates
        .iter()
        .find(|c| c.value == value)
        .unwrap_or_else(|| panic!("{value} fehlt: {r:?}"))
        .violations
}

fn kit(dir: &TempDir, limits: BudgetLimits) -> Kit {
    let fixture = pages();
    Kit::new(
        crawl_file(&dir.0, &fixture),
        Element::Title,
        &fixture,
        limits,
    )
}

async fn run(
    kit: &Kit,
    provider: &dyn os_ai::provider::AiProvider,
    paths: &[&str],
) -> sg::RunSummary {
    let pages = only(paths);
    kit.engine(provider)
        .run(&kit.job(Element::Title, &pages))
        .await
        .unwrap()
}

/// Übernimmt bzw. bearbeitet den Eintrag `path` über die Prüfung (AI-076) und speichert ihn.
async fn review(kit: &Kit, path: &str, action: ReviewAction) {
    let mut r = record(kit, path);
    let checker = checker(kit, 60);
    sg::apply(
        &mut r,
        &action,
        &checker,
        Some("de"),
        "2026-11-28T10:00:00Z",
    )
    .unwrap();
    kit.store.save_all(vec![r]).await.unwrap();
}

fn checker(kit: &Kit, max_chars: u32) -> Checker<'_> {
    Checker {
        element: Element::Title,
        limits: ElementLimits {
            max_chars,
            ..ElementLimits::from_config(Element::Title, &os_model::CrawlConfig::default())
        },
        rules: RuleSet::default(),
        meter: &fake_px,
        index: &kit.index,
        style: &kit.style,
    }
}

/// Neuprüfung ohne Request mit der Title-Höchstlänge `max_chars` (AI-075), danach Nachlauf über die ganze Datei.
async fn recheck(kit: &Kit, max_chars: u32) {
    let languages: BTreeMap<i64, Option<String>> = pages()
        .iter()
        .enumerate()
        .map(|(i, p)| (i as i64 + 1, p.lang.clone()))
        .collect();
    let records = kit.store.load_all(Element::Title).await.unwrap();
    let rechecked = sg::revalidate(records, &checker(kit, max_chars), &languages, &kit.index);
    kit.store.save_all(rechecked).await.unwrap();
}

async fn release(mock: &Mock, count: usize) {
    let r = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("http://{}/__mock/release", mock.server.addr()))
        .json(&json!({"provider": "openai", "count": count}))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
}

fn held(mock: &Mock) -> usize {
    mock.mock
        .requests()
        .iter()
        .filter(|r| r.held && !r.aborted)
        .count()
}

async fn until(what: &str, pred: impl Fn() -> bool) {
    for _ in 0..3000 {
        if pred() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nicht erreicht: {what}");
}

/// Ergebnis des Kriteriums „Stoppen“: `/a/` Kandidat 1 „Leichte …“, `/b/` derselbe Kandidat mit Verstoß
/// `duplicate_candidate:…/a/`, Kandidat 1 „Rucksäcke …“; beide nicht vorläufig.
fn assert_stop_result(kit: &Kit) {
    let a = record(kit, "/a/");
    let b = record(kit, "/b/");
    assert_eq!(first(&a), LIGHT, "{a:?}");
    assert_eq!(violations_of(&b, LIGHT), [dup("/a/")]);
    assert_eq!(first(&b), PACKS, "{b:?}");
    assert!(!a.provisional && !b.provisional, "nicht vorläufig");
}

// spec: AI-071 [M4]
// Nachtrag K4-32 „Stoppen“ (Kern; App über den Laufrahmen: os-app `suggest_run_app.rs`): `hold` mit `count = 2`,
// gleichzeitige Anfragen = 2; Stoppen, während beide gehalten werden; beide freigeben → beide übernommen, Mock-Log 2
// Requests; nach dem Nachlauf des Stopp-Pfads (`finish_run`) das Ergebnis des Kriteriums, beide nicht vorläufig.
#[tokio::test]
async fn stop_with_two_held_requests_then_post_pass() {
    let dir = TempDir::new("pp-stop");
    let mut kit = kit(&dir, Kit::unlimited());
    kit.limiter = limiter(2);
    let mock = Mock::start().await;
    let provider = mock.provider();
    mock.scenario("hold", 2).await;
    let pages = only(&["/a/", "/b/"]);
    let mut engine = kit.engine(&provider);
    engine.workers = 2;
    let job = kit.job(Element::Title, &pages);
    let stopper = async {
        until("zwei gehalten", || held(&mock) == 2).await;
        kit.control.stop();
        release(&mock, 2).await;
    };
    let (summary, ()) = tokio::join!(engine.run(&job), stopper);
    let summary = summary.unwrap();
    assert!(summary.stopped);
    assert_eq!(mock.responses().len(), 2);
    assert!(
        record(&kit, "/a/").provisional,
        "vor dem Nachlauf vorläufig"
    );
    sg::run::finish_run(
        &kit.store,
        Element::Title,
        &summary.url_ids,
        &kit.index,
        true,
    )
    .await
    .unwrap();
    assert_stop_result(&kit);
    assert_eq!(mock.responses().len(), 2, "der Nachlauf sendet nichts");
}

// spec: AI-071 [M4]
// Nachtrag K4-32 „Budget“: gleichzeitige Anfragen = 1, ohne `hold`, Budget so bemessen, dass die Reservierung des ersten
// Requests passt, die des zweiten nach dessen Verbuchung nicht mehr → ein Eintrag mit Kandidaten (Kandidat 1 = sein erster
// Kandidat aus `v01.json`, nicht vorläufig), der andere `Budget exceeded` ohne Kandidaten. Auslegung: Die Prüfwerte
// (0,006 USD Budget, 0,004 USD je Request) gelten für die Preise des Kriteriums; hier werden Reservierung und Kosten des
// ai-mock gemessen und das Budget daraus bestimmt.
#[tokio::test]
async fn budget_end_runs_the_post_pass() {
    // Messen: Reservierung und Ist-Kosten je URL (eigene Datei, unbegrenztes Budget, Request gehalten).
    let mut reservations = BTreeMap::new();
    for path in ["/a/", "/b/"] {
        let dir = TempDir::new("pp-budget-measure");
        let kit = kit(&dir, Kit::unlimited());
        let mock = Mock::start().await;
        let provider = mock.provider();
        mock.scenario("hold", 1).await;
        let pages = only(&[path]);
        let engine = kit.engine(&provider);
        let job = kit.job(Element::Title, &pages);
        let probe = async {
            until("gehalten", || held(&mock) == 1).await;
            let reserved = kit.ledger.snapshot().unwrap().reserved;
            release(&mock, 1).await;
            reserved
        };
        let (summary, reserved) = tokio::join!(engine.run(&job), probe);
        summary.unwrap();
        let spent = kit.ledger.snapshot().unwrap().spent;
        reservations.insert(path, (reserved.0, spent.0));
    }
    let (r_a, c_a) = reservations["/a/"];
    let (r_b, _) = reservations["/b/"];
    assert!(c_a > 0 && r_a < r_b + c_a, "Messwerte: {reservations:?}");
    let budget = (r_a + r_b + c_a) / 2;
    assert!(r_a <= budget && budget < r_b + c_a);

    let dir = TempDir::new("pp-budget");
    let mut kit = kit(
        &dir,
        BudgetLimits {
            crawl: MicroUsd(budget),
            ..BudgetLimits::default()
        },
    );
    kit.limiter = limiter(1);
    let mock = Mock::start().await;
    let provider = mock.provider();
    let pages = only(&["/a/", "/b/"]);
    let mut engine = kit.engine(&provider);
    engine.workers = 1;
    let summary = engine.run(&kit.job(Element::Title, &pages)).await.unwrap();
    assert!(!summary.stopped);
    let a = record(&kit, "/a/");
    let b = record(&kit, "/b/");
    assert_eq!(first(&a), LIGHT);
    assert!(!a.provisional);
    assert_eq!(b.status, "Budget exceeded", "{b:?}");
    assert!(b.candidates.is_empty());
    assert_eq!(mock.responses().len(), 1);
}

// spec: AI-071 [M4]
// spec: AI-020 [M4]
// Nachtrag K4-32 „Absturz“: `hold` mit `count = 1` (ein Request gehalten, der andere beantwortet), dann Abbruch des Laufs
// ohne Nachlauf (die Zukunft wird verworfen wie bei SIGKILL; der Kern schreibt danach nichts mehr) → nach dem Öffnen hat
// der beantwortete Eintrag Kandidaten und ist vorläufig, der andere ist `Pending`. Ein neuer Lauf mit demselben
// Geltungsbereich sendet genau 1 Request und endet mit dem Ergebnis des Kriteriums „Stoppen“, beide nicht vorläufig.
#[tokio::test]
async fn crash_leaves_entries_provisional_and_the_next_run_repeats_the_post_pass() {
    let dir = TempDir::new("pp-crash");
    let mut kit = kit(&dir, Kit::unlimited());
    kit.limiter = limiter(2);
    let mock = Mock::start().await;
    let provider = mock.provider();
    mock.scenario("hold", 1).await;
    let pages = only(&["/a/", "/b/"]);
    {
        let mut engine = kit.engine(&provider);
        engine.workers = 2;
        let job = kit.job(Element::Title, &pages);
        let answered = || {
            ["/a/", "/b/"]
                .iter()
                .filter(|p| record(&kit, p).status == "Valid")
                .count()
        };
        tokio::select! {
            r = engine.run(&job) => panic!("Lauf endete trotz gehaltenem Request: {r:?}"),
            () = until("einer gehalten, einer beantwortet", || held(&mock) == 1 && answered() == 1) => {}
        }
    }
    let rows: Vec<ElementRecord> = ["/a/", "/b/"].iter().map(|p| record(&kit, p)).collect();
    let done: Vec<&ElementRecord> = rows.iter().filter(|r| r.status == "Valid").collect();
    let open: Vec<&ElementRecord> = rows.iter().filter(|r| r.status == "Pending").collect();
    assert_eq!((done.len(), open.len()), (1, 1), "{rows:?}");
    assert!(done[0].provisional && !done[0].candidates.is_empty());
    release(&mock, 1).await;
    let before = mock.responses().len();
    let summary = run(&kit, &provider, &["/a/", "/b/"]).await;
    assert_eq!(mock.responses().len(), before + 1, "genau 1 Request");
    assert_eq!(summary.cache_hits, 1);
    assert_stop_result(&kit);
}

// spec: AI-071 [M4]
// Nachtrag K4-33: Lauf 1 nur `/b/` → `/b/` Kandidat 1 „Leichte …“ (`Valid`). Lauf 2 nur `/a/` → bei `/a/` trägt „Leichte …“
// den Verstoß `duplicate_candidate:…/b/`, Kandidat 1 ist „Wanderschuhe im Test …“; der Eintrag von `/b/` ist vor und nach
// Lauf 2 gleich; Lauf 2 sendet 1 Request.
#[tokio::test]
async fn earlier_results_outside_the_run_are_reserved_and_never_change() {
    let dir = TempDir::new("pp-reserved");
    let kit = kit(&dir, Kit::unlimited());
    let mock = Mock::start().await;
    let provider = mock.provider();
    run(&kit, &provider, &["/b/"]).await;
    let b_before = record(&kit, "/b/");
    assert_eq!(
        (b_before.status.as_str(), first(&b_before)),
        ("Valid", LIGHT)
    );
    let before = mock.responses().len();
    let summary = run(&kit, &provider, &["/a/"]).await;
    assert_eq!(mock.responses().len(), before + 1);
    assert_eq!(summary.url_ids, vec![id_of("/a/")]);
    let a = record(&kit, "/a/");
    assert_eq!(violations_of(&a, LIGHT), [dup("/b/")]);
    assert_eq!(first(&a), TEST);
    assert!(!a.provisional);
    assert_eq!(record(&kit, "/b/"), b_before, "/b/ unverändert");
}

// spec: AI-071 [M4]
// Nachtrag K4-33 (bestätigt 28.11.2026): `/b/` nach Lauf 1 über „Bearbeiten“ auf „Wanderschuhe im Test …“ (`Edited`) →
// in Lauf 2 tragen bei `/a/` die ersten beiden Kandidaten `duplicate_candidate:…/b/` (Kandidat 1 und übernommener Wert von
// `/b/` reserviert), Kandidat 1 von `/a/` ist „Wanderschuhe für jeden Weg …“; `/b/` bleibt `Edited` mit unverändertem Wert.
#[tokio::test]
async fn edited_url_reserves_candidate_one_and_its_value() {
    let dir = TempDir::new("pp-edited");
    let kit = kit(&dir, Kit::unlimited());
    let mock = Mock::start().await;
    let provider = mock.provider();
    run(&kit, &provider, &["/b/"]).await;
    review(&kit, "/b/", ReviewAction::Edit { value: TEST.into() }).await;
    let b_before = record(&kit, "/b/");
    assert_eq!(b_before.review, ReviewStatus::Edited);
    run(&kit, &provider, &["/a/"]).await;
    let a = record(&kit, "/a/");
    assert_eq!(violations_of(&a, LIGHT), [dup("/b/")]);
    assert_eq!(violations_of(&a, TEST), [dup("/b/")]);
    assert_eq!(first(&a), EVERY);
    let b = record(&kit, "/b/");
    assert_eq!(b, b_before);
    assert_eq!(b.accepted.as_ref().unwrap().value, TEST);
}

// spec: AI-071 [M4]
// Nachtrag K4-33 (ergänzt 28.11.2026): Lauf 1 über `/a/` und `/b/`, „Übernehmen“ von Kandidat 1 bei `/a/` (`Accepted`);
// Lauf 2 mit demselben Geltungsbereich → kein Request für `/a/`, kein Eintrag des Laufs für `/a/` (auch nicht im
// Voranschlag), der Eintrag von `/a/` unverändert, `/a/` bleibt `Accepted`; `/b/` trägt bei „Leichte …“ weiter
// `duplicate_candidate:…/a/`.
#[tokio::test]
async fn accepted_url_stays_out_of_the_run() {
    let dir = TempDir::new("pp-accepted");
    let kit = kit(&dir, Kit::unlimited());
    let mock = Mock::start().await;
    let provider = mock.provider();
    run(&kit, &provider, &["/a/", "/b/"]).await;
    review(&kit, "/a/", ReviewAction::Accept { candidate: None }).await;
    let a_before = record(&kit, "/a/");
    let records = kit.store.load_all(Element::Title).await.unwrap();
    assert_eq!(
        sg::estimate::taken_over_ids(&records),
        BTreeSet::from([id_of("/a/")]),
        "im Voranschlag ausgelassen"
    );
    let before = mock.responses().len();
    let summary = run(&kit, &provider, &["/a/", "/b/"]).await;
    assert_eq!(summary.url_ids, vec![id_of("/b/")]);
    assert_eq!(summary.entries, 1);
    let bodies = mock.bodies();
    assert!(
        bodies[before..]
            .iter()
            .all(|b| !b.to_string().contains("MOCK-ID:v01-a")),
        "kein Request für /a/"
    );
    assert_eq!(record(&kit, "/a/"), a_before);
    let b = record(&kit, "/b/");
    assert_eq!(violations_of(&b, LIGHT), [dup("/a/")]);
    assert_eq!(first(&b), PACKS);
}

// spec: AI-076 [M4]
// spec: AI-071 [M4]
// Nachtrag „Zurücksetzen“ (Teil „nimmt wieder an Läufen teil“): Lauf über `/a/`, „Übernehmen“, „Zurücksetzen“ →
// `Review Status = Open`, kein übernommener Wert, Kandidaten, Status und Verstöße wie vor dem Übernehmen, kein Request;
// ein folgender Lauf mit `/a/` im Geltungsbereich führt `/a/` wieder als Eintrag (im Voranschlag gezählt).
#[tokio::test]
async fn reset_url_takes_part_again() {
    let dir = TempDir::new("pp-reset");
    let kit = kit(&dir, Kit::unlimited());
    let mock = Mock::start().await;
    let provider = mock.provider();
    run(&kit, &provider, &["/a/"]).await;
    let a_run = record(&kit, "/a/");
    review(&kit, "/a/", ReviewAction::Accept { candidate: None }).await;
    let skipped = sg::estimate::taken_over_ids(&kit.store.load_all(Element::Title).await.unwrap());
    assert!(skipped.contains(&id_of("/a/")));
    let requests = mock.responses().len();
    review(&kit, "/a/", ReviewAction::Reset).await;
    let a = record(&kit, "/a/");
    assert_eq!(a.review, ReviewStatus::Open);
    assert!(a.accepted.is_none());
    assert_eq!(
        (&a.candidates, &a.status, &a.violations, a.selected),
        (
            &a_run.candidates,
            &a_run.status,
            &a_run.violations,
            a_run.selected
        )
    );
    assert_eq!(mock.responses().len(), requests, "kein Request");
    let skipped = sg::estimate::taken_over_ids(&kit.store.load_all(Element::Title).await.unwrap());
    assert!(skipped.is_empty(), "wieder im Voranschlag");
    let summary = run(&kit, &provider, &["/a/"]).await;
    assert_eq!(summary.url_ids, vec![id_of("/a/")]);
    assert_eq!(summary.entries, 1);
}

// spec: AI-075 [M4]
// spec: AI-071 [M4]
// Nachtrag „Nachlauf nach einer Neuprüfung“: Lauf 1 nur `/b/`, Lauf 2 nur `/a/` (`/a/` Kandidat 1 „Wanderschuhe im Test …“);
// danach Title-Höchstlänge 60 → 59 → ohne Request: `/a/` Kandidat 1 „Leichte …“, bei `/b/` trägt dieser Kandidat
// `duplicate_candidate:…/a/`, Kandidat 1 von `/b/` ist „Rucksäcke …“; Mock-Log unverändert.
#[tokio::test]
async fn recheck_post_pass_covers_the_whole_file() {
    let dir = TempDir::new("pp-recheck");
    let kit = kit(&dir, Kit::unlimited());
    let mock = Mock::start().await;
    let provider = mock.provider();
    run(&kit, &provider, &["/b/"]).await;
    run(&kit, &provider, &["/a/"]).await;
    assert_eq!(first(&record(&kit, "/a/")), TEST);
    let requests = mock.responses().len();
    recheck(&kit, 59).await;
    let a = record(&kit, "/a/");
    let b = record(&kit, "/b/");
    assert_eq!(first(&a), LIGHT, "{a:?}");
    assert_eq!(violations_of(&b, LIGHT), [dup("/a/")]);
    assert_eq!(first(&b), PACKS);
    assert_eq!(mock.responses().len(), requests);
}

// spec: AI-075 [M4]
// Nachtrag „Nachlauf nach einer Neuprüfung“: derselbe Ablauf, aber `/b/` vor der Grenzwertänderung mit „Übernehmen“ von
// Kandidat 1 auf `Accepted` → nach der Neuprüfung ist `/b/` unverändert (`Accepted`, Kandidat 1 „Leichte …“), bei `/a/`
// trägt dieser Kandidat weiter `duplicate_candidate:…/b/`.
#[tokio::test]
async fn recheck_keeps_accepted_values_reserved() {
    let dir = TempDir::new("pp-recheck-accepted");
    let kit = kit(&dir, Kit::unlimited());
    let mock = Mock::start().await;
    let provider = mock.provider();
    run(&kit, &provider, &["/b/"]).await;
    run(&kit, &provider, &["/a/"]).await;
    review(&kit, "/b/", ReviewAction::Accept { candidate: None }).await;
    let b_before = record(&kit, "/b/");
    recheck(&kit, 59).await;
    let b = record(&kit, "/b/");
    assert_eq!(b, b_before);
    assert_eq!((b.review, first(&b)), (ReviewStatus::Accepted, LIGHT));
    let a = record(&kit, "/a/");
    assert_eq!(violations_of(&a, LIGHT), [dup("/b/")]);
    assert_eq!(first(&a), TEST);
}

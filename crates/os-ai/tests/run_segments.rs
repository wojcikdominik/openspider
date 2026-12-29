//! M4-N01 Teil 3, Auflagen F2 und C16 (b): Fragen mit Segment-Bereich im Laufrahmen `os_ai::run` (08 AI-020, Nachtrag
//! 28.11.2026, N01 E19, mit K4-56 (b); AI-030, Nachträge 26.11.2026 und 28.11.2026) und Bildfragen im Profil (AI-030,
//! Nachtrag 28.11.2026, N01 E17, Auslegung (b)) gegen den ai-mock.
//!
//! Die Segmentzuordnung (`url_segments`, CRAWL-134) schreibt hier der Test so, wie sie `os-analyze` schreibt
//! (`segment_id` = Position in `crawl_meta.segments.definitions`). Fixture-Site `tests/fixtures/ai/site` (|G| = 25):
//! Kennungen 5 – 9 = `/products/1` … `/products/5`, 10 – 12 = `/guides/1` … `/guides/3`; 23 – 25 liegen außerhalb des
//! Standard-Geltungsbereichs (noindex, 404, 301).
#[path = "run_support.rs"]
mod rs;

use std::path::Path;
use std::sync::Arc;

use os_ai::run::items::{IMAGE_QUESTIONS_UNSUPPORTED_DE, IMAGE_QUESTIONS_UNSUPPORTED_EN};
use os_ai::run::job::{
    set_segment_gate, RunNotice, SegmentGateFn, SEGMENT_AFTER_CRAWL_DE, SEGMENT_AFTER_CRAWL_EN,
};
use os_ai::run::{run_decisions, DecisionQueue, EnvFactory, JobConfirmation, JobError, RunEnv};
use os_model::ai::hook::{AiQueue, AiQueueEnd, AiQueueStart, InputSource, PageAiFields};
use os_model::CrawlConfig;
use rs::*;
use serde_json::{json, Value};

const SEGMENT: &str = "Produkte";
const QUESTION: &str = "title-products";
const PRODUCTS: std::ops::RangeInclusive<i64> = 5..=9;
const GUIDES: std::ops::RangeInclusive<i64> = 10..=12;

/// Seitenfrage mit Segment-Bereich (Titel und Adresse als Eingabe).
fn segment_question() -> Value {
    let mut q = run_question("title-only");
    q["id"] = json!(QUESTION);
    q["name"] = json!("Title Products");
    q["scope"] = json!({ "segment": SEGMENT });
    q
}

/// Gesendeter Fragenname (aus der `id`, `-` → `_`).
fn sent_name(id: &str) -> String {
    id.replace('-', "_")
}

fn requests_naming(mock: &Mock, id: &str) -> usize {
    let name = sent_name(id);
    mock.posts(DECISIONS)
        .iter()
        .filter(|r| r.body.contains(&name))
        .count()
}

/// Schreibt die Zuordnung eines Segments `SEGMENT` (Position 0) mit den Kennungen `ids`, wie `os-analyze` sie
/// speichert; `pending` setzt die Testangabe der ausstehenden Segmente für den angemeldeten Leser.
fn assign(path: &Path, ids: impl IntoIterator<Item = i64>, analysis: Option<&str>, pending: &str) {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadWrite).unwrap();
    f.conn().execute("DELETE FROM url_segments", []).unwrap();
    for id in ids {
        f.conn()
            .execute(
                "INSERT INTO url_segments(url_id, segment_id) VALUES (?1, 0)",
                [id],
            )
            .unwrap();
    }
    f.set_meta(
        "segments.definitions",
        &json!({"list": [{"name": SEGMENT, "color": "#336699", "groups": []}]}).to_string(),
    )
    .unwrap();
    match analysis {
        Some(state) => f.set_meta("analysis_state", state).unwrap(),
        None => {
            f.conn()
                .execute("DELETE FROM crawl_meta WHERE key = 'analysis_state'", [])
                .unwrap();
        }
    }
    f.set_meta("test.pending_segments", pending).unwrap();
}

/// Leser der ausstehenden Segmentbedingungen für diese Tests: Testangabe `test.pending_segments` der Crawl-Datei (in der
/// App liefert ihn `os_analyze::segments::pending_conditions`, siehe Bericht n01-teil3).
fn register_gate() {
    let gate: SegmentGateFn = Arc::new(|file, _cfg| {
        Ok(file
            .get_meta("test.pending_segments")
            .map_err(|e| e.to_string())?
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect())
    });
    set_segment_gate(Some(gate));
}

fn status_of(path: &Path, url_id: i64, id: &str) -> Option<String> {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    os_store::ai::answers::get(f.conn(), url_id, id, "1.0.0", "")
        .unwrap()
        .map(|r| r.status)
}

fn rows_of(path: &Path, id: &str) -> u64 {
    counts(path, id).values().sum()
}

fn queue(env: RunEnv) -> DecisionQueue {
    let factory: EnvFactory = Arc::new(move |_, _| Ok(env.clone()));
    DecisionQueue::new(factory)
}

fn parsed(mut pages: Vec<PageAiFields>) -> Vec<PageAiFields> {
    for p in &mut pages {
        p.source = InputSource::Parsed;
    }
    pages
}

fn crawl_start(path: &Path, cfg: &CrawlConfig) -> AiQueueStart {
    AiQueueStart {
        crawl_file: path.to_path_buf(),
        config: cfg.clone(),
        resumed: false,
        owner_kind: "app",
        existing: None,
    }
}

// spec: AI-020 [M4]
// spec: AI-030 [M4]
// Während des Crawls (KI-Warteschlange mit automatischer Ausführung, Ende ohne Stoppen = `mark_open` für Reste) entstehen
// für die Frage mit Segment-Bereich keine Einträge (kein `Skipped (segment)`) und kein Request; die Frage ohne
// Segment-Bereich läuft wie bisher (22 `Success`, 3 `Skipped (scope)`).
#[tokio::test]
async fn segment_questions_get_no_entries_during_the_crawl() {
    let mock = Mock::start().await;
    let dir = tmp("n01c-seg-crawl");
    let pages = parsed(site_pages("site"));
    let path = crawl_file(&dir.0, &pages);
    assign(&path, PRODUCTS, Some("completed"), "");
    let cfg = config(&[run_question("title-only"), segment_question()], 5_000_000);
    let session = queue(env(&mock, &["openai"], NO_CONFIRMATION))
        .begin(crawl_start(&path, &cfg))
        .expect("Sitzung");
    for p in &pages {
        session.page(p.clone());
    }
    session.end(AiQueueEnd::Drain).await;
    let c = counts(&path, "title-only");
    assert_eq!(c.get("Success"), Some(&22), "{c:?}");
    assert_eq!(c.get("Skipped (scope)"), Some(&3));
    assert_eq!(rows_of(&path, QUESTION), 0, "{:?}", counts(&path, QUESTION));
    assert_eq!(
        requests_naming(&mock, QUESTION),
        0,
        "kein Request für die Segment-Frage"
    );

    // Pause mit offenen Seiten (`mark_open`): ebenfalls keine Zeile für die Segment-Frage.
    let dir = tmp("n01c-seg-pause");
    let path = crawl_file(&dir.0, &pages);
    let session = queue(env(&mock, &["openai"], NO_CONFIRMATION))
        .begin(crawl_start(&path, &cfg))
        .expect("Sitzung");
    for p in &pages {
        session.page(p.clone());
    }
    session.end(AiQueueEnd::Paused).await;
    assert_eq!(
        rows_of(&path, "title-only"),
        25,
        "jede Seite hat für die Frage ohne Segment-Bereich einen Eintrag"
    );
    assert_eq!(rows_of(&path, QUESTION), 0, "{:?}", counts(&path, QUESTION));
}

// spec: AI-020 [M4]
// spec: AI-030 [M4]
// „KI-Analyse starten“ nach dem Crawl: Der Lauf liest `url_segments` beim Start und füllt `RunItem::segments` → im
// Segment gesendet (5 `Success`), außerhalb `Skipped (segment)` (17) bzw. `Skipped (scope)` (3). K4-56 (b): Zuordnung
// geändert (jetzt `/guides/…`), neuer Lauf → die drei Ratgeber werden gesendet (nur sie im Mock-Log), die
// `Skipped (scope)`-Einträge bleiben unverändert.
#[tokio::test]
async fn run_after_the_crawl_reads_segments_and_reevaluates_skipped_segment() {
    let mock = Mock::start().await;
    let dir = tmp("n01c-seg-run");
    let pages = site_pages("site");
    let path = crawl_file(&dir.0, &pages);
    assign(&path, PRODUCTS, Some("completed"), "");
    let cfg = config(&[segment_question()], 5_000_000);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    assert!(out.notices.is_empty(), "{:?}", out.notices);
    let c = counts(&path, QUESTION);
    assert_eq!(c.get("Success"), Some(&5), "{c:?}");
    assert_eq!(c.get("Skipped (segment)"), Some(&17), "{c:?}");
    assert_eq!(c.get("Skipped (scope)"), Some(&3), "{c:?}");
    assert_eq!(decisions_posts(&mock), 5);
    for id in PRODUCTS {
        assert_eq!(status_of(&path, id, QUESTION).as_deref(), Some("Success"));
    }
    assert_eq!(
        status_of(&path, 10, QUESTION).as_deref(),
        Some("Skipped (segment)")
    );
    let scope_before: Vec<_> = (23..=25).map(|id| status_of(&path, id, QUESTION)).collect();

    // Segmentregel geändert: Zuordnung jetzt /guides/1 … /guides/3.
    assign(&path, GUIDES, Some("completed"), "");
    let posts = decisions_posts(&mock);
    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    assert!(out.notices.is_empty());
    for id in GUIDES {
        assert_eq!(
            status_of(&path, id, QUESTION).as_deref(),
            Some("Success"),
            "/guides/{} neu bewertet und gesendet",
            id - 9
        );
    }
    assert_eq!(
        decisions_posts(&mock) - posts,
        3,
        "nur die neu offenen Einträge"
    );
    let scope_after: Vec<_> = (23..=25).map(|id| status_of(&path, id, QUESTION)).collect();
    assert_eq!(scope_after, scope_before, "Skipped (scope) unverändert");
    assert!(scope_after
        .iter()
        .all(|s| s.as_deref() == Some("Skipped (scope)")));
}

// spec: AI-020 [M4]
// Ausnahme: Crawl-Analyse nicht abgeschlossen und das Segment der Frage hat ausstehende Bedingungen → in diesem Lauf
// keine Einträge, kein Request, Meldung mit dem Hinweis (de/en); vorhandene `Skipped (segment)` werden in diesem Lauf
// nicht neu bewertet. Nach abgeschlossener Analyse erneut → Einträge wie üblich. Eine Frage ohne Segment-Bereich läuft
// im selben Lauf normal.
#[tokio::test]
async fn pending_segment_conditions_hold_the_question_until_the_analysis_is_complete() {
    register_gate();
    let mock = Mock::start().await;
    let dir = tmp("n01c-seg-pending");
    let pages = site_pages("site");
    let path = crawl_file(&dir.0, &pages);
    assign(&path, std::iter::empty(), None, SEGMENT);
    let cfg = config(&[run_question("title-only"), segment_question()], 5_000_000);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    assert_eq!(rows_of(&path, QUESTION), 0, "{:?}", counts(&path, QUESTION));
    assert_eq!(requests_naming(&mock, QUESTION), 0);
    assert_eq!(
        counts(&path, "title-only").get("Success"),
        Some(&22),
        "Frage ohne Segment-Bereich läuft"
    );
    let notice = RunNotice::SegmentPending {
        question: QUESTION.into(),
        segment: SEGMENT.into(),
    };
    assert_eq!(out.notices, vec![notice.clone()]);
    assert_eq!(
        SEGMENT_AFTER_CRAWL_DE,
        "Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten)."
    );
    assert_eq!(
        SEGMENT_AFTER_CRAWL_EN,
        "Questions limited to a segment run after the crawl (Start AI analysis)."
    );
    assert!(notice.message_de().contains(SEGMENT_AFTER_CRAWL_DE));
    assert!(notice.message_en().contains(SEGMENT_AFTER_CRAWL_EN));
    assert!(
        os_ai::run::notes()
            .iter()
            .any(|n| n.contains(QUESTION) && n.contains(SEGMENT_AFTER_CRAWL_DE)),
        "{:?}",
        os_ai::run::notes()
    );

    // Analyse abgeschlossen → Einträge wie üblich.
    assign(&path, PRODUCTS, Some("completed"), SEGMENT);
    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    assert!(out.notices.is_empty(), "{:?}", out.notices);
    let c = counts(&path, QUESTION);
    assert_eq!(c.get("Success"), Some(&5), "{c:?}");
    assert_eq!(c.get("Skipped (segment)"), Some(&17));
    assert_eq!(c.get("Skipped (scope)"), Some(&3));

    // Analyse wieder unvollständig (z. B. veraltet), Zuordnung geändert: keine Neubewertung in diesem Lauf.
    assign(&path, GUIDES, Some("stale"), SEGMENT);
    let posts = requests_naming(&mock, QUESTION);
    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    assert_eq!(out.notices.len(), 1);
    assert_eq!(requests_naming(&mock, QUESTION), posts, "kein Request");
    assert_eq!(
        status_of(&path, 10, QUESTION).as_deref(),
        Some("Skipped (segment)"),
        "keine Neubewertung im Lauf der Ausnahme"
    );
    assert_eq!(counts(&path, QUESTION), c, "Einträge unverändert");
}

/// Lader mit einem festen Bild; zählt die Abrufe.
#[derive(Default)]
struct OneImage(std::sync::atomic::AtomicUsize);
impl os_model::ai::hook::ImageLoader for OneImage {
    fn load<'a>(&'a self, _: &'a str) -> os_model::ai::hook::ImageLoad<'a> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let file = d01::repo_root().join("tests/fixtures/ai/site/images/pack.png");
        Box::pin(async move { Ok(os_model::ai::hook::ImageBytes(std::fs::read(file).unwrap())) })
    }
}

// spec: AI-030 [M4]
// spec: AI-026
// Umgeschrieben auf das Verhalten ab 1.2 (08 AI-030, Nachtrag 22.12.2026): Ja des Nutzers vom 22.12.2026 (K2-63).
// Profil mit aktiver Seitenfrage und aktiver Bildfrage: während des Crawls Einträge nur für die Seitenfrage (die Bildfrage
// wartet mit Hinweis), im Lauf nach dem Crawl läuft die Bildfrage mit einem bildfähigen Modell; ohne ein solches Modell
// `Skipped (no capable model)` ohne Abruf und ohne Request. Kann der Aufrufer keine Bilder laden, meldet der Lauf die
// Frage mit dem Hinweis (de/en); mit ihr allein gibt es keine ausführbare Frage.
#[tokio::test]
async fn image_questions_run_after_the_crawl_with_a_capable_model() {
    let mock = Mock::start().await;
    let dir = tmp("n01c-image");
    let pages = parsed(site_pages("site"));
    let path = crawl_file(&dir.0, &pages);
    let image = question_json("alt-fits");
    let cfg = config(&[t_page_type(), image.clone()], 5_000_000);
    let session = queue(env(&mock, &["openai"], NO_CONFIRMATION))
        .begin(crawl_start(&path, &cfg))
        .expect("Sitzung");
    for p in &pages {
        session.page(p.clone());
    }
    session.end(AiQueueEnd::Drain).await;
    assert_eq!(counts(&path, "t-page-type").get("Success"), Some(&22));
    assert_eq!(rows_of(&path, "alt-fits"), 0);
    assert_eq!(requests_naming(&mock, "alt-fits"), 0, "kein Bild-Request");
    assert!(
        os_ai::run::notes()
            .iter()
            .any(|n| n.contains("alt-fits") && n.contains(os_ai::run::items::IMAGE_AFTER_CRAWL_DE)),
        "{:?}",
        os_ai::run::notes()
    );

    // Aufrufer ohne Bilder: Meldung im Ergebnis, keine Zeile und kein Request für die Bildfrage.
    let mut env = env(&mock, &["openai"], NO_CONFIRMATION);
    let out = run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    let notice = RunNotice::ImageUnsupported {
        question: "alt-fits".into(),
    };
    assert_eq!(out.notices, vec![notice.clone()]);
    assert!(notice.message_en().contains(IMAGE_QUESTIONS_UNSUPPORTED_EN));
    assert_eq!(rows_of(&path, "alt-fits"), 0);
    assert_eq!(requests_naming(&mock, "alt-fits"), 0);

    let only = config(&[image], 5_000_000);
    let err = run_decisions(&env, job(&path, &only, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap_err();
    match &err {
        JobError::NoQuestions(e) => assert!(
            e.iter().any(|m| m.contains(IMAGE_QUESTIONS_UNSUPPORTED_DE)),
            "{e:?}"
        ),
        other => panic!("{other:?}"),
    }
    assert!(err.to_string().contains(IMAGE_QUESTIONS_UNSUPPORTED_DE));

    // Mit Bildern: ein Eintrag je Paar (Bild, Alt-Text), hier an der Kennung einer vorhandenen URL.
    let loader = std::sync::Arc::new(OneImage::default());
    let images = |alt: &str| os_model::ai::hook::RunImages {
        entries: vec![os_model::ai::hook::ImageAiFields {
            url_id: 1,
            url: "http://ai.test:8080/images/pack.png".into(),
            internal: true,
            status_code: Some(200),
            alt: Some(alt.into()),
            ..Default::default()
        }],
        include_external: false,
        loader: Some(loader.clone()),
    };
    let start = || job(&path, &only, &pages, JobConfirmation::Confirmed);
    for m in &mut env.provider_states.get_mut("openai").unwrap().models {
        m.model.capabilities.decisions = false;
        m.model.capabilities.vision = false;
    }
    os_ai::run::run_decisions_with(&env, start(), Some(images("Zelt")))
        .await
        .unwrap();
    let c = counts(&path, "alt-fits");
    assert_eq!(c.get("Skipped (no capable model)"), Some(&1), "{c:?}");
    let loads = || loader.0.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!((loads(), requests_naming(&mock, "alt-fits")), (0, 0));

    for m in &mut env.provider_states.get_mut("openai").unwrap().models {
        m.model.capabilities.decisions = true;
        m.model.capabilities.vision = true;
    }
    os_ai::run::run_decisions_with(&env, start(), Some(images("Rucksack")))
        .await
        .unwrap();
    let c = counts(&path, "alt-fits");
    assert_eq!(c.get("Success"), Some(&1), "{c:?}");
    assert_eq!((loads(), requests_naming(&mock, "alt-fits")), (1, 1));
}

fn answer_of(path: &Path, url_id: i64, id: &str) -> os_store::ai::answers::AnswerRow {
    let f = os_store::CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap();
    os_store::ai::answers::get(f.conn(), url_id, id, "1.0.0", "")
        .unwrap()
        .expect("Eintrag")
}

// spec: AI-020 [M4]
// Teil 3b: Ein fertiger Eintrag bleibt fertig („Wiederholte Läufe“, Nachtrag 28.11.2026). URL im Segment → `Success`;
// Segmentregel geändert, die URL fällt heraus; neuer Lauf → der Eintrag ist unverändert `Success` mit derselben Antwort
// (und demselben Protokollbezug), kein Request für dieses Paar. Ebenso bleiben die übrigen Erfolge der Produkte stehen.
#[tokio::test]
async fn finished_entry_stays_when_the_url_leaves_the_segment() {
    let mock = Mock::start().await;
    let dir = tmp("n01c-seg-leave");
    let pages = site_pages("site");
    let path = crawl_file(&dir.0, &pages);
    assign(&path, PRODUCTS, Some("completed"), "");
    let cfg = config(&[segment_question()], 5_000_000);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    let before = answer_of(&path, 5, QUESTION);
    assert_eq!(before.status, "Success");
    assert!(before.answer_json.is_some());
    let product_url = pages.iter().find(|p| p.url_id == 5).unwrap().url.clone();

    assign(&path, GUIDES, Some("completed"), "");
    let posts = mock.posts(DECISIONS).len();
    run_decisions(&env, job(&path, &cfg, &pages, JobConfirmation::Confirmed))
        .await
        .unwrap();
    assert_eq!(answer_of(&path, 5, QUESTION), before, "Eintrag unverändert");
    for id in PRODUCTS {
        assert_eq!(status_of(&path, id, QUESTION).as_deref(), Some("Success"));
    }
    let new_posts = mock.posts(DECISIONS)[posts..].to_vec();
    assert_eq!(new_posts.len(), 3, "nur die drei Ratgeber");
    assert!(
        new_posts.iter().all(|r| !r.body.contains(&product_url)),
        "kein Request für /products/1"
    );
    let c = counts(&path, QUESTION);
    assert_eq!(c.get("Success"), Some(&8), "{c:?}");
    assert_eq!(c.get("Skipped (segment)"), Some(&14), "{c:?}");
    assert_eq!(c.get("Skipped (scope)"), Some(&3), "{c:?}");
}

// spec: AI-020 [M4]
// M4-N01 Teil 5, Befund B1: Text einer Meldung ohne Frage-ID (Nachtrag 28.11.2026, Punkt (d): je Meldung die Frage und
// der Text de/en); die Diagnosezeile nennt die Frage.
#[test]
fn notice_text_is_the_plain_hint_and_the_diagnostic_names_the_question() {
    let segment = RunNotice::SegmentPending {
        question: QUESTION.into(),
        segment: SEGMENT.into(),
    };
    assert_eq!(segment.question(), QUESTION);
    assert_eq!(segment.message_de(), SEGMENT_AFTER_CRAWL_DE);
    assert_eq!(segment.message_en(), SEGMENT_AFTER_CRAWL_EN);
    assert_eq!(
        segment.diagnostic_de(),
        format!("{QUESTION}: {SEGMENT_AFTER_CRAWL_DE}")
    );
    let image = RunNotice::ImageUnsupported {
        question: "alt-fits".into(),
    };
    assert_eq!(image.question(), "alt-fits");
    assert_eq!(image.message_de(), IMAGE_QUESTIONS_UNSUPPORTED_DE);
    assert_eq!(image.message_en(), IMAGE_QUESTIONS_UNSUPPORTED_EN);
    assert_eq!(
        image.diagnostic_de(),
        format!("alt-fits: {IMAGE_QUESTIONS_UNSUPPORTED_DE}")
    );
}

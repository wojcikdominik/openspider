//! M4-BILD: Bildfragen im Laufrahmen (08 AI-026, AI-030 und AI-056, Nachträge 22.12.2026; AI-012, AI-013, AI-018, AI-020)
//! gegen den ai-mock und einen Lader im Speicher, der jeden Abruf zählt. Bilder sind erzeugte Grafiken.
#[path = "run_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_ai::decisions::exec::{ImageReload, ImageStats, RunEnd};
use os_ai::policy::{ConsentBook, ConsentGate, ConsentKey, FieldSet, InputField};
use os_ai::run::items::{IMAGE_AFTER_CRAWL_DE, IMAGE_AFTER_CRAWL_EN};
use os_ai::run::job::RunNotice;
use os_ai::run::{
    estimate_decisions_with, run_decisions_with, DecisionsJob, JobConfirmation, JobOutcome, RunEnv,
};
use os_model::ai::hook::{
    AiQueue, AiQueueEnd, AiQueueStart, ImageAiFields, ImageBytes, ImageLoad, ImageLoadError,
    ImageLoader, RunImages,
};
use os_model::budget::MicroUsd;
use os_model::CrawlConfig;
use serde_json::{json, Value};
use support::*;

const ALT: &str = "alt-text-describes-image";

fn png(side: u32, shade: u8) -> Vec<u8> {
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        side,
        side,
        image::Rgb([shade, 90, 30]),
    ));
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// Lader im Speicher: Antwort je Adresse, Protokoll der Abrufe, gleichzeitig laufende Abrufe.
#[derive(Default)]
struct Loader {
    answers: Mutex<BTreeMap<String, Result<Vec<u8>, ImageLoadError>>>,
    calls: Mutex<Vec<String>>,
    /// Abrufe antworten nie (Prüfung des Abbruchs).
    hang: bool,
    /// Alle Bilder leiten auf einen fremden Host weiter.
    foreign_target: bool,
    dropped: Arc<AtomicUsize>,
}

struct Guard(Arc<AtomicUsize>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Loader {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn set(&self, url: &str, answer: Result<Vec<u8>, ImageLoadError>) {
        self.answers.lock().unwrap().insert(url.into(), answer);
    }
}

impl ImageLoader for Loader {
    fn load<'a>(&'a self, url: &'a str) -> ImageLoad<'a> {
        Box::pin(async move {
            self.calls.lock().unwrap().push(url.to_string());
            let _ended = Guard(self.dropped.clone());
            if self.hang {
                std::future::pending::<()>().await;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
            self.answers
                .lock()
                .unwrap()
                .get(url)
                .cloned()
                .unwrap_or_else(|| Ok(png(64, 10)))
                .map(ImageBytes)
        })
    }

    fn load_following<'a>(&'a self, url: &'a str, foreign_redirects: bool) -> ImageLoad<'a> {
        if self.foreign_target && !foreign_redirects {
            return Box::pin(async { Err(ImageLoadError::Redirects) });
        }
        self.load(url)
    }
}

fn entry(url_id: i64, name: &str, alt: Option<&str>) -> ImageAiFields {
    ImageAiFields {
        url_id,
        url: format!("http://ai.test:8080/images/{name}"),
        internal: true,
        status_code: Some(200),
        content_type: Some("image/png".into()),
        size_bytes: Some(500_000),
        dimensions: None,
        alt: alt.map(str::to_string),
        context: Some(format!("Umgebung {name}")),
        page_url: "http://ai.test:8080/".into(),
        pages: 1,
        ..Default::default()
    }
}

/// Wie die Fixture-Site: 2 passende Alt-Texte, „IMG_2034“, dekorativ, ohne Attribut, SVG.
fn six() -> Vec<ImageAiFields> {
    let mut svg = entry(106, "map.svg", Some("Karte"));
    svg.content_type = Some("image/svg+xml".into());
    vec![
        entry(101, "pack.png", Some("Wanderrucksack")),
        entry(102, "trail.jpg", Some("Wanderweg")),
        entry(103, "boots.webp", Some("IMG_2034")),
        entry(104, "decoration.gif", Some("")),
        entry(105, "forest.png", None),
        svg,
    ]
}

struct Kit {
    mock: Mock,
    _dir: TempDir,
    path: PathBuf,
    loader: Arc<Loader>,
    env: RunEnv,
    cfg: CrawlConfig,
    entries: Vec<ImageAiFields>,
    external: bool,
}

fn library_question(id: &str) -> Value {
    serde_json::to_value(
        os_ai::decisions::library::bundled()
            .unwrap()
            .into_iter()
            .find(|q| q.id == id)
            .unwrap(),
    )
    .unwrap()
}

async fn kit(entries: Vec<ImageAiFields>, loader: Loader) -> Kit {
    let mock = Mock::start().await;
    let dir = tmp("bild");
    let path = crawl_file(&dir.0, &[]);
    let f = os_store::CrawlFile::open(&path, os_store::OpenMode::ReadWrite).unwrap();
    for e in &entries {
        f.conn()
            .execute(
                "INSERT OR IGNORE INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length) \
                 VALUES(?1,?2,?2,'http://ai.test:8080',?3,'Done','Link',1,?4)",
                (e.url_id, &e.url, e.internal, e.url.len() as i64),
            )
            .unwrap();
    }
    drop(f);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    Kit {
        env,
        mock,
        _dir: dir,
        path,
        loader: Arc::new(loader),
        cfg: config(&[library_question(ALT)], 5_000_000),
        entries,
        external: false,
    }
}

impl Kit {
    fn images(&self) -> RunImages {
        RunImages {
            entries: self.entries.clone(),
            include_external: self.external,
            loader: Some(self.loader.clone()),
        }
    }
    fn job(&self, confirmation: JobConfirmation) -> DecisionsJob {
        job(&self.path, &self.cfg, &[], confirmation)
    }
    async fn run(&self) -> JobOutcome {
        run_decisions_with(
            &self.env,
            self.job(JobConfirmation::Confirmed),
            Some(self.images()),
        )
        .await
        .unwrap()
    }
    fn counts(&self, id: &str) -> BTreeMap<String, u64> {
        counts(&self.path, id)
    }
    fn requests(&self) -> usize {
        decisions_posts(&self.mock)
    }
    fn detail(&self, url_id: i64, alt: &str) -> Option<String> {
        let f = os_store::CrawlFile::open(&self.path, os_store::OpenMode::ReadOnly).unwrap();
        let hash = os_ai::cache::params_hash(&json!({ "alt": alt }));
        os_store::ai::answers::status_detail(f.conn(), url_id, ALT, "1.0.0", &hash).unwrap()
    }
}

fn map(pairs: &[(&str, u64)]) -> BTreeMap<String, u64> {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

// spec: AI-056
// spec: AI-026
// spec: AI-030
// 6 Bilder → 3 Requests; dekorativ und ohne Alt `Skipped (empty input)`, SVG `Skipped (unsupported format)`. Ein Abruf je
// benötigtem Bild, je Request genau ein Bild als Base64-Data-URL; Einträge an der Bild-URL mit Alt-Text in `params_json`.
#[tokio::test]
async fn six_images_give_three_requests_and_one_load_each() {
    let k = kit(six(), Loader::default()).await;
    let out = k.run().await;
    assert_eq!(out.end, RunEnd::Completed);
    assert_eq!(
        k.counts(ALT),
        map(&[
            ("Success", 3),
            ("Skipped (empty input)", 2),
            ("Skipped (unsupported format)", 1),
        ])
    );
    let mut calls = k.loader.calls();
    calls.sort();
    assert_eq!(calls.len(), 3, "{calls:?}");
    let bodies = k.mock.bodies(DECISIONS);
    assert_eq!(bodies.len(), 3);
    for b in &bodies {
        let parts = b["input"][0]["content"].as_array().unwrap();
        let images: Vec<&Value> = parts
            .iter()
            .filter(|p| p["type"] == "input_image")
            .collect();
        assert_eq!(images.len(), 1);
        assert!(images[0]["image_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        assert!(!b.to_string().contains("ai.test"), "keine Adresse gesendet");
    }
    let f = os_store::CrawlFile::open(&k.path, os_store::OpenMode::ReadOnly).unwrap();
    let rows = os_store::ai::answers::list_for_url(f.conn(), 101).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].params_json, r#"{"alt":"Wanderrucksack"}"#);
    assert_eq!(out.images.loaded, 3);
    // Nachtrag 23.12.2026, Punkt 13: auch die schon aus dem Crawl bekannten Ausschlüsse (dekorativ, ohne Alt, SVG).
    assert_eq!(out.images.skipped, 3);
    assert!(out
        .notices
        .contains(&RunNotice::ImagesLoaded { stats: out.images }));
}

// spec: AI-056
// spec: AI-026
// Dasselbe Bild mit zwei Alt-Texten → 2 KI-Requests, 1 Abruf, 2 Einträge; zwei Fragen zu einem Bild → ebenfalls 1 Abruf.
// Eine Frage ohne `alt` hat je Bild-URL einen Eintrag.
#[tokio::test]
async fn one_load_per_image_for_several_alt_texts_and_questions() {
    let entries = vec![
        entry(101, "pack.png", Some("Rucksack")),
        entry(101, "pack.png", Some("Ein roter Rucksack")),
    ];
    let mut k = kit(entries, Loader::default()).await;
    let mut plain = question_json("alt-fits");
    plain["id"] = json!("shows-product");
    plain["name"] = json!("Shows Product");
    plain["inputs"] = json!(["image", "url"]);
    k.cfg = config(&[library_question(ALT), plain], 5_000_000);
    k.run().await;
    assert_eq!(k.loader.calls().len(), 1);
    assert_eq!(k.counts(ALT), map(&[("Success", 2)]));
    assert_eq!(k.counts("shows-product"), map(&[("Success", 1)]));
    assert_eq!(k.requests(), 3);
}

// spec: AI-020
// spec: AI-026
// 503 nach allen Wiederholungen: ein Abruf für alle Einträge, `Skipped (image unavailable)` mit Detail, kein „Errors“; ein
// neuer Lauf versucht genau diese Einträge wieder und leert den Detailgrund.
#[tokio::test]
async fn an_unavailable_image_is_not_retried_in_the_run_but_in_the_next_one() {
    let entries = vec![
        entry(101, "pack.png", Some("A")),
        entry(101, "pack.png", Some("B")),
        entry(102, "trail.jpg", Some("C")),
    ];
    let k = kit(entries, Loader::default()).await;
    let url = "http://ai.test:8080/images/pack.png";
    k.loader.set(url, Err(ImageLoadError::Http(503)));
    let out = k.run().await;
    assert_eq!(k.loader.calls().iter().filter(|c| *c == url).count(), 1);
    assert_eq!(
        k.counts(ALT),
        map(&[("Success", 1), ("Skipped (image unavailable)", 2)])
    );
    assert_eq!(k.detail(101, "A").as_deref(), Some("http_503"));
    assert_eq!((out.images.loaded, out.images.unavailable), (1, 1));
    assert!(!os_ai::decisions::exec::is_error_status(
        "Skipped (image unavailable)"
    ));

    k.loader.set(url, Ok(png(64, 77)));
    k.run().await;
    assert_eq!(k.loader.calls().len(), 3, "nur das fehlende Bild neu");
    assert_eq!(k.counts(ALT), map(&[("Success", 3)]));
    assert_eq!(k.detail(101, "A"), None);
}

/// Antwort des Laders, erwarteter Status, erwarteter Detailgrund.
type LoadCase = (
    Result<Vec<u8>, ImageLoadError>,
    &'static str,
    Option<&'static str>,
);

// spec: AI-026
// Jeder Detailgrund aus AI-020 und die eigenen Statuswerte nach dem Laden, je ohne Request.
#[tokio::test]
async fn load_errors_and_formats_map_to_their_status_without_a_request() {
    let cases: Vec<LoadCase> = vec![
        (
            Err(ImageLoadError::Robots),
            "Skipped (image unavailable)",
            Some("robots"),
        ),
        (
            Err(ImageLoadError::PrivateTarget),
            "Skipped (image unavailable)",
            Some("private_target"),
        ),
        (
            Err(ImageLoadError::Auth),
            "Skipped (image unavailable)",
            Some("auth"),
        ),
        (
            Err(ImageLoadError::Redirects),
            "Skipped (image unavailable)",
            Some("redirects"),
        ),
        (
            Err(ImageLoadError::Timeout),
            "Skipped (image unavailable)",
            Some("timeout"),
        ),
        (
            Err(ImageLoadError::Connection),
            "Skipped (image unavailable)",
            Some("connection"),
        ),
        (
            Err(ImageLoadError::Http(404)),
            "Skipped (image unavailable)",
            Some("http_404"),
        ),
        (
            Err(ImageLoadError::TooLarge),
            "Skipped (image too large)",
            None,
        ),
        (Ok(png(4, 1)), "Skipped (image too small)", None),
        (
            Ok(b"<html>Anmelden</html>".to_vec()),
            "Skipped (unsupported format)",
            None,
        ),
    ];
    let entries = (0..cases.len())
        .map(|i| entry(200 + i as i64, &format!("{i}.png"), Some("Alt")))
        .collect();
    let k = kit(entries, Loader::default()).await;
    for (i, (answer, ..)) in cases.iter().enumerate() {
        k.loader.set(
            &format!("http://ai.test:8080/images/{i}.png"),
            answer.clone(),
        );
    }
    k.run().await;
    assert_eq!(k.requests(), 0);
    let f = os_store::CrawlFile::open(&k.path, os_store::OpenMode::ReadOnly).unwrap();
    for (i, (_, status, detail)) in cases.iter().enumerate() {
        let id = 200 + i as i64;
        let rows = os_store::ai::answers::list_for_url(f.conn(), id).unwrap();
        assert_eq!(rows[0].status, *status, "Fall {i}");
        assert_eq!(k.detail(id, "Alt").as_deref(), *detail, "Fall {i}");
    }
}

fn consent(fields: &[InputField]) -> ConsentGate {
    let gate = ConsentGate::dialog(ConsentBook::new());
    let key = ConsentKey::new(
        "openai",
        "decision-vision",
        FieldSet::new(fields.iter().copied()),
    );
    gate.grant(key, 1, None).unwrap();
    gate
}

// spec: AI-018
// spec: AI-026
// Je Fall 0 Bildabrufe und 0 KI-Requests: keine Einwilligung, Einwilligung ohne Bilder, Kosten nicht bestätigt, kein
// Modell mit Bildfähigkeit, Schlüssel fehlt, Budget 0 bei bezahltem Modell, Preis unbekannt.
#[tokio::test]
async fn nothing_is_loaded_while_a_step_before_loading_fails() {
    let one = || vec![entry(101, "pack.png", Some("Rucksack"))];
    let expect = |k: &Kit, status: &str| {
        assert_eq!(k.counts(ALT), map(&[(status, 1)]));
        assert_eq!(k.loader.calls(), Vec::<String>::new(), "{status}");
        assert_eq!(k.requests(), 0, "{status}");
    };
    for gate in [
        ConsentGate::cli(false),
        consent(&[InputField::Alt, InputField::ImageContext]),
    ] {
        let mut k = kit(one(), Loader::default()).await;
        k.env.consent = gate;
        k.run().await;
        expect(&k, "Pending (consent)");
    }
    let mut k = kit(one(), Loader::default()).await;
    k.env.threshold = MicroUsd(0);
    let out = run_decisions_with(
        &k.env,
        k.job(JobConfirmation::Unconfirmed),
        Some(k.images()),
    )
    .await
    .unwrap();
    assert_eq!(out.end, RunEnd::NeedsConfirmation);
    expect(&k, "Pending (confirmation)");

    let mut k = kit(one(), Loader::default()).await;
    for m in &mut k.env.provider_states.get_mut("openai").unwrap().models {
        // Der Decisions-Weg nimmt Bilder immer an (AI-004); ohne ihn ist das Modell nicht bildfähig.
        m.model.capabilities.decisions = false;
        m.model.capabilities.vision = false;
    }
    k.run().await;
    expect(&k, "Skipped (no capable model)");

    let mut k = kit(one(), Loader::default()).await;
    k.env.provider_states.clear();
    k.env.providers.keys.clear();
    k.run().await;
    assert_eq!(k.loader.calls(), Vec::<String>::new());
    assert_eq!(k.counts(ALT).get("Success"), None);

    let mut k = kit(one(), Loader::default()).await;
    k.cfg = config(&[library_question(ALT)], 0);
    k.run().await;
    expect(&k, "Budget exceeded");

    let mut k = kit(one(), Loader::default()).await;
    k.env.prices = Arc::new(|_: &str, _: &str, _: &str| None);
    k.run().await;
    expect(&k, "Skipped (price unknown)");
}

// spec: AI-026
// spec: AI-018
// Externe Bilder: Standard → kein Abruf, `Skipped (scope)`. Option an, Einwilligung nur für eigene Bilder → erneut fragen,
// weiter kein externer Abruf; mit `external_image` → geladen (der frühere Ausschluss wird wieder aufgenommen).
#[tokio::test]
async fn external_images_need_the_option_and_their_own_consent() {
    let mut foreign = entry(301, "x.png", Some("Fremd"));
    foreign.url = "http://cdn-extern.test/x.png".into();
    foreign.internal = false;
    let mut k = kit(
        vec![entry(101, "pack.png", Some("Eigen")), foreign],
        Loader::default(),
    )
    .await;
    let own = [InputField::Image, InputField::Alt, InputField::ImageContext];
    k.env.consent = consent(&own);
    k.run().await;
    assert_eq!(
        k.counts(ALT),
        map(&[("Success", 1), ("Skipped (scope)", 1)])
    );
    k.external = true;
    k.run().await;
    assert_eq!(
        k.counts(ALT),
        map(&[("Success", 1), ("Pending (consent)", 1)])
    );
    assert_eq!(k.loader.calls().len(), 1, "nur das eigene Bild");
    k.env.consent = consent(&[own[0], own[1], own[2], InputField::ExternalImage]);
    k.run().await;
    assert_eq!(k.counts(ALT), map(&[("Success", 2)]));
    assert_eq!(k.loader.calls()[1], "http://cdn-extern.test/x.png");
}

// spec: AI-018
// spec: AI-026
// Ein internes Bild leitet auf einen fremden Host weiter: nur mit Option und Einwilligung für `external_image`, sonst
// `Skipped (image unavailable)` mit `redirects` und ohne Request.
#[tokio::test]
async fn foreign_redirects_need_the_option_and_the_consent() {
    let own = [InputField::Image, InputField::Alt, InputField::ImageContext];
    let all = [own[0], own[1], own[2], InputField::ExternalImage];
    for (option, fields, allowed) in [
        (false, &all[..], false),
        (true, &own[..], false),
        (true, &all[..], true),
    ] {
        let loader = Loader {
            foreign_target: true,
            ..Loader::default()
        };
        let mut k = kit(vec![entry(101, "pack.png", Some("Eigen"))], loader).await;
        k.external = option;
        k.env.consent = consent(fields);
        k.run().await;
        if allowed {
            assert_eq!(k.counts(ALT), map(&[("Success", 1)]));
        } else {
            assert_eq!(k.counts(ALT), map(&[("Skipped (image unavailable)", 1)]));
            assert_eq!(k.detail(101, "Eigen").as_deref(), Some("redirects"));
            assert_eq!((k.loader.calls().len(), k.requests()), (0, 0));
        }
    }
}

// spec: AI-018
// spec: AI-026
// Zwei Fragen zu einem Bild, nur eine mit Einwilligung für fremde Hosts: Das Bild vom fremden Host geht nur für sie hinaus.
#[tokio::test]
async fn a_foreign_image_is_sent_only_for_the_questions_with_that_consent() {
    let loader = Loader {
        foreign_target: true,
        ..Loader::default()
    };
    let mut k = kit(vec![entry(101, "pack.png", Some("Eigen"))], loader).await;
    let mut plain = question_json("alt-fits");
    plain["id"] = json!("shows-product");
    plain["name"] = json!("Shows Product");
    plain["inputs"] = json!(["image", "url"]);
    k.cfg = config(&[library_question(ALT), plain], 5_000_000);
    k.external = true;
    k.env.consent = consent(&[
        InputField::Image,
        InputField::Alt,
        InputField::ImageContext,
        InputField::ExternalImage,
    ]);
    let without = FieldSet::new([InputField::Image, InputField::Url]);
    k.env
        .consent
        .grant(
            ConsentKey::new("openai", "decision-vision", without),
            2,
            None,
        )
        .unwrap();
    k.run().await;
    assert_eq!(k.counts(ALT), map(&[("Success", 1)]));
    assert_eq!(
        k.counts("shows-product"),
        map(&[("Skipped (image unavailable)", 1)])
    );
    assert_eq!((k.loader.calls().len(), k.requests()), (1, 1));
}

// spec: AI-026
// spec: AI-020
// Pause, Stopp und Abbruch beenden laufende Bildabrufe sofort: Der Lauf endet, die Einträge bleiben `Pending`, ohne
// Request. Höchstens vier Bilder zugleich.
#[tokio::test]
async fn pause_stop_and_abort_cancel_running_loads() {
    for (which, end) in [
        ("pause", RunEnd::Paused),
        ("stop", RunEnd::Stopped),
        ("abort", RunEnd::Aborted),
    ] {
        let entries: Vec<ImageAiFields> = (0..9)
            .map(|i| entry(100 + i, &format!("{i}.png"), Some("Alt")))
            .collect();
        let k = kit(
            entries,
            Loader {
                hang: true,
                ..Loader::default()
            },
        )
        .await;
        let steer = async {
            while k.loader.calls().len() < 4 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            match which {
                "pause" => os_ai::run::controls().pause(&k.path),
                "stop" => os_ai::run::controls().stop(&k.path),
                _ => os_ai::run::controls().abort(&k.path),
            }
        };
        let (out, ()) = tokio::time::timeout(Duration::from_secs(20), async {
            tokio::join!(k.run(), steer)
        })
        .await
        .expect("Lauf endet, obwohl kein Abruf antwortet");
        assert_eq!(out.end, end);
        assert_eq!(k.loader.calls().len(), 4, "höchstens vier Bilder zugleich");
        assert_eq!(
            k.loader.dropped.load(Ordering::SeqCst),
            4,
            "{which}: abgebrochen"
        );
        assert_eq!(k.counts(ALT), map(&[("Pending", 9)]));
        assert_eq!(k.requests(), 0);
    }
}

// spec: AI-012
// Voranschlag: lädt nichts und sendet nichts, zählt ohne bekannte Ausschlüsse, nennt Bilder, Hosts und Größe; ohne Beleg
// 5.000 Tokens je Bild mit Vermerk, mit Raster nach den bekannten Maßen.
#[tokio::test]
async fn the_estimate_counts_images_without_loading_them() {
    let k = kit(six(), Loader::default()).await;
    let estimate = |k: &Kit| {
        estimate_decisions_with(
            &k.env,
            &k.job(JobConfirmation::Unconfirmed),
            Some(&k.images()),
        )
        .unwrap()
    };
    let e = estimate(&k);
    assert_eq!(e.tasks.len(), 1);
    assert_eq!(e.tasks[0].estimate.items, 3);
    assert_eq!(
        e.images,
        Some(ImageReload {
            images: 3,
            hosts: 1,
            bytes: 1_500_000,
            rough_tokens: true,
        })
    );
    let rough = e.tasks[0].estimate.est_input_tokens;
    assert!((15_000..16_500).contains(&rough), "{rough}");
    assert!(k.loader.calls().is_empty() && k.requests() == 0);
    assert!(k.counts(ALT).is_empty(), "schreibt nichts");

    struct Grid;
    impl os_ai::decisions::exec::PriceLookup for Grid {
        fn rates(&self, p: &str, m: &str, e: &str) -> Option<os_ai::cost::Rates> {
            os_ai::decisions::exec::PriceLookup::rates(&d01::TestPrices, p, m, e)
        }
        fn image_tokens(&self, _: &str, _: &str, _: &str) -> Option<os_ai::catalog::ImageTokens> {
            serde_json::from_value(json!({
                "patch_px": 28, "factor": 1, "max_edge_px": 2576, "max_tokens": 4784,
                "source_url": "Test", "verified_at": "2026-12-22"
            }))
            .ok()
        }
    }
    let tokens = |dims| {
        let mut one = entry(101, "pack.png", Some("Rucksack"));
        one.dimensions = dims;
        one
    };
    let mut known = kit(vec![tokens(Some((1_000, 1_000)))], Loader::default()).await;
    known.env.prices = Arc::new(Grid);
    let mut unknown = kit(vec![tokens(None)], Loader::default()).await;
    unknown.env.prices = Arc::new(Grid);
    let a = estimate(&known);
    let b = estimate(&unknown);
    assert_eq!(
        b.tasks[0].estimate.est_input_tokens - a.tasks[0].estimate.est_input_tokens,
        1_369 - 1_296
    );
    assert!(!a.images.unwrap().rough_tokens);
}

// spec: AI-012
// spec: AI-015
// Nach einem Lauf zählt der Voranschlag das vorhandene Ergebnis desselben Modells und Alt-Texts als `Cached`; ein erneuter
// Lauf über alles lädt das Bild und nimmt das Ergebnis aus dem Cache (Byte-Hash), ohne Request.
#[tokio::test]
async fn cached_results_count_in_the_estimate_and_save_the_request() {
    let k = kit(
        vec![entry(101, "pack.png", Some("Rucksack"))],
        Loader::default(),
    )
    .await;
    k.run().await;
    let mut again = k.job(JobConfirmation::Confirmed);
    again.selection = os_ai::decisions::exec::Selection::All;
    let e = estimate_decisions_with(&k.env, &again, Some(&k.images())).unwrap();
    assert_eq!(
        (e.tasks[0].estimate.items, e.tasks[0].estimate.cached),
        (1, 1)
    );
    assert_eq!(e.images.unwrap().images, 0);
    let out = run_decisions_with(&k.env, again, Some(k.images()))
        .await
        .unwrap();
    assert_eq!(k.requests(), 1);
    assert_eq!(out.images.loaded, 1);
    assert_eq!(k.counts(ALT).values().sum::<u64>(), 1);
}

// spec: AI-026
// Während des Crawls laufen Bildfragen nie: keine Einträge, kein Request, ein Hinweis; die Seitenfrage läuft.
#[tokio::test]
async fn image_questions_wait_for_the_end_of_the_crawl() {
    let mock = Mock::start().await;
    let dir = tmp("bild-queue");
    let pages: Vec<_> = site_pages("site").into_iter().take(2).collect();
    let path = crawl_file(&dir.0, &pages);
    let cfg = config(&[t_page_type(), library_question(ALT)], 5_000_000);
    let env = env(&mock, &["openai"], NO_CONFIRMATION);
    let session = os_ai::run::DecisionQueue::new(Arc::new(move |_, _| Ok(env.clone())))
        .begin(AiQueueStart {
            crawl_file: path.clone(),
            config: cfg,
            resumed: false,
            owner_kind: "app",
            existing: None,
        })
        .unwrap();
    for p in &pages {
        session.page(p.clone());
    }
    session.end(AiQueueEnd::Drain).await;
    assert_eq!(counts(&path, "t-page-type").get("Success"), Some(&2));
    assert!(counts(&path, ALT).is_empty());
    assert!(os_ai::run::notes()
        .iter()
        .any(|n| n.contains(ALT) && n.contains(IMAGE_AFTER_CRAWL_DE)));
    assert_eq!(
        IMAGE_AFTER_CRAWL_EN,
        "Image questions run after the crawl (Start AI analysis)."
    );
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            files(&e.path(), out);
        } else {
            out.push(e.path());
        }
    }
}

// spec: AI-026
// Nichts bleibt: Weder die Bytefolge im Bild noch ihre Base64-Form steht nach dem Lauf in Crawl-Datei, WAL oder
// Laufverzeichnis, in den Notizen des Laufs oder in `Debug`-Ausgaben.
#[tokio::test]
async fn image_bytes_never_reach_the_disk_or_debug_output() {
    // Eigener Block vor IEND (keine Metadaten nach AI-026): Das Bild bleibt gültig und geht unverändert hinaus.
    let marker = b"MARK-IMG-026-MARK-IMG-026-MARK-IMG-026";
    let mut bytes = png(64, 200);
    let mut chunk = (marker.len() as u32 + 2).to_be_bytes().to_vec();
    let mut body = b"abNac\0".to_vec();
    body.extend_from_slice(marker);
    let crc = {
        let mut c = !0u32;
        for b in &body {
            c ^= u32::from(*b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    };
    chunk.extend(body);
    chunk.extend(crc.to_be_bytes());
    let at = bytes.len() - 12;
    bytes.splice(at..at, chunk);
    let k = kit(
        vec![entry(101, "pack.png", Some("Rucksack"))],
        Loader::default(),
    )
    .await;
    k.loader
        .set("http://ai.test:8080/images/pack.png", Ok(bytes.clone()));
    let out = k.run().await;
    assert_eq!(k.counts(ALT), map(&[("Success", 1)]));
    let sent = k.mock.bodies(DECISIONS)[0].to_string();
    let base64 = os_ai::adapters::openai_responses::image::encode_base64(&bytes);
    assert!(sent.contains(&base64), "Gegenprobe: gesendet");
    let needle = base64[base64.len() / 2..base64.len() / 2 + 40].to_string();
    let mut found = Vec::new();
    files(k.path.parent().unwrap(), &mut found);
    assert!(!found.is_empty());
    let has = |hay: &[u8], n: &[u8]| hay.windows(n.len()).any(|w| w == n);
    for f in found {
        let content = std::fs::read(&f).unwrap();
        assert!(!has(&content, marker), "{}", f.display());
        assert!(!has(&content, needle.as_bytes()), "{}", f.display());
    }
    let text = format!(
        "{out:?} {:?} {:?}",
        os_ai::run::notes(),
        ImageBytes(bytes.clone())
    );
    assert!(!text.contains(&needle) && !text.contains("MARK-IMG"));
    assert_eq!(
        out.images,
        ImageStats {
            loaded: 1,
            bytes: bytes.len() as u64,
            unavailable: 0,
            skipped: 0
        }
    );
}

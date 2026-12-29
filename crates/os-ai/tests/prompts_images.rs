//! Eigene Prompts mit der Eingabe „Bild“ (04 INTEG-163; 08 AI-012, AI-013, AI-015, AI-018, AI-026) gegen den ai-mock und einen Lader
//! im Speicher, der jeden Abruf zählt. Die Bilder sind erzeugte Grafiken.
mod prompts_support;

use std::sync::{Arc, Mutex};

use os_ai::catalog::AvailableModel;
use os_ai::decisions::exec::{ImageReload, ImageStats, RunEnd};
use os_ai::policy::{ConsentBook, ConsentGate, ConsentKey, FieldSet, InputField};
use os_ai::run::{JobConfirmation, RunEnv};
use os_ai::tasks::prompts::run::{
    estimate_prompts_with, run_prompts, run_prompts_with, PromptsError, PromptsOutcome,
};
use os_model::ai::hook::{
    ImageAiFields, ImageBytes, ImageLoad, ImageLoadError, ImageLoader, RunImages,
};
use os_model::ai::prompts::PromptIssue;
use os_model::budget::MicroUsd;
use os_model::CrawlConfig;
use os_store::ai::prompt_results as store;
use os_store::{CrawlFile, OpenMode};
use prompts_support::cs::rs::d01::{self, RESPONSES};
use prompts_support::*;
use serde_json::{json, Value};

const PACK: i64 = 101;
const MAP: i64 = 102;
const FOREIGN: i64 = 103;

fn png() -> Vec<u8> {
    let pixels = image::RgbImage::from_pixel(64, 64, image::Rgb([10, 90, 30]));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(pixels)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

#[derive(Default)]
struct Loader {
    calls: Mutex<Vec<String>>,
    /// Alle Bilder leiten auf einen fremden Host weiter.
    foreign_target: bool,
}

impl ImageLoader for Loader {
    fn load<'a>(&'a self, url: &'a str) -> ImageLoad<'a> {
        Box::pin(async move {
            self.calls.lock().unwrap().push(url.to_string());
            Ok(ImageBytes(png()))
        })
    }
    fn load_following<'a>(&'a self, url: &'a str, foreign_redirects: bool) -> ImageLoad<'a> {
        if self.foreign_target && !foreign_redirects {
            return Box::pin(async { Err(ImageLoadError::Redirects) });
        }
        self.load(url)
    }
}

struct Kit {
    b: Bench,
    env: RunEnv,
    loader: Arc<Loader>,
    images: RunImages,
}

/// Eine Seite, ein eigenes PNG, ein eigenes SVG und ein PNG auf einem fremden Host.
async fn kit(loader: Loader) -> Kit {
    let b = Bench::new(vec![page(1, "Eins", "Text eins", "")]).await;
    let entry = |url_id, url: &str, internal, content_type: &str| ImageAiFields {
        url_id,
        url: url.into(),
        internal,
        status_code: Some(200),
        content_type: Some(content_type.into()),
        size_bytes: Some(500),
        dimensions: Some((64, 64)),
        ..ImageAiFields::default()
    };
    let entries = vec![
        entry(
            PACK,
            "http://ai.test:8080/images/pack.png",
            true,
            "image/png",
        ),
        entry(
            MAP,
            "http://ai.test:8080/images/map.svg",
            true,
            "image/svg+xml",
        ),
        entry(FOREIGN, "http://cdn-extern.test/x.png", false, "image/png"),
    ];
    let file = CrawlFile::open(&b.path, OpenMode::ReadWrite).unwrap();
    for e in &entries {
        file.conn()
            .execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,content_class,status_code) \
                 VALUES(?1,?2,?2,'http://ai.test:8080',?3,'Done','Link',1,?4,'Images',200)",
                (e.url_id, &e.url, e.internal, e.url.len() as i64),
            )
            .unwrap();
    }
    drop(file);
    let mut env = b.env();
    let model = |vision| AvailableModel {
        model: d01::model(
            "openai",
            if vision { "gpt-6-luna" } else { "nur-text" },
            "responses",
            d01::caps(false, vision, false),
        ),
        max_output_tokens: None,
    };
    env.provider_states = d01::providers(&["openai"], vec![model(true), model(false)]);
    let loader = Arc::new(loader);
    let images = RunImages {
        entries,
        include_external: false,
        loader: Some(loader.clone()),
    };
    Kit {
        b,
        env,
        loader,
        images,
    }
}

fn picture(id: &str, patch: Value) -> Value {
    let mut p = prompt(
        id,
        json!({"input": {"type": "image"}, "prompt": "Beschreibe {{url}}"}),
    );
    for (k, v) in patch.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

impl Kit {
    async fn run(&self, cfg: &CrawlConfig, confirmation: JobConfirmation) -> PromptsOutcome {
        let mut job = self.b.job(cfg);
        job.confirmation = confirmation;
        run_prompts_with(&self.env, &job, Some(&self.images))
            .await
            .unwrap()
    }
    fn status(&self, cfg: &CrawlConfig, index: usize, url_id: i64) -> Option<String> {
        let rows = self.b.results(cfg, index);
        rows.into_iter()
            .find(|r| r.url_id == url_id)
            .map(|r| r.status)
    }
    fn loads(&self) -> usize {
        self.loader.calls.lock().unwrap().len()
    }
    fn requests(&self) -> usize {
        self.b.mock.bodies(RESPONSES).len()
    }
    fn consent(&mut self, fields: &[InputField]) {
        let gate = ConsentGate::dialog(ConsentBook::new());
        let key = ConsentKey::new("openai", "prompt", FieldSet::new(fields.iter().copied()));
        gate.grant(key, 1, None).unwrap();
        self.env.consent = gate;
    }
}

// spec: INTEG-163
// spec: AI-026
// spec: AI-015
// Einträge sind Bild-URLs, nicht Seiten. Zwei Prompts brauchen dasselbe Bild: ein Abruf, je Prompt ein Request mit Text und Bild als
// Base64. SVG und fremde Bilder werden nicht geladen.
#[tokio::test]
async fn an_image_is_loaded_once_and_sent_with_the_prompt() {
    let k = kit(Loader::default()).await;
    let cfg = config(&[
        picture("a", json!({})),
        picture("b", json!({"prompt": "Welche Farbe?"})),
        prompt("seite", json!({})),
    ]);
    let out = k.run(&cfg, JobConfirmation::Confirmed).await;
    assert_eq!((out.end, out.requests), (RunEnd::Completed, 3));
    assert_eq!(k.loads(), 1);
    assert_eq!(k.status(&cfg, 0, PACK).as_deref(), Some("Success"));
    assert_eq!(k.status(&cfg, 0, 1), None, "keine Seite");
    assert_eq!(k.status(&cfg, 2, PACK), None, "kein Bild");
    assert_eq!(
        k.status(&cfg, 0, MAP).as_deref(),
        Some("Skipped (unsupported format)")
    );
    assert_eq!(
        k.status(&cfg, 1, FOREIGN).as_deref(),
        Some("Skipped (scope)")
    );
    let bodies = k.b.mock.bodies(RESPONSES);
    let with_image: Vec<&Value> = bodies
        .iter()
        .map(|b| &b["input"][0]["content"])
        .filter(|c| {
            c.as_array()
                .unwrap()
                .iter()
                .any(|p| p["type"] == "input_image")
        })
        .collect();
    assert_eq!(with_image.len(), 2);
    assert_eq!(
        with_image[0][0],
        json!({"type": "input_text", "text": "Beschreibe http://ai.test:8080/images/pack.png"})
    );
    assert!(with_image[0][1]["image_url"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    let stats = out.images.unwrap();
    assert_eq!((stats.loaded, stats.unavailable, stats.skipped), (1, 0, 2));

    // Unverändert: weder Abruf noch Request.
    let again = k.run(&cfg, JobConfirmation::Confirmed).await;
    assert_eq!((again.requests, k.loads()), (0, 1));
    assert_eq!(again.images.unwrap().loaded, 0);
}

// spec: AI-012
// spec: AI-026
// Der Voranschlag lädt nichts, zählt nur sendbare Bilder und rechnet ihre Tokens ein.
#[tokio::test]
async fn the_estimate_counts_images_without_loading_them() {
    let k = kit(Loader::default()).await;
    let cfg = config(&[picture("a", json!({})), picture("b", json!({}))]);
    let (rows, reload) = estimate_prompts_with(&k.env, &k.b.job(&cfg), Some(&k.images)).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].requests, rows[0].estimate.items), (1, 1));
    assert!(rows[0].estimate.est_input_tokens > 50, "{rows:?}");
    let reload = reload.unwrap();
    assert_eq!(
        reload,
        ImageReload {
            images: 1,
            hosts: 1,
            bytes: 500,
            rough_tokens: reload.rough_tokens,
        }
    );
    assert_eq!((k.loads(), k.requests()), (0, 0));
}

// spec: AI-018
// spec: AI-013
// spec: AI-012
// spec: AI-026
// Je Fall 0 Bildabrufe und 0 Requests: Einwilligung ohne Bilder, Kosten nicht bestätigt, Budget aufgebraucht, Modell ohne
// Bildfähigkeit.
#[tokio::test]
async fn nothing_is_loaded_before_every_other_check_has_passed() {
    for case in ["consent", "confirmation", "budget", "model"] {
        let mut k = kit(Loader::default()).await;
        let mut cfg = config(&[picture("a", json!({}))]);
        let mut confirmation = JobConfirmation::Confirmed;
        let want = match case {
            "consent" => {
                k.consent(&[InputField::Url]);
                "Pending (consent)"
            }
            "confirmation" => {
                k.env.threshold = MicroUsd(1);
                confirmation = JobConfirmation::Unconfirmed;
                "Pending (confirmation)"
            }
            "budget" => {
                cfg.ai.budget.crawl = MicroUsd(1);
                "Budget exceeded"
            }
            _ => {
                cfg = config(&[picture("a", json!({"model": "nur-text"}))]);
                "Skipped (no capable model)"
            }
        };
        k.run(&cfg, confirmation).await;
        assert_eq!(k.status(&cfg, 0, PACK).as_deref(), Some(want), "{case}");
        assert_eq!((k.loads(), k.requests()), (0, 0), "{case}");
    }
}

// spec: AI-018
// spec: AI-026
// Fremde Bilder und Weiterleitungen auf fremde Hosts nur mit Option und Einwilligung für `external_image`.
#[tokio::test]
async fn foreign_images_need_the_option_and_their_own_consent() {
    let own = [InputField::Url, InputField::Image];
    let all = [own[0], own[1], InputField::ExternalImage];
    let cfg = config(&[picture("a", json!({}))]);
    let mut k = kit(Loader {
        foreign_target: true,
        ..Loader::default()
    })
    .await;
    k.consent(&all);
    k.run(&cfg, JobConfirmation::Confirmed).await;
    let unavailable = Some("Skipped (image unavailable)");
    assert_eq!(
        k.status(&cfg, 0, PACK).as_deref(),
        unavailable,
        "ohne Option"
    );
    assert_eq!(
        k.status(&cfg, 0, FOREIGN).as_deref(),
        Some("Skipped (scope)")
    );

    k.images.include_external = true;
    k.consent(&own);
    k.run(&cfg, JobConfirmation::Confirmed).await;
    assert_eq!(k.status(&cfg, 0, PACK).as_deref(), unavailable);
    assert_eq!(
        k.status(&cfg, 0, FOREIGN).as_deref(),
        Some("Pending (consent)")
    );
    assert_eq!((k.loads(), k.requests()), (0, 0));

    k.consent(&all);
    k.run(&cfg, JobConfirmation::Confirmed).await;
    for id in [PACK, FOREIGN] {
        assert_eq!(k.status(&cfg, 0, id).as_deref(), Some("Success"), "{id}");
    }
    assert_eq!((k.loads(), k.requests()), (2, 2));
}

// spec: AI-026
// Ohne Bilder des Aufrufers läuft ein solcher Prompt nicht und wird gemeldet; die übrigen laufen.
#[tokio::test]
async fn a_run_without_images_names_the_prompt_and_runs_the_others() {
    let k = kit(Loader::default()).await;
    let both = config(&[
        picture("a", json!({"name": "Farbe"})),
        prompt("seite", json!({})),
    ]);
    let out = k.b.run(&k.env, &both).await;
    assert_eq!((out.requests, out.images), (1, None::<ImageStats>));
    assert_eq!(out.notices.len(), 1);
    assert_eq!(out.notices[0].issue, PromptIssue::ImagesNotLoadable);
    assert_eq!(out.notices[0].name, "Farbe");
    let only = config(&[picture("a", json!({}))]);
    let error = run_prompts(&k.env, &k.b.job(&only)).await.unwrap_err();
    assert!(matches!(error, PromptsError::NoPrompts(n) if n.len() == 1));
    let file = k.b.file();
    let def = serde_json::from_value(only.ai.prompts[0].clone()).unwrap();
    let rows = store::list(file.conn(), "a", &store::version_of(&def)).unwrap();
    assert!(rows.is_empty());
}

//! Prompt-Bibliothek (04 INTEG-168, INTEG-169): Vorlagen gegen Schema, Umfang der Spec und den ai-mock; Rundreise einer Exportdatei.
mod prompts_support;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use os_ai::catalog::AvailableModel;
use os_ai::decisions::exec::RunEnd;
use os_ai::provider::Capabilities;
use os_ai::run::RunEnv;
use os_ai::tasks::prompts::endpoint_of;
use os_ai::tasks::prompts::library::{instantiate, PromptLibrary, BUNDLED};
use os_ai::tasks::prompts::run::run_prompts_with;
use os_model::ai::hook::{ImageAiFields, ImageBytes, ImageLoad, ImageLoader, RunImages};
use os_model::ai::prompts::{read_prompts, PromptCategory, PromptDef, PromptInput};
use os_store::{CrawlFile, OpenMode};
use prompts_support::cs::rs::d01;
use prompts_support::*;
use serde_json::{json, Value};

const PICTURE: i64 = 101;

fn schema_file() -> Value {
    let path = d01::repo_root().join("resources/ai/schemas/prompt-library.schema.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Schema der mitgelieferten Datei.
fn schema() -> jsonschema::Validator {
    jsonschema::validator_for(&schema_file()).unwrap()
}

/// Schema für Dateien von Benutzern: derselbe Aufbau ohne die Pflicht zu `minAppVersion`.
fn user_schema() -> jsonschema::Validator {
    let file = schema_file();
    let user =
        json!({"$schema": file["$schema"], "$ref": "#/$defs/userFile", "$defs": file["$defs"]});
    jsonschema::validator_for(&user).unwrap()
}

// spec: INTEG-168
// spec: INTEG-169
#[test]
fn only_the_bundled_file_must_name_the_app_version() {
    let (bundled, user) = (schema(), user_schema());
    let mut file: Value = serde_json::from_str(BUNDLED).unwrap();
    assert!(bundled.is_valid(&file));
    file["prompts"][3]
        .as_object_mut()
        .unwrap()
        .remove("minAppVersion");
    assert!(!bundled.is_valid(&file));
    assert!(user.is_valid(&file));
    // Alle anderen Regeln gelten für beide.
    file["prompts"][3]["model"] = json!("");
    assert!(!user.is_valid(&file));
    let mut extra: Value = serde_json::from_str(BUNDLED).unwrap();
    extra["apiKey"] = json!("sk-example");
    assert!(!bundled.is_valid(&extra) && !user.is_valid(&extra));
    // Eine gespeicherte Vorlage steht ohne die Angabe in der Datei des Benutzers.
    let mut library = PromptLibrary::default();
    for p in &PromptLibrary::bundled().unwrap().prompts {
        library.add(p);
    }
    let text = library.to_json();
    assert!(!text.contains("minAppVersion"));
    assert!(user.is_valid(&serde_json::from_str(&text).unwrap()));
}

// spec: INTEG-168
#[test]
fn the_bundled_file_matches_its_schema_and_ids_are_unique_per_provider() {
    let schema = schema();
    let file: Value = serde_json::from_str(BUNDLED).unwrap();
    if let Err(errors) = schema.validate(&file) {
        panic!("{:?}", errors.map(|e| e.to_string()).collect::<Vec<_>>());
    };
    // Der Leser prüft Kennungen und die Kombinationen von Anbieter, Kategorie und Eingabe (INTEG-163, INTEG-166).
    let library = PromptLibrary::bundled().unwrap();
    for p in &library.prompts {
        assert!(!p.model.is_empty() && p.other.contains_key("minAppVersion"));
    }
    for (field, value) in [
        ("category", json!("moderation")),
        ("category", json!("imageGeneration")),
        ("model", json!("")),
        ("input", json!({"type": "urlDetails", "fields": []})),
        ("apiKey", json!("sk-example")),
    ] {
        let mut wrong = file.clone();
        wrong["prompts"][1][field] = value.clone();
        assert!(!schema.is_valid(&wrong), "{field}: {value}");
    }
}

// spec: INTEG-168
#[test]
fn the_system_tab_offers_the_templates_of_the_spec() {
    let library = PromptLibrary::bundled().unwrap();
    let mut found: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
    for p in &library.prompts {
        let key = (p.id.as_str(), p.category.as_str());
        found.entry(key).or_default().push(&p.provider);
        let input = match p.id.as_str() {
            "alt-text" => PromptInput::Image,
            "meta-description" => {
                assert!(p.prompt.contains("{{page_text}}") && p.prompt.contains("155"));
                serde_json::from_value(json!({"type": "urlDetails", "fields": ["Title 1", "H1-1"]}))
                    .unwrap()
            }
            _ => PromptInput::PageText,
        };
        assert_eq!(p.input, input, "{}/{}", p.provider, p.id);
    }
    let all = vec!["openai", "gemini", "anthropic", "ollama"];
    let expected = BTreeMap::from([
        (("alt-text", "chat"), all.clone()),
        (("page-language", "chat"), all.clone()),
        (("search-intent", "chat"), all.clone()),
        (("meta-description", "chat"), all),
        (("moderation", "moderation"), vec!["openai"]),
        (
            ("page-embedding", "embeddings"),
            vec!["openai", "gemini", "ollama"],
        ),
    ]);
    assert_eq!(found, expected);
    assert_eq!(library.prompts.len(), 20);
}

struct Loader;

impl ImageLoader for Loader {
    fn load<'a>(&'a self, _: &'a str) -> ImageLoad<'a> {
        Box::pin(async {
            let pixels = image::RgbImage::from_pixel(64, 64, image::Rgb([10, 90, 30]));
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(pixels)
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
            Ok(ImageBytes(out.into_inner()))
        })
    }
}

fn picture(b: &Bench) -> RunImages {
    let url = "http://ai.test:8080/images/pack.png";
    let file = CrawlFile::open(&b.path, OpenMode::ReadWrite).unwrap();
    file.conn()
        .execute(
            "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,content_class,status_code) \
             VALUES(?1,?2,?2,'http://ai.test:8080',1,'Done','Link',1,?3,'Images',200)",
            (PICTURE, url, url.len() as i64),
        )
        .unwrap();
    RunImages {
        entries: vec![ImageAiFields {
            url_id: PICTURE,
            url: url.into(),
            internal: true,
            status_code: Some(200),
            content_type: Some("image/png".into()),
            size_bytes: Some(500),
            dimensions: Some((64, 64)),
            ..ImageAiFields::default()
        }],
        include_external: false,
        loader: Some(Arc::new(Loader)),
    }
}

/// Umgebung mit allen vier Anbietern der Vorlagen und genau deren Modellen.
fn env(b: &Bench, prompts: &[PromptDef]) -> RunEnv {
    let mut env = b.env();
    let keys = ["openai", "anthropic", "gemini"];
    env.providers
        .keys
        .insert("gemini".into(), "gemini-TEST".into());
    env.providers
        .base_urls
        .insert("gemini".into(), b.mock.url("/gemini/v1beta"));
    env.providers.ollama = true;
    let mut seen = BTreeSet::new();
    let models = prompts
        .iter()
        .filter(|p| p.category() != Some(PromptCategory::Moderation))
        .filter(|p| seen.insert((p.provider.clone(), p.model.clone())))
        .map(|p| {
            let embeddings = p.category() == Some(PromptCategory::Embeddings);
            let caps = if embeddings {
                Capabilities {
                    embeddings: true,
                    local: p.provider == "ollama",
                    ..Capabilities::default()
                }
            } else {
                Capabilities {
                    local: p.provider == "ollama",
                    ..d01::caps(false, true, false)
                }
            };
            let endpoint = endpoint_of(p, p.category().unwrap());
            AvailableModel {
                model: d01::model(&p.provider, &p.model, endpoint, caps),
                max_output_tokens: None,
            }
        })
        .collect();
    env.provider_states = d01::providers(&[&keys[..], &["ollama"]].concat(), models);
    env
}

// spec: INTEG-168
// spec: AI-007
// Alle Vorlagen, so wie „Aus Bibliothek hinzufügen“ sie anlegt, laufen über eine Seite und ein Bild. Der ai-mock schreibt seine Antwort
// als JSON-Text, daher die Anführungszeichen.
#[tokio::test]
async fn every_template_runs_against_the_mock() {
    let text = "MOCK-ID:p03-intent Zelt für zwei Personen kaufen";
    let b = Bench::new(vec![page(1, "Zelt", text, "")]).await;
    let library = PromptLibrary::bundled().unwrap();
    let mut taken = BTreeSet::new();
    let prompts: Vec<PromptDef> = library
        .prompts
        .iter()
        .map(|template| {
            let p = instantiate(template, &taken);
            taken.insert(p.id.clone());
            p
        })
        .collect();
    let values: Vec<Value> = prompts
        .iter()
        .map(|p| serde_json::to_value(p).unwrap())
        .collect();
    let cfg = config(&values);
    for entry in read_prompts(&cfg, &cfg.ai.prompts) {
        assert!(entry.issues.is_empty(), "{:?}", entry.issues);
    }
    let images = picture(&b);
    let out = run_prompts_with(&env(&b, &prompts), &b.job(&cfg), Some(&images))
        .await
        .unwrap();
    assert_eq!(
        (out.end, out.commit_errors.len()),
        (RunEnd::Completed, 0),
        "{:?}",
        out.commit_errors
    );
    for (i, p) in prompts.iter().enumerate() {
        let rows = b.results(&cfg, i);
        assert_eq!(rows.len(), 1, "{}/{}", p.provider, p.id);
        assert_eq!(rows[0].status, "Success", "{}/{}", p.provider, p.id);
        if p.id.starts_with("search-intent") {
            let answer = rows[0].result.as_ref().unwrap().as_str().unwrap();
            let word: String = serde_json::from_str(answer).unwrap();
            let words = [
                "informational",
                "navigational",
                "commercial",
                "transactional",
            ];
            assert!(words.contains(&word.as_str()), "{word}");
        }
    }
    // Die Gemini-Vorlage für Embeddings vergleicht Seiten miteinander.
    let requests = b.mock.mock.requests();
    let gemini: Vec<Value> = requests
        .iter()
        .filter(|r| r.path.ends_with(":batchEmbedContents"))
        .map(body)
        .collect();
    assert_eq!(gemini.len(), 1);
    assert_eq!(
        gemini[0]["requests"][0]["embedContentConfig"]["taskType"],
        "SEMANTIC_SIMILARITY"
    );
}

// spec: INTEG-169
// spec: INTEG-190
#[test]
fn an_exported_file_reads_back_to_the_same_prompts() {
    let prompts: Vec<PromptDef> = [
        prompt(
            "eins",
            json!({
                "name": "Eins", "enabled": true, "systemPrompt": "Kurz.", "ignoreProviderSystemPrompt": true,
                "sendEmptyInput": "skip", "segment": "Blog", "version": "1.0.0", "limitContent": true,
                "maxContentChars": 900, "input": {"type": "urlDetails", "fields": ["Title 1"]},
                "parameters": [{"name": "temperature", "value": 0.2}, {"name": "metadata", "value": {"a": [1, "b"]}}],
            }),
        ),
        prompt(
            "zwei",
            json!({"provider": "gemini", "input": {"type": "customExtraction", "extractor": "Preis"}}),
        ),
    ]
    .into_iter()
    .map(|p| serde_json::from_value(p).unwrap())
    .collect();
    let mut library = PromptLibrary::default();
    for p in &prompts {
        assert!(library.add(p).1);
    }
    let part = serde_json::from_value(
        json!({"providerSystemPrompt": "Antworte auf Deutsch.", "providerSendEmptyInput": true}),
    )
    .unwrap();
    library.providers.insert("openai".into(), part);
    let text = library.to_json();
    let file: Value = serde_json::from_str(&text).unwrap();
    let schema = user_schema();
    if let Err(errors) = schema.validate(&file) {
        panic!("{:?}", errors.map(|e| e.to_string()).collect::<Vec<_>>());
    };
    assert_eq!(file["prompts"][0]["sendEmptyInput"], "skip");
    let read = PromptLibrary::parse(&text, "1.2.0").unwrap();
    assert_eq!(read.prompts, prompts);
    assert_eq!(read, library);
}

// spec: INTEG-169
#[test]
fn an_export_leaves_out_every_parameter_that_holds_credentials() {
    let def: PromptDef = serde_json::from_value(prompt(
        "eins",
        json!({"parameters": [
            {"name": "max_tokens", "value": 50},
            {"name": "access_token", "value": "geheim-1"},
            {"name": "metadata", "value": {"team": "a", "x-api-key": "geheim-2"}},
            {"name": "labels", "value": [{"a": [{"credentials": "geheim-3"}]}]},
            {"name": "thinking", "value": {"budget_tokens": 1024}},
        ]}),
    ))
    .unwrap();
    let mut library = PromptLibrary::default();
    library.add(&def);
    let names: Vec<&str> = library.prompts[0]
        .parameters
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["max_tokens", "thinking"]);
    assert!(!library.to_json().contains("geheim"));
    // Die mitgelieferten Vorlagen behalten alle Parameter.
    for p in &PromptLibrary::bundled().unwrap().prompts {
        assert!(!p.parameters.iter().any(|x| x.names_a_secret()), "{}", p.id);
    }
}

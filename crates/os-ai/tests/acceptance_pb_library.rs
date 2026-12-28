//! Unabhängige Abnahme „Prompt-Bibliothek“: mitgelieferte Vorlagen und Dateiformat der Benutzerbibliothek (04 INTEG-168, INTEG-169,
//! INTEG-177, INTEG-190). Erwartungen nur aus der Spec.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use os_ai::tasks::prompts::library::{PromptLibrary, BUNDLED};
use os_model::ai::prompts::{PromptDef, PromptNeeds};
use serde_json::{json, Value};

const APP: &str = "1.2.0";
/// Erfundener Schlüssel; darf in keiner Exportdatei stehen.
const SECRET: &str = "sk-TEST-PB-abcdefghijklmnop";

fn base(id: &str) -> Value {
    json!({
        "id": id, "name": format!("Name {id}"), "provider": "openai", "category": "chat", "model": "m-chat",
        "input": {"type": "pageText"}, "prompt": "Fasse zusammen.", "systemPrompt": "", "parameters": []
    })
}

fn file(prompts: &[Value]) -> Value {
    json!({"formatVersion": 1, "prompts": prompts})
}

fn read(v: &Value) -> PromptLibrary {
    PromptLibrary::parse(&v.to_string(), APP).unwrap_or_else(|e| panic!("{e}: {v}"))
}

/// Ein Prompt mit allen Feldern aus INTEG-169 und INTEG-190.
fn complete() -> Value {
    json!({
        "id": "voll", "name": "Größe „x“ 😀", "provider": "anthropic", "category": "chat", "model": "mock-claude",
        "input": {"type": "customExtraction", "extractor": "Preis"},
        "prompt": "Zeile 1\nZeile 2 {{title}} {{extraction:Preis}}",
        "systemPrompt": "Antworte auf Deutsch.", "ignoreProviderSystemPrompt": true,
        "parameters": [
            {"name": "top_k", "value": 5}, {"name": "temperature", "value": 0.2}, {"name": "stop", "value": "ENDE"},
            {"name": "flag", "value": true}, {"name": "metadata", "value": {"user_id": "u1", "liste": [1, null]}}
        ],
        "segment": "Bilder ohne Alt-Text", "sendEmptyInput": "send", "version": "2.3.4"
    })
}

// spec: INTEG-168
// acceptance: independent
// Mindestens 20 Vorlagen: je ID die genannten Anbieter mit Kategorie und Eingabe, jede mit Modell, ID je Anbieter eindeutig.
#[test]
fn the_system_tab_has_the_required_templates() {
    let lib = PromptLibrary::bundled().unwrap();
    let chat = ["openai", "gemini", "anthropic", "ollama"];
    let expected: [(&str, &[&str], &str, &str); 6] = [
        ("alt-text", &chat, "chat", "image"),
        ("page-language", &chat, "chat", "pageText"),
        ("search-intent", &chat, "chat", "pageText"),
        ("meta-description", &chat, "chat", "urlDetails"),
        ("moderation", &["openai"], "moderation", "pageText"),
        (
            "page-embedding",
            &["openai", "gemini", "ollama"],
            "embeddings",
            "pageText",
        ),
    ];
    let mut count = 0;
    for (id, providers, category, input) in expected {
        for provider in providers {
            let def = lib
                .find(provider, id)
                .unwrap_or_else(|| panic!("{provider}/{id} fehlt"));
            assert_eq!(def.category, category, "{provider}/{id}");
            let value = serde_json::to_value(def).unwrap();
            assert_eq!(value["input"]["type"], json!(input), "{provider}/{id}");
            count += 1;
        }
    }
    assert_eq!(count, 20);
    assert!(lib.prompts.len() >= 20);
    let mut seen = BTreeSet::new();
    for p in &lib.prompts {
        assert!(
            seen.insert((p.provider.clone(), p.id.clone())),
            "{} doppelt",
            p.id
        );
        assert!(!p.model.trim().is_empty(), "{}: Modell fehlt", p.id);
    }
}

// spec: INTEG-168
// spec: AI-051
// acceptance: independent
// `search-intent` nennt die vier erlaubten Wörter, `meta-description` liest Title 1, H1-1 und den Seitentext und nennt 155 Zeichen.
#[test]
fn the_templates_state_their_answer_rules_and_inputs() {
    let lib = PromptLibrary::bundled().unwrap();
    for provider in ["openai", "gemini", "anthropic", "ollama"] {
        let def = lib.find(provider, "search-intent").unwrap();
        let text = format!("{} {}", def.system_prompt, def.prompt);
        for word in [
            "informational",
            "navigational",
            "commercial",
            "transactional",
        ] {
            assert!(text.contains(word), "{provider}: {word}");
        }
        let def = lib.find(provider, "meta-description").unwrap();
        let text = format!("{} {}", def.system_prompt, def.prompt);
        assert!(text.contains("155"), "{provider}: {text}");
        let fields = serde_json::to_value(&def.input).unwrap()["fields"].clone();
        assert_eq!(fields, json!(["Title 1", "H1-1"]), "{provider}");
        let mut needs = PromptNeeds::default();
        def.needs(&mut needs);
        assert!(needs.page_text, "{provider}: Seitentext fehlt");
    }
}

fn schema() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../resources/ai/schemas/prompt-library.schema.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

// spec: INTEG-168
// spec: INTEG-163
// spec: INTEG-166
// acceptance: independent
// Das JSON-Schema nimmt die mitgelieferte Datei an und lehnt fehlende Pflichtfelder und unzulässige Kombinationen ab.
#[test]
fn the_schema_accepts_the_library_and_rejects_invalid_combinations() {
    let schema = schema();
    let validator = jsonschema::validator_for(&schema).expect("Schema kompiliert");
    let bundled: Value = serde_json::from_str(BUNDLED).unwrap();
    assert!(validator.is_valid(&bundled));

    let first = bundled["prompts"][0].clone();
    let with = |patch: &dyn Fn(&mut Value)| {
        let mut p = first.clone();
        patch(&mut p);
        let mut all = bundled.clone();
        all["prompts"] = json!([p]);
        all
    };
    assert!(validator.is_valid(&with(&|_| ())), "ein Eintrag allein");
    for field in [
        "id",
        "name",
        "provider",
        "category",
        "model",
        "input",
        "minAppVersion",
    ] {
        let broken = with(&|p| {
            p.as_object_mut().unwrap().remove(field);
        });
        assert!(!validator.is_valid(&broken), "ohne {field}");
    }
    for (provider, category, input) in [
        ("anthropic", "embeddings", "pageText"),
        ("anthropic", "moderation", "pageText"),
        ("gemini", "moderation", "pageText"),
        ("ollama", "moderation", "pageText"),
        ("openai", "embeddings", "image"),
        ("openai", "chat", "unbekannt"),
        ("openai", "unbekannt", "pageText"),
        ("unbekannt", "chat", "pageText"),
    ] {
        let broken = with(&|p| {
            p["provider"] = json!(provider);
            p["category"] = json!(category);
            p["input"] = json!({ "type": input });
        });
        assert!(
            !validator.is_valid(&broken),
            "{provider}/{category}/{input}"
        );
    }
}

// spec: INTEG-169
// spec: INTEG-190
// spec: INTEG-177
// acceptance: independent
// Export → Import ergibt identische Prompts samt `sendEmptyInput`, Segment, Parametertypen und Anbieterangaben; ein zweiter Export
// ist gleich dem ersten.
#[test]
fn export_and_import_keep_every_field() {
    let mut skip = base("nicht-leer");
    skip["sendEmptyInput"] = json!("skip");
    let mut source = file(&[complete(), skip, base("schlicht")]);
    source["providers"] = json!({
        "openai": {"providerSystemPrompt": "Sei knapp.", "providerSendEmptyInput": true},
        "anthropic": {"providerSendEmptyInput": false}
    });
    let first = read(&source);
    let text = first.to_json();
    let second = PromptLibrary::parse(&text, APP).unwrap();
    assert_eq!(second.prompts, first.prompts);
    assert_eq!(second.providers, first.providers);
    assert_eq!(second.to_json(), text);

    let exported: Value = serde_json::from_str(&text).unwrap();
    let prompt = &exported["prompts"][0];
    for (field, value) in complete().as_object().unwrap() {
        assert_eq!(&prompt[field], value, "{field}");
    }
    assert_eq!(exported["prompts"][1]["sendEmptyInput"], json!("skip"));
    let openai = &exported["providers"]["openai"];
    assert_eq!(openai["providerSystemPrompt"], json!("Sei knapp."));
    assert_eq!(openai["providerSendEmptyInput"], json!(true));
}

// spec: INTEG-169
// acceptance: independent
// Prompts, die über eine Datei hereinkommen oder gespeichert werden, tragen keinen Schlüssel und keinen geheimen Header hinaus:
// weder in unbekannten Feldern noch als Parameter. Ablehnen ist ebenso zulässig wie Weglassen.
#[test]
fn an_export_never_contains_keys_or_secret_headers() {
    let mut cases: BTreeMap<&str, Value> = BTreeMap::new();
    for field in [
        "apiKey",
        "api_key",
        "key",
        "token",
        "secret",
        "authorization",
    ] {
        let mut p = base("a");
        p[field] = json!(SECRET);
        cases.insert(field, p);
    }
    let mut p = base("a");
    p["headers"] = json!({"Authorization": format!("Bearer {SECRET}")});
    cases.insert("headers", p);
    for name in [
        "api_key",
        "apiKey",
        "x-api-key",
        "X-Goog-Api-Key",
        "Authorization",
        "client_secret",
        "password",
    ] {
        let mut p = base("a");
        p["parameters"] = json!([{"name": name, "value": SECRET}]);
        cases.insert(name, p);
    }
    let mut p = base("a");
    p["parameters"] = json!([{"name": "extra_headers", "value": {"Authorization": SECRET}}]);
    cases.insert("extra_headers", p);

    for (name, p) in cases {
        let mut whole = file(&[p.clone()]);
        whole["apiKey"] = json!(SECRET);
        whole["providers"] = json!({"openai": {"providerSendEmptyInput": true, "apiKey": SECRET,
                                               "headers": {"x-api-key": SECRET}}});
        if let Ok(lib) = PromptLibrary::parse(&whole.to_string(), APP) {
            assert!(!lib.to_json().contains(SECRET), "Import mit {name}");
        }
        if let Ok(def) = serde_json::from_value::<PromptDef>(p) {
            let mut lib = PromptLibrary::default();
            lib.add(&def);
            assert!(!lib.to_json().contains(SECRET), "Speichern mit {name}");
        }
    }
}

// spec: INTEG-169
// acceptance: independent
// Zugangsdaten tiefer in einem JSON-Parameter und unter dem üblichen Namen `access_token` stehen ebenfalls nicht in der Exportdatei.
#[test]
fn an_export_contains_no_nested_credentials() {
    for parameter in [
        json!({"name": "metadata", "value": {"x-api-key": SECRET}}),
        json!({"name": "metadata", "value": {"headers": {"Authorization": format!("Bearer {SECRET}")}}}),
        json!({"name": "access_token", "value": SECRET}),
    ] {
        let mut p = base("a");
        p["parameters"] = json!([parameter]);
        if let Ok(lib) = PromptLibrary::parse(&file(&[p]).to_string(), APP) {
            assert!(!lib.to_json().contains(SECRET), "{parameter}");
        }
    }
}

// spec: INTEG-169
// acceptance: independent
// Kaputte und fremde Dateien ergeben eine Meldung in beiden Sprachen statt einer (Teil-)Bibliothek; jede abgeschnittene Exportdatei
// ist ungültig, und keine Eingabe lässt den Leser abstürzen.
#[test]
fn broken_and_foreign_files_are_rejected_with_a_message() {
    let deep = format!("{}{}", "[".repeat(200_000), "]".repeat(200_000));
    let nested = format!(
        "{{\"formatVersion\":1,\"prompts\":{}{}}}",
        "[".repeat(200_000),
        "]".repeat(200_000)
    );
    let huge_garbage = "x".repeat(20_000_000);
    let texts = [
        "",
        " ",
        "{",
        "null",
        "[]",
        "42",
        "\"text\"",
        "<!doctype html>",
        "\u{0}\u{1}",
        r#"{"questions":[]}"#,
        r#"{"formatVersion":1}"#,
        r#"{"formatVersion":1,"prompts":"a"}"#,
        r#"{"formatVersion":1,"prompts":[1]}"#,
        r#"{"formatVersion":"eins","prompts":[]}"#,
        r#"{"formatVersion":999,"prompts":[]}"#,
        &deep,
        &nested,
        &huge_garbage,
    ];
    for text in texts {
        let head: String = text.chars().take(60).collect();
        let error = PromptLibrary::parse(text, APP).expect_err(&head);
        assert!(!error.message_de().trim().is_empty(), "{head}");
        assert!(!error.message_en().trim().is_empty(), "{head}");
        assert_ne!(error.message_de(), error.message_en(), "{head}");
    }
    let text = read(&file(&[complete(), base("b")])).to_json();
    let end = text.trim_end().len();
    for cut in (0..end).filter(|i| text.is_char_boundary(*i)) {
        assert!(PromptLibrary::parse(&text[..cut], APP).is_err(), "{cut}");
    }
}

// spec: INTEG-169
// spec: INTEG-163
// spec: INTEG-166
// acceptance: independent
// Ein unzulässiger Prompt neben gültigen: Die ganze Datei wird mit einer Meldung abgelehnt.
#[test]
fn one_invalid_prompt_rejects_the_whole_file() {
    for (what, patch) in [
        ("Anbieter", json!({"provider": "fremd"})),
        ("Kategorie", json!({"category": "zaubern"})),
        (
            "Anthropic hat keine Embeddings",
            json!({"provider": "anthropic", "category": "embeddings"}),
        ),
        (
            "Ollama hat keine Moderation",
            json!({"provider": "ollama", "category": "moderation"}),
        ),
        (
            "Bild nur für Chat",
            json!({"category": "embeddings", "input": {"type": "image"}}),
        ),
        ("Eingabe", json!({"input": {"type": "zauberei"}})),
        ("Parameter", json!({"parameters": "temperature"})),
        ("sendEmptyInput", json!({"sendEmptyInput": "immer"})),
    ] {
        let mut bad = base("schlecht");
        for (k, v) in patch.as_object().unwrap() {
            bad[k] = v.clone();
        }
        let text = file(&[base("gut"), bad]).to_string();
        let error = PromptLibrary::parse(&text, APP).expect_err(what);
        assert!(!error.message_de().is_empty(), "{what}");
    }
}

// spec: INTEG-168
// spec: INTEG-169
// acceptance: independent
// IDs sind je Anbieter eindeutig: dieselbe ID bei zwei Anbietern geht, zweimal beim selben nicht. Gleiche Namen sind erlaubt, kein
// Prompt geht dabei verloren.
#[test]
fn ids_are_unique_per_provider_and_equal_names_survive() {
    let mut other = base("a");
    other["provider"] = json!("ollama");
    assert_eq!(read(&file(&[base("a"), other])).prompts.len(), 2);
    assert!(PromptLibrary::parse(&file(&[base("a"), base("a")]).to_string(), APP).is_err());

    let (mut one, mut two) = (base("a"), base("b"));
    one["name"] = json!("Gleich");
    two["name"] = json!("Gleich");
    two["prompt"] = json!("Anderer Text");
    let lib = read(&file(&[one, two]));
    let again = PromptLibrary::parse(&lib.to_json(), APP).unwrap();
    assert_eq!(again.prompts, lib.prompts);
    assert_eq!(again.prompts.len(), 2);

    // Zwei verschiedene Prompts mit derselben ID speichern: beide bleiben.
    let mut lib = PromptLibrary::default();
    let mut changed = base("a");
    changed["prompt"] = json!("Anderer Text");
    for p in [base("a"), changed] {
        lib.add(&serde_json::from_value(p).unwrap());
    }
    let texts: BTreeSet<&str> = lib.prompts.iter().map(|p| p.prompt.as_str()).collect();
    assert_eq!(texts, BTreeSet::from(["Anderer Text", "Fasse zusammen."]));
    let again = PromptLibrary::parse(&lib.to_json(), APP).unwrap();
    assert_eq!(again.prompts, lib.prompts);
}

//! Unabhängige Abnahme M4-P02a: Form und Prüfung eigener Prompts im Profil (04 INTEG-162, -164, -166, -172). Erwartungen nur aus
//! der Spec.
use os_model::ai::prompts::{
    prompt_categories, read_prompts, PromptEntry, PromptIssue, MAX_PROMPTS,
};
use os_model::CrawlConfig;
use serde_json::{json, Value};

fn prompt(id: &str, extra: Value) -> Value {
    let mut p =
        json!({"id": id, "provider": "openai", "category": "chat", "model": "m", "prompt": "Text"});
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

fn config(prompts: Vec<Value>) -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.ai.enabled = true;
    cfg.extraction.store_html = true;
    cfg.ai.prompts = prompts;
    cfg
}

fn read(cfg: &CrawlConfig) -> Vec<PromptEntry> {
    read_prompts(cfg, &cfg.ai.prompts)
}

fn many(n: usize) -> CrawlConfig {
    config(
        (0..n)
            .map(|i| prompt(&format!("p{i}"), json!({})))
            .collect(),
    )
}

// spec: INTEG-162
// acceptance: independent
#[test]
fn one_hundred_prompts_are_valid_and_the_next_is_rejected() {
    assert_eq!(MAX_PROMPTS, 100);
    assert!(many(100).validate().errors.is_empty());
    assert!(read(&many(100)).iter().all(|p| p.runnable().is_some()));
    let errors = many(101).validate().errors;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(format!("{errors:?}").contains("ai.prompts"));
}

// spec: INTEG-162
// acceptance: independent
#[test]
fn unnamed_prompts_are_called_by_provider_and_position() {
    let cfg = config(vec![
        prompt("a", json!({})),
        prompt("b", json!({"name": "Mein Prompt"})),
        prompt("c", json!({"provider": "anthropic", "name": "  "})),
        prompt("d", json!({"provider": "openrouter"})),
    ]);
    let names: Vec<String> = read(&cfg).into_iter().map(|p| p.display_name).collect();
    assert_eq!(
        names,
        ["OpenAI: 1", "Mein Prompt", "Anthropic: 3", "OpenRouter: 4"]
    );
}

// spec: INTEG-166
// acceptance: independent
#[test]
fn each_provider_offers_exactly_its_categories() {
    for (provider, expected) in [
        ("openai", vec!["chat", "embeddings", "moderation"]),
        ("gemini", vec!["chat", "embeddings"]),
        ("ollama", vec!["chat", "embeddings"]),
        ("openrouter", vec!["chat", "embeddings"]),
        ("custom:test", vec!["chat", "embeddings"]),
        ("anthropic", vec!["chat"]),
    ] {
        let mut names: Vec<&str> = prompt_categories(provider)
            .iter()
            .map(|c| c.as_str())
            .collect();
        names.sort_unstable();
        assert_eq!(names, expected, "{provider}");
        for category in [
            "chat",
            "embeddings",
            "moderation",
            "imageGeneration",
            "textToSpeech",
        ] {
            let cfg = config(vec![prompt(
                "a",
                json!({"provider": provider, "category": category}),
            )]);
            assert_eq!(
                read(&cfg)[0].runnable().is_some(),
                expected.contains(&category),
                "{provider} {category}"
            );
        }
    }
}

// spec: INTEG-166
// spec: INTEG-161
// acceptance: independent
// Entfallene Kategorie, unbekannter Endpunkt und unbekannte Felder: Das Profil bleibt gültig, eine Rundreise ändert nichts, der
// Endpunkt-Prompt behält seine Angabe.
#[test]
fn foreign_and_outdated_prompts_survive_a_round_trip() {
    let cfg = config(vec![
        prompt(
            "bild",
            json!({"category": "imageGeneration", "name": "Bild", "size": "1024x1024"}),
        ),
        prompt(
            "fremd",
            json!({"provider": "custom:buero-server", "sendEmptyInput": "send", "neu": {"x": [1, null]}}),
        ),
        prompt("ok", json!({})),
    ]);
    assert!(
        cfg.validate().errors.is_empty(),
        "{:?}",
        cfg.validate().errors
    );
    let text = serde_json::to_string(&cfg).unwrap();
    let again: CrawlConfig = serde_json::from_str(&text).unwrap();
    assert_eq!(again.ai.prompts, cfg.ai.prompts);
    let entries = read(&again);
    assert!(entries[0].runnable().is_none());
    assert_eq!(
        entries[1].runnable().unwrap().provider,
        "custom:buero-server"
    );
    assert!(entries[2].runnable().is_some());
    let rewritten = serde_json::to_value(entries[1].def.as_ref().unwrap()).unwrap();
    assert_eq!(rewritten["neu"], json!({"x": [1, null]}));
    assert_eq!(rewritten["sendEmptyInput"], json!("send"));
}

// spec: INTEG-162
// acceptance: independent
// Zwei Prompts mit gleicher Kennung: nicht speicherbar; aus einer geladenen Datei läuft höchstens einer.
#[test]
fn a_duplicate_id_is_rejected() {
    let cfg = config(vec![
        prompt("a", json!({"prompt": "eins"})),
        prompt("b", json!({})),
        prompt("a", json!({"prompt": "zwei"})),
    ]);
    assert!(!cfg.validate().errors.is_empty());
    let entries = read(&cfg);
    assert_eq!(
        entries
            .iter()
            .filter(|e| e.runnable().is_some() && e.id == "a")
            .count(),
        1
    );
    assert!(entries[2].issues.contains(&PromptIssue::DuplicateId));
}

// spec: INTEG-164
// acceptance: independent
// Unbekannte Platzhalter werden markiert, bekannte nicht; `{{extraction:<Name>}}` braucht einen vorhandenen Extraktor.
#[test]
fn unknown_placeholders_are_marked() {
    let mut cfg = config(vec![
        prompt(
            "ok",
            json!({"prompt": "{{url}} {{title}} {{page_text}} {{extraction:Preis}} { {x} } }}"}),
        ),
        prompt("a", json!({"prompt": "{{titel}}"})),
        prompt("b", json!({"prompt": "{{extraction:Gibt es nicht}}"})),
        prompt("c", json!({"prompt": "{{}} {{Title}}"})),
    ]);
    cfg.custom_extraction.extractors.push(os_model::Extractor {
        name: "Preis".into(),
        ..Default::default()
    });
    let entries = read(&cfg);
    assert_eq!(entries[0].issues, []);
    for (i, named) in [(1, "titel"), (2, "Gibt es nicht")] {
        assert_eq!(entries[i].issues.len(), 1, "{:?}", entries[i]);
        assert!(entries[i].runnable().is_none());
        assert!(entries[i].issues[0].message_de().contains(named));
        assert!(entries[i].issues[0].message_en().contains(named));
    }
    assert_eq!(entries[1].issues[0].field(), "prompt");
    assert!(!entries[3].issues.is_empty());
}

// spec: INTEG-162
// spec: INTEG-180
// acceptance: independent
// Eingabe Page Text oder HTML ohne „HTML speichern“ → Warnung mit der Einstellung; im Rendering-Modus auch ohne „Gerendertes HTML
// speichern“. Andere Eingaben ohne Warnung.
#[test]
fn inputs_from_stored_html_warn_when_it_is_not_stored() {
    let warnings = |cfg: &CrawlConfig| -> Vec<String> {
        read(cfg)
            .iter()
            .map(|e| {
                e.issues
                    .iter()
                    .map(PromptIssue::value)
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect()
    };
    let mut cfg = config(vec![
        prompt("a", json!({"input": {"type": "pageText"}})),
        prompt("b", json!({"input": {"type": "html"}})),
        prompt("c", json!({"prompt": "{{page_text}}"})),
        prompt("d", json!({"prompt": "{{title}}"})),
    ]);
    assert_eq!(warnings(&cfg), ["", "", "", ""]);
    cfg.extraction.store_html = false;
    for (i, w) in warnings(&cfg).iter().enumerate() {
        assert_eq!(w.contains("extraction.store_html"), i < 3, "{i}: {w}");
    }
    cfg.extraction.store_html = true;
    cfg.rendering.mode = os_model::RenderingMode::JavaScript;
    cfg.extraction.store_rendered_html = false;
    for (i, w) in warnings(&cfg).iter().enumerate() {
        assert_eq!(
            w.contains("extraction.store_rendered_html"),
            i < 3,
            "{i}: {w}"
        );
    }
}

// spec: INTEG-172
// spec: INTEG-180
// acceptance: independent
#[test]
fn the_content_limit_defaults_to_5000_and_is_off_for_embeddings() {
    let cfg = config(vec![
        prompt("a", json!({})),
        prompt("b", json!({"category": "moderation"})),
        prompt("c", json!({"category": "embeddings"})),
        prompt("d", json!({"category": "embeddings", "limitContent": true})),
        prompt("e", json!({"limitContent": false})),
        prompt("f", json!({"maxContentChars": 123})),
    ]);
    let limits: Vec<_> = read(&cfg)
        .iter()
        .map(|e| e.def.as_ref().unwrap().content_limit())
        .collect();
    assert_eq!(
        limits,
        [Some(5_000), Some(5_000), None, Some(5_000), None, Some(123)]
    );
}

// spec: INTEG-162
// acceptance: independent
// Unlesbare Einträge und alte Profile ohne Prompts laden; ein kaputter Eintrag verdrängt die übrigen nicht.
#[test]
fn a_broken_entry_does_not_affect_the_others() {
    let cfg = config(vec![
        json!("kein Objekt"),
        json!({"id": "x", "name": "Kaputt", "provider": 5}),
        prompt("ok", json!({})),
        json!(null),
    ]);
    let entries = read(&cfg);
    assert_eq!(entries.len(), 4);
    assert_eq!(entries.iter().filter(|e| e.runnable().is_some()).count(), 1);
    assert_eq!(entries[1].display_name, "Kaputt");
    assert!(read(&CrawlConfig::default()).is_empty());
}

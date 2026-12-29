//! Teilweise angegebene Abschnitte: fehlende Felder erhalten den Standard ihres Abschnitts (CRAWL-132, OUT-220).

use os_model::config::{json_schema, CrawlConfig, ProfileFormat};
use serde_json::{json, Value};

fn deref(mut node: &'static Value) -> &'static Value {
    while let Some(target) = node.get("$ref").and_then(Value::as_str) {
        node = json_schema()
            .pointer(target.trim_start_matches('#'))
            .unwrap();
    }
    node
}

/// Alle Felder mit Pfad, Schema und Standardwert, die kein Abschnitt sind.
fn leaves(
    node: &'static Value,
    default: &Value,
    at: &str,
    out: &mut Vec<(String, &'static Value, Value)>,
) {
    let Some(props) = deref(node).get("properties").and_then(Value::as_object) else {
        out.push((at.to_string(), deref(node), default.clone()));
        return;
    };
    for (key, child) in props {
        leaves(child, &default[key.as_str()], &format!("{at}/{key}"), out);
    }
}

/// Ein TOML-Wert, der möglichst vom Standard abweicht.
fn other(node: &Value, default: &Value) -> Option<Value> {
    if let Some(list) = node.get("enum").and_then(Value::as_array) {
        return list
            .iter()
            .find(|v| *v != default && !v.is_null())
            .or(list.first())
            .cloned();
    }
    let kind = match node.get("type") {
        Some(Value::String(t)) => t.as_str(),
        Some(Value::Array(all)) => all
            .iter()
            .filter_map(Value::as_str)
            .find(|t| *t != "null")?,
        _ => return default.as_str().map(|s| json!(s)),
    };
    Some(match kind {
        "boolean" => json!(!default.as_bool().unwrap_or(false)),
        "integer" => json!(if default == &json!(7) { 8 } else { 7 }),
        "number" => json!(if default == &json!(7.5) { 8.5 } else { 7.5 }),
        "string" => json!("anders"),
        "array" => json!([]),
        "object" => json!({}),
        _ => return None,
    })
}

// spec: CRAWL-132
// spec: OUT-220
// spec: OUT-221
#[test]
fn a_single_field_of_a_section_leaves_every_other_field_at_its_default() {
    let expected = CrawlConfig::default();
    let tree = serde_json::to_value(&expected).unwrap();
    let mut fields = Vec::new();
    leaves(json_schema(), &tree, "", &mut fields);
    assert!(fields.len() > 300, "Voraussetzung: {}", fields.len());
    let mut skipped = Vec::new();
    for (pointer, node, default) in fields {
        let Some(value) = other(node, &default) else {
            skipped.push(pointer);
            continue;
        };
        let doc = pointer
            .rsplit('/')
            .filter(|key| !key.is_empty())
            .fold(value, |inner, key| json!({ key: inner }));
        let text = toml::to_string(&doc).unwrap();
        let loaded = CrawlConfig::load_str(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        let mut got = serde_json::to_value(&loaded.config).unwrap();
        // Das gesetzte Feld selbst zählt nicht; leere Listen und Tabellen schreibt manches Feld gar nicht.
        let (section, key) = pointer.rsplit_once('/').unwrap();
        let section = got.pointer_mut(section).unwrap().as_object_mut().unwrap();
        if default.is_null() && tree.pointer(&pointer).is_none() {
            section.remove(key);
        } else {
            section.insert(key.to_string(), default);
        }
        assert_eq!(got, tree, "{text}");
    }
    assert!(
        skipped.len() < 10,
        "zu viele Felder ohne Probe: {skipped:?}"
    );
}

// spec: CRAWL-132
// spec: ONPAGE-194
#[test]
fn sections_sharing_a_type_keep_their_own_defaults() {
    let cfg = CrawlConfig::load_str(
        "[meta_description]\nmin_chars = 50\n[spider.hreflang]\nstore = false\n[spider.amp]\nstore = true\n\
         [serp.mobile]\ntitle_font_px = 18.0\n",
    )
    .unwrap()
    .config;
    let mut expected = CrawlConfig::default();
    expected.meta_description.min_chars = 50;
    expected.spider.hreflang.store = false;
    expected.spider.amp.store = true;
    expected.serp.mobile.title_font_px = 18.0;
    assert_eq!(cfg, expected);
    assert_eq!(cfg.meta_description.max_chars, 155);
    assert!(!cfg.spider.hreflang.crawl && !cfg.spider.amp.crawl);
    assert_eq!(cfg.serp.mobile.description_max_px, Some(680));
}

// spec: ONPAGE-194
// spec: OUT-221
// spec: OUT-288
#[test]
fn a_coupled_device_limit_is_written_as_its_effective_value() {
    let mut cfg = CrawlConfig::default();
    cfg.title.max_px = 600;
    cfg.meta_description.max_px = 900;
    for device in ["mobile", "tablet"] {
        for field in ["title_max_px", "description_max_px"] {
            cfg.apply_set(&format!("serp.{device}.{field}=none"))
                .unwrap();
        }
    }
    let toml = cfg.to_profile_string(ProfileFormat::Toml).unwrap();
    let json = cfg.to_profile_string(ProfileFormat::Json).unwrap();
    // `to_toml_string` schreibt die eingebettete Konfiguration der Crawl-Datei.
    for text in [toml.clone(), json, cfg.to_toml_string().unwrap()] {
        let loaded = CrawlConfig::load_str(&text).unwrap().config;
        for device in [&loaded.serp.mobile, &loaded.serp.tablet] {
            assert_eq!(device.title_max_px, Some(600));
            assert_eq!(device.description_max_px, Some(900));
        }
        // Der Desktop bleibt gekoppelt.
        assert_eq!(loaded.serp.desktop, cfg.serp.desktop);
        assert_eq!(loaded.serp.desktop.title_max_px, None);
        assert_eq!(loaded.to_profile_string(ProfileFormat::Toml).unwrap(), toml);
        assert!(loaded.validate().errors.is_empty());
    }
    // Eine allgemeine Grenze außerhalb des Bereichs von `serp.*` macht das Profil nicht ungültig.
    cfg.title.max_px = 9_000;
    let loaded = CrawlConfig::load_str(&cfg.to_toml_string().unwrap()).unwrap();
    assert_eq!(loaded.config.serp.mobile.title_max_px, Some(4_000));
    assert!(loaded.validate().errors.is_empty());
}

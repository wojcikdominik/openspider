//! Unabhängige Abnahme CRAWL-150 (Einstellungen): Schlüssel, Standardwerte, Wertebereiche mit klarer Meldung, Rundreise durch das Profil.
// acceptance: independent

use os_model::{CrawlConfig, RenderWaitStrategy};

fn load(rendering: &str) -> CrawlConfig {
    CrawlConfig::load_str(&format!("schema_version = 2\n\n[rendering]\n{rendering}\n"))
        .unwrap()
        .config
}

// spec: CRAWL-150
#[test]
fn a_profile_without_the_new_keys_keeps_the_fixed_wait() {
    for cfg in [CrawlConfig::default(), load("ajax_timeout_s = 5.0")] {
        let r = &cfg.rendering;
        assert_eq!(r.wait_strategy, RenderWaitStrategy::Fixed);
        assert_eq!(
            (r.idle_window_ms, r.idle_max_s, r.idle_ignore_open_s),
            (500, 10, 2)
        );
        assert_eq!(r.ajax_timeout_s, 5.0);
    }
}

// spec: CRAWL-150
// spec: OUT-220
#[test]
fn the_documented_keys_load_and_survive_the_round_trip() {
    let cfg = load(
        "wait_strategy = \"network_idle\"\nidle_window_ms = 250\nidle_max_s = 4\nidle_ignore_open_s = 7",
    );
    let r = &cfg.rendering;
    assert_eq!(r.wait_strategy, RenderWaitStrategy::NetworkIdle);
    assert_eq!(
        (r.idle_window_ms, r.idle_max_s, r.idle_ignore_open_s),
        (250, 4, 7)
    );
    let text = cfg.to_osconfig_string().unwrap();
    assert!(text.contains("wait_strategy = \"network_idle\""), "{text}");
    assert_eq!(CrawlConfig::load_str(&text).unwrap().config, cfg);
}

// Bereiche: Fenster 100–5.000 ms, Obergrenze 1–60 s, offene Anfragen 1–60 s (Klarstellung 29.12.2026). Die Ränder gelten, knapp daneben
// nennt die Meldung das Feld, beide Grenzen und den Wert. Das gilt auch, solange `fixed` gewählt ist.
// spec: CRAWL-150
// spec: CRAWL-140
#[test]
fn values_outside_the_ranges_are_refused_with_field_limits_and_value() {
    for strategy in ["fixed", "network_idle"] {
        for (key, min, max) in [
            ("idle_window_ms", 100, 5000),
            ("idle_max_s", 1, 60),
            ("idle_ignore_open_s", 1, 60),
        ] {
            let errors = |value: i64| {
                load(&format!("wait_strategy = \"{strategy}\"\n{key} = {value}"))
                    .validate()
                    .errors
            };
            for good in [min, max] {
                assert!(
                    errors(good).is_empty(),
                    "{key} = {good}: {:?}",
                    errors(good)
                );
            }
            for bad in [min - 1, max + 1] {
                let found = errors(bad);
                assert_eq!(found.len(), 1, "{key} = {bad}: {found:?}");
                assert_eq!(found[0].path, format!("rendering.{key}"));
                let words: Vec<&str> = found[0]
                    .message
                    .split(|c: char| !c.is_ascii_digit())
                    .collect();
                for n in [min, max, bad] {
                    assert!(
                        words.contains(&n.to_string().as_str()),
                        "{n} fehlt: {}",
                        found[0].message
                    );
                }
            }
        }
    }
}

// Ein Ruhefenster, das länger ist als die Obergrenze, ist zulässig (Kriterium mit der Uhr: 5.000 ms und `idle_max_s = 4`).
// spec: CRAWL-150
#[test]
fn a_quiet_window_longer_than_the_limit_is_allowed() {
    let cfg = load("wait_strategy = \"network_idle\"\nidle_window_ms = 5000\nidle_max_s = 4");
    assert!(cfg.validate().errors.is_empty());
}

// spec: CRAWL-150
// spec: OUT-221
#[test]
fn an_unknown_strategy_names_field_line_and_allowed_values() {
    let err = CrawlConfig::load_str(
        "schema_version = 2\n\n[rendering]\nwait_strategy = \"networkidle\"\n",
    )
    .unwrap_err();
    assert_eq!(err.field.as_deref(), Some("rendering.wait_strategy"));
    assert_eq!(err.line, Some(4));
    assert!(
        err.message.contains("fixed") && err.message.contains("network_idle"),
        "{}",
        err.message
    );
}

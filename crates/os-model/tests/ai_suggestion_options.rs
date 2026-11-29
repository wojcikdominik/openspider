//! Optionen der Vorschläge im Konfigurationsprofil (08 AI-070, Nachtrag 28.11.2026, K4-35; Plan M4, N01 B16):
//! `ai.suggestions.candidates`, `repair_rounds`, `rules`.

use os_model::config::{DefaultOn, SuggestionConfig};
use os_model::CrawlConfig;

fn profile(candidates: u8, repair_rounds: u8, language: bool) -> CrawlConfig {
    let mut c = CrawlConfig::default();
    c.ai.suggestions.candidates = candidates;
    c.ai.suggestions.repair_rounds = repair_rounds;
    c.ai.suggestions.rules.language = DefaultOn(language);
    c
}

// spec: AI-070 [M4]
// Standardwerte: Kandidatenzahl 3, Reparaturrunden 2, alle Regeln an; ein Profil ohne die neuen Schlüssel lädt mit
// diesen Werten und ohne Warnung.
#[test]
fn defaults_are_three_candidates_two_rounds_all_rules_on() {
    let s = SuggestionConfig::default();
    assert_eq!((s.candidates, s.repair_rounds), (3, 2));
    let r = &s.rules;
    for on in [
        r.length,
        r.pixel_width,
        r.duplicates,
        r.format,
        r.language,
        r.style,
    ] {
        assert!(on.get());
    }
    assert!(s.issues().is_empty());
    let loaded = CrawlConfig::load_str("[ai.suggestions]\ntitle = true\n").unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.config.ai.suggestions.candidates, 3);
    assert_eq!(loaded.config.ai.suggestions.repair_rounds, 2);
    assert!(loaded.config.ai.suggestions.rules.language.get());
}

// spec: AI-070 [M4]
// Kriterium 1 (Teil Profil): Profil mit Kandidatenzahl 2, Reparaturrunden 0 und abgeschalteter Regel (5) – Export
// (Schreiben) und Import (Laden) des Profils erhalten die drei Werte.
#[test]
fn profile_export_and_import_keep_the_three_values() {
    let c = profile(2, 0, false);
    let text = c.to_osconfig_string().unwrap();
    assert!(text.contains("candidates = 2"), "{text}");
    assert!(text.contains("repair_rounds = 0"), "{text}");
    let loaded = CrawlConfig::load_str(&text).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let s = &loaded.config.ai.suggestions;
    assert_eq!(s.candidates, 2);
    assert_eq!(s.repair_rounds, 0);
    assert!(!s.rules.language.get());
    assert!(s.rules.pixel_width.get() && s.rules.length.get());
    assert_eq!(loaded.config, c);
    assert!(loaded.validate().is_ok(), "{:?}", loaded.validate().errors);
}

// spec: AI-070 [M4]
// Kriterium 2 (Bereichsprüfung): Kandidatenzahl 6, Reparaturrunden 4 oder Regel (2) aus → Fehler mit Feldangabe;
// Kandidatenzahl 0 ebenso. Grenzen 1, 5, 0 und 3 sind gültig.
#[test]
fn out_of_range_options_report_the_field() {
    let paths = |s: &SuggestionConfig| s.issues().into_iter().map(|(p, _)| p).collect::<Vec<_>>();
    assert_eq!(
        paths(&profile(6, 2, true).ai.suggestions),
        ["ai.suggestions.candidates"]
    );
    assert_eq!(
        paths(&profile(0, 2, true).ai.suggestions),
        ["ai.suggestions.candidates"]
    );
    assert_eq!(
        paths(&profile(3, 4, true).ai.suggestions),
        ["ai.suggestions.repair_rounds"]
    );
    let mut rule2 = SuggestionConfig::default();
    rule2.rules.pixel_width = DefaultOn(false);
    assert_eq!(paths(&rule2), ["ai.suggestions.rules.pixel_width"]);
    for (c, r) in [(1, 0), (5, 3)] {
        assert!(profile(c, r, true).ai.suggestions.issues().is_empty());
    }
}

// spec: AI-070 [M4]
// Kriterium 2 beim Speichern (M4-N01 B16): `validate` der Konfiguration meldet dieselben Felder als Fehler – ein Profil
// mit Kandidatenzahl 6, Reparaturrunden 4 oder Regel (2) aus wird nicht gespeichert; gültige Grenzen bleiben fehlerfrei.
#[test]
fn saving_rejects_out_of_range_options_with_the_field() {
    let errors = |text: &str| {
        let loaded = CrawlConfig::load_str(text).unwrap();
        loaded
            .validate()
            .errors
            .into_iter()
            .map(|e| e.path)
            .filter(|p| p.starts_with("ai.suggestions"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        errors("[ai.suggestions]\ncandidates = 6\n"),
        ["ai.suggestions.candidates"]
    );
    assert_eq!(
        errors("[ai.suggestions]\nrepair_rounds = 4\n"),
        ["ai.suggestions.repair_rounds"]
    );
    assert_eq!(
        errors("[ai.suggestions.rules]\npixel_width = false\n"),
        ["ai.suggestions.rules.pixel_width"]
    );
    let ok =
        CrawlConfig::load_str("[ai.suggestions]\ncandidates = 5\nrepair_rounds = 3\n").unwrap();
    assert!(ok.validate().is_ok(), "{:?}", ok.validate().errors);
    assert!(profile(1, 0, false).validate().is_ok());
}

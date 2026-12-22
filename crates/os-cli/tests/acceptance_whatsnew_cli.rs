//! Unabhängige Abnahme „Neuigkeiten nach einem Update“ (Testagent; Grundlage allein die Spec OUT-257: „Die CLI zeigt
//! nichts an“). Bericht, Tests und Fixtures des Bauers nicht gelesen.
//! acceptance: independent

mod common;

use common::Env;
use os_model::settings::AppSettings;

// spec: OUT-257
// acceptance: independent
#[test]
fn the_cli_shows_no_news_and_leaves_the_stored_version_alone() {
    // Version älter als jede ausgelieferte: Für die Desktop-App wäre das der erste Start nach einem Update.
    let env = Env::new();
    let mut settings = AppSettings::load(env.home.path()).unwrap();
    settings.updates.last_started_version = Some("0.0.1".into());
    settings.save(env.home.path()).unwrap();
    let path = AppSettings::path_in(env.home.path());
    let before = std::fs::read(&path).unwrap();
    for language in ["en", "de"] {
        for args in [vec!["--version"], vec!["--list-crawls"]] {
            let mut cmd = env.command();
            cmd.args(&args).env(
                "LANG",
                format!("{language}_{}.UTF-8", language.to_uppercase()),
            );
            let run = common::Run::from_output(cmd.output().expect("Binary startbar"));
            assert_eq!(run.code, 0, "{args:?}: {}", run.dump());
            let text = format!("{}{}", run.stdout, run.stderr).to_lowercase();
            for word in [
                "new in openspider",
                "neu in openspider",
                "what’s new",
                "neuigkeiten",
            ] {
                assert!(!text.contains(word), "{args:?}: „{word}“\n{}", run.dump());
            }
            assert_eq!(
                std::fs::read(&path).unwrap(),
                before,
                "{args:?}: settings.toml bleibt unverändert"
            );
        }
    }
}

//! JSON-Profile in der Kommandozeile (OUT-288): `--config` und `--convert-config`.

mod common;

use std::path::{Path, PathBuf};

use common::{golden_text, read_csv, site, Env};
use os_model::CrawlConfig;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

// spec: OUT-288
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_json_profile_gives_the_same_crawl_as_its_toml_twin() {
    let site = site("out-basic-site").await;
    let base = site.base_url();
    let toml = fixture("out-basic-site/exclude.osconfig");
    let env = Env::new();
    let json = env.work.path().join("profil.osconfig.json");
    let run = env
        .run_async(vec![
            "--convert-config".to_string(),
            text(&toml),
            text(&json),
        ])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());

    let mut results = Vec::new();
    for config in [&toml, &json] {
        let env = Env::new();
        let run = env
            .run_async(vec![
                "--crawl".to_string(),
                base.clone(),
                "--config".into(),
                text(config),
                "--set".into(),
                "robots.retries=0".into(),
                "--export-tabs".into(),
                "Internal:All,External:All".into(),
                "--output-folder".into(),
                text(&env.out()),
            ])
            .await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let internal = read_csv(&env.out().join("internal_all.csv"));
        let external = read_csv(&env.out().join("external_all.csv"));
        assert!(internal.len() > 3);
        results.push((
            golden_text(&internal, &[&base]),
            golden_text(&external, &[&base]),
        ));
    }
    assert_eq!(results[0], results[1]);
    assert!(!results[0].0.contains("/privat/"));
}

// spec: OUT-288
#[test]
fn convert_config_goes_both_ways_and_reports_lost_comments() {
    let env = Env::new();
    let (json, toml) = (
        env.work.path().join("b.osconfig.json"),
        env.work.path().join("c.osconfig"),
    );
    let source = fixture("config/commented.osconfig");
    let run = env.run(&["--convert-config", &text(&source), &text(&json)]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(run.stderr.contains("Kommentare"), "{}", run.dump());
    assert!(run.stdout.is_empty(), "{}", run.dump());
    assert!(std::fs::read_to_string(&json).unwrap().starts_with('{'));

    let run = env.run(&["--convert-config", &text(&json), &text(&toml)]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(!run.stderr.contains("Kommentare"), "{}", run.dump());
    let expected = CrawlConfig::load_file(&source).unwrap().config;
    assert_eq!(
        std::fs::read_to_string(&toml).unwrap(),
        expected.to_osconfig_string().unwrap()
    );
    assert!(env.crawl_files().is_empty());

    // Eine vorhandene Ausgabe bleibt ohne --overwrite unverändert.
    let before = std::fs::read(&json).unwrap();
    let other = text(&fixture("config/partial.osconfig"));
    let run = env.run(&["--convert-config", &other, &text(&json)]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(std::fs::read(&json).unwrap(), before);
    let run = env.run(&["--convert-config", &other, &text(&json), "--overwrite"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_ne!(std::fs::read(&json).unwrap(), before);
}

// spec: OUT-288
#[test]
fn convert_config_rejects_invalid_input_with_a_position() {
    let env = Env::new();
    let out = env.work.path().join("aus.osconfig");
    for (name, position) in [
        (
            "config/invalid/type-error.osconfig.json",
            "Zeile 6, Spalte 18",
        ),
        ("config/invalid/type-error.osconfig", "Zeile 5, Spalte 13"),
        (
            "config/invalid/syntax-error.osconfig.json",
            "Zeile 5, Spalte 3",
        ),
        (
            "config/invalid/invalid-values.osconfig.json",
            "speed.threads",
        ),
        ("config/gibt-es-nicht.osconfig", "nicht lesbar"),
    ] {
        let run = env.run(&["--convert-config", &text(&fixture(name)), &text(&out)]);
        assert_eq!(run.code, 2, "{name}: {}", run.dump());
        assert!(run.stderr.contains(position), "{name}: {}", run.dump());
        assert!(!out.exists(), "{name}");
    }
    // Schließt sich mit Crawl-Optionen aus; ein nicht beschreibbares Ziel ist kein Aufruffehler.
    let source = text(&fixture("config/partial.osconfig"));
    let run = env.run(&[
        "--convert-config",
        &source,
        &text(&out),
        "--crawl",
        "http://a.test/",
    ]);
    assert_eq!(run.code, 2, "{}", run.dump());
    let blocked = env.work.path().join("datei");
    std::fs::write(&blocked, "x").unwrap();
    let run = env.run(&[
        "--convert-config",
        &source,
        &text(&blocked.join("a.osconfig")),
    ]);
    assert_eq!(run.code, 3, "{}", run.dump());
}

// spec: OUT-288, OUT-225
#[test]
fn a_converted_profile_never_contains_a_password() {
    let env = Env::new();
    let out = env.work.path().join("aus.osconfig.json");
    let run = env.run(&[
        "--convert-config",
        &text(&fixture("config/unknown-fields.osconfig")),
        &text(&out),
    ]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(run.stderr.contains("speed.turbo"), "{}", run.dump());
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("\"secret_ref\": \"staging\""));
    for place in [&written, &run.stderr, &run.stdout] {
        assert!(!place.contains("nicht-im-profil-speichern"), "{place}");
    }
}

// spec: OUT-288
#[test]
fn a_json_config_reaches_the_diagnostics() {
    let env = Env::new();
    let file = env.work.path().join("p.osconfig.json");
    std::fs::write(&file, "{\"limits\": {\"max_urls\": 17}}").unwrap();
    let run = env.run(&["--diagnostics", &text(&env.out()), "--config", &text(&file)]);
    assert_eq!(run.code, 0, "{}", run.dump());
}

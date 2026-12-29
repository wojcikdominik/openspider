// acceptance: independent
//! Unabhängige Abnahme OUT-288 über das Binary `openspider`: `--convert-config` und JSON-Profile bei `--config`.
//!
//! Erwartungen allein aus 06 OUT-186, OUT-204, OUT-221, OUT-225, OUT-226, OUT-288 und der Festlegung vom 29.12.2026:
//! Eine vorhandene Ausgabedatei wird nur mit `--overwrite` ersetzt (sonst Exit-Code 2, Datei unverändert), ein
//! Schreibfehler ergibt Exit-Code 3.

mod common;

use std::path::{Path, PathBuf};

use common::{column, file_names, golden_text, read_csv, site, Env, Run};
use os_model::CrawlConfig;
use os_testsite::fixtures_root;

const SECRET: &str = "sk-geheim-288-cli";

fn fixture(name: &str) -> PathBuf {
    fixtures_root().join("acceptance-out288").join(name)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

struct Work {
    env: Env,
}

impl Work {
    fn new() -> Work {
        Work { env: Env::new() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.env.work.path().join(name)
    }

    fn put(&self, name: &str, content: &str) -> PathBuf {
        let path = self.path(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn convert(&self, input: &Path, output: &Path, extra: &[&str]) -> Run {
        let mut args = vec!["--convert-config".to_string(), text(input), text(output)];
        args.extend(extra.iter().map(|a| (*a).to_string()));
        let run = self.env.run(&args);
        assert!(self.env.crawl_files().is_empty(), "kein Crawl erwartet");
        run
    }

    fn convert_ok(&self, input: &Path, output: &Path, extra: &[&str]) -> Run {
        let run = self.convert(input, output, extra);
        assert_eq!(run.code, 0, "{}", run.dump());
        run
    }
}

fn is_json(content: &str) -> bool {
    content.starts_with('{') && serde_json::from_str::<serde_json::Value>(content).is_ok()
}

// ---------------------------------------------------------------------------------------------------------
// --convert-config

// spec: OUT-288
#[test]
fn converting_there_and_back_keeps_every_byte() {
    let w = Work::new();
    let source = CrawlConfig::load_file(&fixture("profil.osconfig"))
        .unwrap()
        .config;
    let toml = w.put("a.osconfig", &source.to_osconfig_string().unwrap());
    let json = w.path("b.osconfig.json");
    w.convert_ok(&toml, &json, &[]);
    assert!(is_json(&read(&json)));
    w.convert_ok(&json, &w.path("c.osconfig"), &[]);
    assert_eq!(
        read(&w.path("c.osconfig")),
        read(&toml),
        "TOML → JSON → TOML"
    );
    w.convert_ok(&w.path("c.osconfig"), &w.path("d.osconfig.json"), &[]);
    assert_eq!(
        read(&w.path("d.osconfig.json")),
        read(&json),
        "JSON → TOML → JSON"
    );
}

// Klarstellung vom 28.12.2026: Datumswerte aus TOML stehen in JSON als Text.
// spec: OUT-288
#[test]
fn converting_writes_toml_dates_as_text() {
    let w = Work::new();
    let input = w.put(
        "datum.osconfig",
        "[[ai.questions]]\ntag = 2026-12-28\nzeitpunkt = 2026-12-28T10:15:00Z\n",
    );
    let out = w.path("datum.osconfig.json");
    w.convert_ok(&input, &out, &[]);
    let value: serde_json::Value = serde_json::from_str(&read(&out)).unwrap();
    assert_eq!(
        value["ai"]["questions"],
        serde_json::json!([{"tag": "2026-12-28", "zeitpunkt": "2026-12-28T10:15:00Z"}])
    );
}

// spec: OUT-288
#[test]
fn lost_comments_are_mentioned_only_when_there_are_any() {
    let w = Work::new();
    let mentions = |run: &Run| run.stderr.contains("Kommentar");
    let run = w.convert_ok(&fixture("profil.osconfig"), &w.path("a.osconfig.json"), &[]);
    assert!(mentions(&run), "{}", run.dump());
    // Rauten in Texten sind keine Kommentare; JSON hat keine.
    let hash = "[scope]\nexclude = [\"a#b\", 'c#d', \"e\\\" # f\"]\n[robots.custom_files]\n\"x\" = \"\"\"\n# Zeile\n\"\"\"\n";
    let plain = w.put("ohne.osconfig", hash);
    let run = w.convert_ok(&plain, &w.path("b.osconfig.json"), &[]);
    assert!(!mentions(&run), "{}", run.dump());
    let run = w.convert_ok(&fixture("profil.osconfig.json"), &w.path("c.osconfig"), &[]);
    assert!(!mentions(&run), "{}", run.dump());
    // Beide Fixtures beschreiben dieselbe Konfiguration.
    let load = |name: &str| CrawlConfig::load_file(&w.path(name)).unwrap().config;
    assert_eq!(load("a.osconfig.json"), load("c.osconfig"));
}

// spec: OUT-288
#[test]
fn the_output_format_follows_the_extension_and_the_input_format_the_content() {
    let w = Work::new();
    let json_in_toml_name = w.put("x.osconfig", &read(&fixture("profil.osconfig.json")));
    let toml_in_json_name = w.put("y.osconfig.json", &read(&fixture("profil.osconfig")));
    for (i, input) in [json_in_toml_name, toml_in_json_name].iter().enumerate() {
        for (name, json) in [
            ("a.osconfig.json", true),
            ("a.json", true),
            ("a.osconfig", false),
            ("a.txt", false),
            ("a", false),
        ] {
            let out = w.path(&format!("{i}-{name}"));
            w.convert_ok(input, &out, &[]);
            assert_eq!(is_json(&read(&out)), json, "{}", out.display());
        }
    }
}

// spec: OUT-288
// spec: OUT-204
#[test]
fn invalid_input_ends_with_code_2_line_and_column_and_writes_nothing() {
    let w = Work::new();
    for (name, content, line) in [
        (
            "typ.osconfig.json",
            "{\n  \"limits\": {\n    \"max_depth\": \"abc\"\n  }\n}",
            3,
        ),
        ("typ.osconfig", "[limits]\n\nmax_depth = \"abc\"\n", 3),
        (
            "syntax.osconfig.json",
            "{\n  \"limits\": {\n    \"max_depth\" 3\n  }\n}",
            3,
        ),
        ("syntax.osconfig", "[limits]\n\nmax_depth 3\n", 3),
        (
            "null.osconfig.json",
            "{\n  \"scope\": {\n    \"include\": [null]\n  }\n}",
            3,
        ),
        (
            "doppelt.osconfig.json",
            "{\n  \"speed\": {\"threads\": 5,\n  \"threads\": 5}\n}",
            3,
        ),
        (
            "wert.osconfig.json",
            "{\n  \"speed\": {\n    \"threads\": 0\n  }\n}",
            3,
        ),
    ] {
        let input = w.put(name, content);
        let out = w.path("ziel.osconfig.json");
        let run = w.convert(&input, &out, &[]);
        assert_eq!(run.code, 2, "{name}: {}", run.dump());
        assert!(
            run.stderr.contains(&format!("Zeile {line}, Spalte ")),
            "{name}: {}",
            run.dump()
        );
        assert!(
            run.last_line().contains("Exit-Code 2"),
            "{name}: {}",
            run.dump()
        );
        assert!(!out.exists(), "{name}: Ausgabe trotz Fehler");
    }
    let run = w.convert(&w.path("fehlt.osconfig"), &w.path("ziel.osconfig"), &[]);
    assert_eq!(run.code, 2, "{}", run.dump());
    // Kein UTF-8
    let binary = w.path("binaer.osconfig.json");
    std::fs::write(&binary, b"{\"generator\":\"\xff\xfe\"}").unwrap();
    let run = w.convert(&binary, &w.path("ziel.osconfig"), &[]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(!w.path("ziel.osconfig").exists());
}

// spec: OUT-288
#[test]
fn an_existing_output_is_replaced_only_with_overwrite() {
    let w = Work::new();
    let out = w.put("da.osconfig.json", "alter Inhalt");
    let run = w.convert(&fixture("profil.osconfig"), &out, &[]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(read(&out), "alter Inhalt");
    // Eine ungültige Eingabe rührt die Ausgabe auch mit --overwrite nicht an.
    let broken = w.put("kaputt.osconfig.json", "{");
    let run = w.convert(&broken, &out, &["--overwrite"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(read(&out), "alter Inhalt");
    w.convert_ok(&fixture("profil.osconfig"), &out, &["--overwrite"]);
    assert!(is_json(&read(&out)));
}

// Eingabe und Ausgabe sind dieselbe Datei: Das ist auch eine vorhandene Ausgabedatei.
// spec: OUT-288
#[test]
fn converting_a_file_onto_itself_needs_overwrite_too() {
    let w = Work::new();
    let original = read(&fixture("profil.osconfig"));
    let file = w.put("selbst.json", &original);
    assert_eq!(w.convert(&file, &file, &[]).code, 2);
    assert_eq!(read(&file), original);
    w.convert_ok(&file, &file, &["--overwrite"]);
    assert!(is_json(&read(&file)));
}

// spec: OUT-288
// spec: OUT-204
#[test]
fn a_write_error_ends_with_code_3_and_leaves_nothing_behind() {
    let w = Work::new();
    w.put("datei", "kein Ordner");
    std::fs::create_dir(w.path("ordner.json")).unwrap();
    let before = file_names(w.env.work.path());
    for (out, extra) in [
        (w.path("datei").join("ziel.osconfig.json"), &[][..]),
        (w.path("ordner.json"), &["--overwrite"][..]),
    ] {
        let run = w.convert(&fixture("profil.osconfig"), &out, extra);
        assert_eq!(run.code, 3, "{}: {}", out.display(), run.dump());
        assert!(run.last_line().contains("Exit-Code 3"), "{}", run.dump());
    }
    assert_eq!(file_names(w.env.work.path()), before, "Reste im Ordner");
    assert!(w.path("ordner.json").is_dir());
}

// spec: OUT-288
// spec: OUT-226
#[test]
fn unknown_fields_and_newer_versions_warn_and_are_not_written() {
    let w = Work::new();
    let input = w.put(
        "neu.osconfig.json",
        r#"{"schema_version": 99, "generator": "openspider 99.0.0", "speed": {"threads": 3, "turbo": true}, "neu": {"x": 1}}"#,
    );
    let out = w.path("neu.osconfig");
    let run = w.convert_ok(&input, &out, &[]);
    for needle in ["schema_version", "speed.turbo", "neu"] {
        assert!(run.stderr.contains(needle), "{needle}: {}", run.dump());
    }
    let written = read(&out);
    for gone in ["turbo", "99.0.0", "schema_version = 99"] {
        assert!(!written.contains(gone), "{gone} geschrieben");
    }
    assert_eq!(
        CrawlConfig::load_str(&written)
            .unwrap()
            .config
            .speed
            .threads,
        3
    );
}

// spec: OUT-288
// spec: OUT-225
#[test]
fn secrets_reach_neither_the_output_file_nor_the_messages() {
    let w = Work::new();
    let unknown = format!(
        r#"{{"auth":{{"basic":[{{"prefix":"https://example.com/","username":"u","secret_ref":"s","password":"{SECRET}"}}]}},"api":{{"psi":{{"api_key":"{SECRET}"}}}}}}"#
    );
    let input = w.put("geheim.osconfig.json", &unknown);
    for name in ["aus.osconfig", "aus.osconfig.json"] {
        let run = w.convert_ok(&input, &w.path(name), &[]);
        assert!(
            run.stderr.contains("auth.basic[0].password"),
            "{}",
            run.dump()
        );
        assert!(!run.dump().contains(SECRET), "{}", run.dump());
        assert!(!read(&w.path(name)).contains(SECRET), "{name}");
    }
    for broken in [
        format!(r#"{{"auth":{{"basic":"u:{SECRET}"}}}}"#),
        format!(r#"{{"api":{{"psi":"{SECRET}"}}}}"#),
        format!(r#"{{"token":"{SECRET}" "x":1}}"#),
        format!("[api]\npsi = \"{SECRET}\"\n"),
        format!("token = \"{SECRET}\" x\n"),
    ] {
        let input = w.put("kaputt.osconfig", &broken);
        let run = w.convert(&input, &w.path("nie.osconfig"), &[]);
        assert_eq!(run.code, 2, "{}", run.dump());
        assert!(!run.dump().contains(SECRET), "{}", run.dump());
    }
}

// spec: OUT-288
#[test]
fn very_deep_and_broken_files_end_with_code_2() {
    const DEEP: usize = 200_000;
    let w = Work::new();
    for (name, content) in [
        (
            "listen",
            format!("{{\"scope\":{{\"include\":{}", "[".repeat(DEEP)),
        ),
        (
            "listen-zu",
            format!(
                "{{\"scope\":{{\"include\":{}{}}}}}",
                "[".repeat(DEEP),
                "]".repeat(DEEP)
            ),
        ),
        ("objekte", "{\"speed\":".repeat(DEEP)),
        ("klammer", "{".into()),
        ("null-bytes", format!("{{{}", "\0".repeat(64))),
        ("halb", "{\"speed\":{\"threads\":".into()),
    ] {
        let input = w.put(name, &content);
        let run = w.convert(&input, &w.path("nie.json"), &[]);
        assert_eq!(
            run.code, 2,
            "{name}: exit {}\n{:.500}",
            run.code, run.stderr
        );
        assert!(
            run.stderr.len() < 10_000,
            "{name}: Meldung wiederholt die Datei"
        );
        assert!(!w.path("nie.json").exists());
    }
}

// ---------------------------------------------------------------------------------------------------------
// --config

async fn crawl(profile: &Path) -> (Env, Run, Vec<(String, String)>) {
    let site = site("out-basic-site").await;
    let base = site.base_url();
    let env = Env::new();
    let args = [
        "--crawl",
        base.as_str(),
        "--config",
        &text(profile),
        "--save-crawl",
        "--export-tabs",
        "Internal:All,Response Codes:All,Page Titles:All",
        "--output-folder",
        &text(&env.out()),
    ]
    .map(str::to_string)
    .to_vec();
    let run = env.run_async(args).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let exports = file_names(&env.out())
        .into_iter()
        .filter(|name| name.ends_with(".csv"))
        .map(|name| {
            let rows = read_csv(&env.out().join(&name));
            (name, golden_text(&rows, &[&base]))
        })
        .collect();
    (env, run, exports)
}

// spec: OUT-288
// spec: OUT-186
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn both_formats_give_the_same_crawl_and_exports() {
    let (toml_env, _, toml) = crawl(&fixture("profil.osconfig")).await;
    let (json_env, _, json) = crawl(&fixture("profil.osconfig.json")).await;
    assert_eq!(toml.len(), 3, "Voraussetzung: drei Exporte");
    assert_eq!(json, toml);
    let addresses = |env: &Env| {
        let mut all = column(&read_csv(&env.out().join("internal_all.csv")), "Address");
        all.sort();
        all.len()
    };
    assert_eq!(addresses(&json_env), addresses(&toml_env));
    // Das Profil wirkt: `/privat/` ist ausgeschlossen, und die eingebettete Konfiguration ist dieselbe.
    let internal = &json
        .iter()
        .find(|(n, _)| n == "internal_all.csv")
        .unwrap()
        .1;
    assert!(!internal.contains("/privat/"), "{internal}");
    let stored = |env: &Env| {
        let files = env.crawl_files();
        assert_eq!(files.len(), 1);
        let mut cfg = os_store::CrawlFile::open(&files[0], os_store::OpenMode::ReadOnly)
            .unwrap()
            .config()
            .unwrap();
        // Der Ausgabeordner gehört zum Lauf, nicht zum Profil; hier hat jeder Lauf seinen eigenen.
        assert_eq!(cfg.custom_js.output_dir.take(), Some(env.out()));
        cfg
    };
    assert_eq!(stored(&json_env), stored(&toml_env));
}

// spec: OUT-288
// spec: OUT-186
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_broken_json_profile_stops_before_the_crawl() {
    let site = site("out-basic-site").await;
    let w = Work::new();
    let profile = w.put(
        "kaputt.osconfig.json",
        "{\n  \"speed\": {\n    \"threads\": \"viele\"\n  }\n}",
    );
    let run = w
        .env
        .run_async(vec![
            "--crawl".to_string(),
            site.base_url(),
            "--config".to_string(),
            text(&profile),
        ])
        .await;
    assert_eq!(run.code, 2, "{}", run.dump());
    assert!(run.stderr.contains("Zeile 3, Spalte "), "{}", run.dump());
    assert!(run.stderr.contains("speed.threads"), "{}", run.dump());
    assert_eq!(site.requests().len(), 0);
    assert!(w.env.crawl_files().is_empty());
}

// spec: OUT-288
// spec: OUT-186
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn set_still_wins_over_a_json_profile() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let run = env
        .run_async(vec![
            "--crawl".to_string(),
            site.base_url(),
            "--config".to_string(),
            text(&fixture("profil.osconfig.json")),
            "--set".to_string(),
            "threads=4".to_string(),
        ])
        .await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let stored = os_store::CrawlFile::open(&env.crawl_files()[0], os_store::OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    assert_eq!((stored.speed.threads, stored.title.max_chars), (4, 66));
}

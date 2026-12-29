// acceptance: independent
//! Unabhängige Abnahme OUT-288 in der App: „Laden…“ (Import) nimmt beide Formate, „Speichern unter…“/„Exportieren als JSON“
//! schreibt nach der Endung, Fehler nennen ihre Stelle, Geheimnisse bleiben draußen, der Standard bleibt TOML.
#[path = "runtime_common.rs"]
mod common;

use std::path::{Path, PathBuf};

use os_app::dto::CmdError;
use os_app::{App, ErrorCode};
use os_model::config::DEFAULT_PROFILE_FILE;
use os_model::CrawlConfig;
use serde_json::{json, Value};

const SECRET: &str = "sk-geheim-288-app";
const TOML: &str = include_str!("../../../tests/fixtures/acceptance-out288/profil.osconfig");
const JSON: &str = include_str!("../../../tests/fixtures/acceptance-out288/profil.osconfig.json");

async fn try_call(app: &App, name: &str, args: Value) -> Result<Value, CmdError> {
    app.dispatch(common::ctx(), name, args).await
}

async fn call(app: &App, name: &str, args: Value) -> Value {
    let shown = args.to_string();
    try_call(app, name, args)
        .await
        .unwrap_or_else(|e| panic!("{name} {shown}: {e:?}"))
}

/// App-Daten und Austauschordner getrennt, damit die Suche nach Geheimnissen nur die Daten der App sieht.
struct Setup {
    data: tempfile::TempDir,
    outside: tempfile::TempDir,
    app: App,
}

impl Setup {
    fn new() -> Setup {
        let data = tempfile::tempdir().unwrap();
        let app = common::new_app(data.path());
        Setup {
            data,
            outside: tempfile::tempdir().unwrap(),
            app,
        }
    }

    fn put(&self, name: &str, text: &str) -> PathBuf {
        let path = self.outside.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    async fn import(&self, name: &str, text: &str) -> Value {
        let path = self.put(name, text);
        call(&self.app, "profile.import", json!({ "path": path })).await
    }

    async fn config(&self, profile: &str) -> Value {
        call(&self.app, "profile.load", json!({ "name": profile })).await["config"].clone()
    }

    async fn export(&self, profile: &str, file: &str) -> String {
        let path = self.outside.path().join(file);
        let args = json!({ "name": profile, "path": path });
        call(&self.app, "profile.export", args).await;
        std::fs::read_to_string(&path).unwrap()
    }
}

fn is_json(text: &str) -> bool {
    text.starts_with('{') && serde_json::from_str::<Value>(text).is_ok()
}

fn files_below(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_below(&path, out);
        } else {
            out.push(path);
        }
    }
}

// spec: OUT-288
// spec: OUT-220
#[tokio::test]
async fn both_formats_import_to_the_same_profile_whatever_the_extension() {
    let s = Setup::new();
    let mut configs = Vec::new();
    for (file, text) in [
        ("eins.osconfig", TOML),
        ("zwei.osconfig.json", JSON),
        ("drei.osconfig", JSON),
        ("vier.osconfig.json", TOML),
    ] {
        let info = s.import(file, text).await;
        // Der Profilname ist der Dateiname ohne die Formatendung.
        let name = file.split('.').next().unwrap();
        assert_eq!(info["name"], name, "{info}");
        configs.push(s.config(name).await);
    }
    assert_eq!(configs[0]["title"]["max_chars"], 66);
    for other in &configs[1..] {
        assert_eq!(other, &configs[0]);
    }
}

// spec: OUT-288
#[tokio::test]
async fn a_profile_exports_in_both_formats_without_loss() {
    let s = Setup::new();
    s.import("kunde.osconfig", TOML).await;
    let json = s.export("kunde", "raus.osconfig.json").await;
    let toml = s.export("kunde", "raus.osconfig").await;
    assert!(is_json(&json) && !is_json(&toml));
    let load = |text: &str| CrawlConfig::load_str(text).unwrap().config;
    assert_eq!(load(&json), load(&toml));
    // Über die App und zurück: byte-identisch.
    s.import("zurueck.osconfig.json", &json).await;
    assert_eq!(s.export("zurueck", "nochmal.osconfig.json").await, json);
    assert_eq!(s.export("zurueck", "nochmal.osconfig").await, toml);
}

// TOML bleibt das Standardformat: `default.osconfig` entsteht auch aus einem JSON-Import als TOML.
// spec: OUT-288
// spec: OUT-220
#[tokio::test]
async fn the_default_profile_stays_toml() {
    let s = Setup::new();
    s.import("kunde.osconfig.json", JSON).await;
    call(&s.app, "profile.setDefault", json!({ "name": "kunde" })).await;
    let mut files = Vec::new();
    files_below(s.data.path(), &mut files);
    let default = files
        .iter()
        .find(|p| p.ends_with(DEFAULT_PROFILE_FILE))
        .unwrap_or_else(|| panic!("{DEFAULT_PROFILE_FILE} fehlt: {files:?}"));
    let text = std::fs::read_to_string(default).unwrap();
    assert!(!is_json(&text), "{text}");
    assert_eq!(
        CrawlConfig::load_str(&text).unwrap().config.title.max_chars,
        66
    );
    assert!(
        !files.iter().any(|p| p.ends_with("default.osconfig.json")),
        "{files:?}"
    );
}

// spec: OUT-288
// spec: OUT-221
#[tokio::test]
async fn a_broken_json_file_is_refused_with_its_place_and_nothing_is_stored() {
    let s = Setup::new();
    for (file, text, line) in [
        (
            "typ.osconfig.json",
            "{\n  \"limits\": {\n    \"max_depth\": \"abc\"\n  }\n}",
            3,
        ),
        (
            "syntax.osconfig.json",
            "{\n  \"limits\": {\n    \"max_depth\" 3\n  }\n}",
            3,
        ),
        (
            "null.osconfig.json",
            "{\n  \"scope\": {\n    \"include\": [null]\n  }\n}",
            3,
        ),
    ] {
        let path = s.put(file, text);
        let e = try_call(&s.app, "profile.import", json!({ "path": path }))
            .await
            .unwrap_err();
        assert_eq!(e.code, ErrorCode::InvalidInput, "{file}: {e:?}");
        assert_eq!(e.args.get("line"), Some(&json!(line)), "{file}: {e:?}");
        assert!(e.args.contains_key("column"), "{file}: {e:?}");
    }
    let deep = s.put("tief.osconfig.json", &"{\"speed\":".repeat(200_000));
    try_call(&s.app, "profile.import", json!({ "path": deep }))
        .await
        .unwrap_err();
    assert_eq!(call(&s.app, "profile.list", Value::Null).await, json!([]));
}

// spec: OUT-288
// spec: OUT-226
#[tokio::test]
async fn unknown_fields_and_newer_versions_load_with_a_notice() {
    let s = Setup::new();
    s.import(
        "neu.osconfig.json",
        r#"{"schema_version": 99, "speed": {"threads": 3, "turbo": true}}"#,
    )
    .await;
    assert_eq!(s.config("neu").await["speed"]["threads"], 3);
    let tick = s.app.assemble_tick().unwrap();
    let shown = format!("{:?}", tick.notices);
    for path in ["schema_version", "speed.turbo"] {
        assert!(shown.contains(path), "{path}: {shown}");
    }
}

// spec: OUT-288
// spec: OUT-225
#[tokio::test]
async fn secrets_from_a_json_file_stay_out_of_files_and_messages() {
    let s = Setup::new();
    s.import(
        "geheim.osconfig.json",
        &format!(
            r#"{{"auth":{{"basic":[{{"prefix":"https://example.com/","username":"u","secret_ref":"s","password":"{SECRET}"}}]}},"api":{{"psi":{{"api_key":"{SECRET}"}}}}}}"#
        ),
    )
    .await;
    assert!(!s.config("geheim").await.to_string().contains(SECRET));
    for file in ["raus.osconfig.json", "raus.osconfig"] {
        assert!(!s.export("geheim", file).await.contains(SECRET), "{file}");
    }
    let notices = s.app.assemble_tick().map(|t| format!("{:?}", t.notices));
    assert!(!notices.unwrap_or_default().contains(SECRET));
    for text in [
        format!(r#"{{"api":{{"psi":"{SECRET}"}}}}"#),
        format!(r#"{{"token":"{SECRET}" "x":1}}"#),
    ] {
        let path = s.put("kaputt.osconfig.json", &text);
        let e = try_call(&s.app, "profile.import", json!({ "path": path }))
            .await
            .unwrap_err();
        assert!(!format!("{e:?}").contains(SECRET), "{e:?}");
    }
    let mut files = Vec::new();
    files_below(s.data.path(), &mut files);
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        let hit = bytes.windows(SECRET.len()).any(|w| w == SECRET.as_bytes());
        assert!(!hit, "{}", file.display());
    }
}

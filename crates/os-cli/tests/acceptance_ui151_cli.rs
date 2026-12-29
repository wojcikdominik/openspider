//! Unabhängige Abnahme UI-151 (Kommandozeile): Crawl mit angepasstem Profil über `--config`, Exporte mit wirksamer Einstufung, Warnung
//! mit Feldpfad bei unbekannter Kennung, unveränderte Dateien ohne Anpassung.
// acceptance: independent

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::{column, read_csv, site, Env};
use os_model::CrawlConfig;
use os_store::{CrawlFile, OpenMode};

const TWINS: &str = "Page Titles: Duplicate";
const ALT: &str = "Images: Missing Alt Text";

/// Eine Abschaltung, eine Umstufung und eine unbekannte Kennung (Testfixture-Beschreibung der Spec).
const CUSTOM: &str = r#"schema_version = 2

[[issues.overrides]]
id = "page-titles-duplicate"
enabled = false

[[issues.overrides]]
id = "images-missing-alt-text"
type = "Issue"
priority = "High"

[[issues.overrides]]
id = "from-a-newer-version"
type = "Warning"
"#;

const EXPORTS: [&str; 6] = [
    "--bulk-export",
    "Issues:All Issues",
    "--save-report",
    "Sidebar:Issues",
    "--export-tabs",
    "Page Titles:Duplicate",
];

fn files(dir: &Path, prefix: &str, out: &mut BTreeMap<String, PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = format!("{prefix}{}", path.file_name().unwrap().to_string_lossy());
        if path.is_dir() {
            files(&path, &format!("{name}/"), out);
        } else {
            out.insert(name, path);
        }
    }
}

/// Die CSV-Dateien des Ausgabeordners. Daneben darf dort nur die Crawl-Datei von `--save-crawl` liegen.
fn written(env: &Env, dir: &str) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    files(&env.work.path().join(dir), "", &mut out);
    out.remove("crawl.ospider");
    assert!(!out.is_empty(), "keine Exporte in {dir}");
    assert!(out.keys().all(|k| k.ends_with(".csv")), "{:?}", out.keys());
    out
}

fn bytes(files: &BTreeMap<String, PathBuf>) -> BTreeMap<String, Vec<u8>> {
    files
        .iter()
        .map(|(k, p)| (k.clone(), std::fs::read(p).unwrap()))
        .collect()
}

fn args(env: &Env, source: [&str; 2], dir: &str) -> Vec<String> {
    source
        .iter()
        .copied()
        .chain(EXPORTS)
        .map(String::from)
        .chain([
            "--output-folder".to_string(),
            env.work.path().join(dir).to_string_lossy().into_owned(),
        ])
        .collect()
}

/// Name → (Typ, Priorität, `Customised`) aller Issue-Listen des Ordners; jede muss dasselbe sagen.
fn listed(files: &BTreeMap<String, PathBuf>) -> BTreeMap<String, (String, String, Option<String>)> {
    let mut lists = Vec::new();
    for path in files.values() {
        let rows = read_csv(path);
        if !rows[0].iter().any(|h| h == "Issue Name") {
            continue;
        }
        let customised = rows[0].iter().any(|h| h == "Customised");
        let marks: Vec<Option<String>> = if customised {
            column(&rows, "Customised").into_iter().map(Some).collect()
        } else {
            vec![None; rows.len() - 1]
        };
        let map: BTreeMap<_, _> = column(&rows, "Issue Name")
            .into_iter()
            .zip(column(&rows, "Issue Type"))
            .zip(column(&rows, "Issue Priority"))
            .zip(marks)
            .map(|(((n, t), p), c)| (n, (t, p, c)))
            .collect();
        lists.push(map);
    }
    assert_eq!(lists.len(), 2, "Issues-Übersicht und Panel-Export");
    assert_eq!(lists[0], lists[1]);
    lists.remove(0)
}

// spec: UI-151
// spec: OUT-221
// acceptance: independent
#[tokio::test(flavor = "multi_thread")]
async fn the_profile_of_a_crawl_rates_all_exports_and_an_unknown_id_only_warns() {
    let site = site("ui/fx-issues-acceptance").await;
    let env = Env::new();
    let profile = env.work.path().join("custom.osconfig");
    std::fs::write(&profile, CUSTOM).unwrap();
    let start = site.url("/");
    let mut list = args(&env, ["--crawl", &start], "custom");
    list.extend([
        "--config".to_string(),
        profile.to_string_lossy().into_owned(),
        "--save-crawl".to_string(),
    ]);
    let run = env.run_async(list).await;
    assert_eq!(run.code, 0, "{}", run.dump());
    let all = format!("{}{}", run.stdout, run.stderr);
    let warning = all
        .lines()
        .find(|l| l.contains("from-a-newer-version"))
        .unwrap_or_else(|| panic!("keine Warnung: {}", run.dump()));
    assert!(warning.contains("issues.overrides[2]"), "{warning}");
    assert!(!all.contains("issues.overrides[0]") && !all.contains("issues.overrides[1]"));

    let custom = written(&env, "custom");
    let rows = listed(&custom);
    assert!(!rows.contains_key(TWINS));
    let yes = Some("Yes".to_string());
    assert_eq!(rows[ALT], ("Issue".into(), "High".into(), yes.clone()));
    assert!(rows.iter().all(|(n, r)| (r.2 == yes) == (n == ALT)));

    // Dieselbe gespeicherte Crawl-Datei ohne Anpassung: Katalogwerte, keine Spalte. Ein Profil, das nur eine unbekannte Kennung nennt, ergibt
    // Byte für Byte dieselben Dateien. Der Tab-Export hängt nie an der Einstufung.
    let crawls = env.crawl_files();
    assert_eq!(crawls.len(), 1);
    let source = crawls[0].to_string_lossy().into_owned();
    let set = |cfg: &CrawlConfig| {
        CrawlFile::open(&crawls[0], OpenMode::ReadWrite)
            .unwrap()
            .set_config(cfg)
            .unwrap();
    };
    let stored = CrawlFile::open(&crawls[0], OpenMode::ReadOnly)
        .unwrap()
        .config()
        .unwrap();
    let mut plain = stored.clone();
    plain.issues.overrides.clear();
    let mut unknown = stored.clone();
    unknown.issues.overrides = CrawlConfig::load_str(CUSTOM)
        .unwrap()
        .config
        .issues
        .overrides
        .split_off(2);
    for (dir, cfg) in [("again", &stored), ("plain", &plain), ("unknown", &unknown)] {
        set(cfg);
        let run = env
            .run_async(args(&env, ["--load-crawl", &source], dir))
            .await;
        assert_eq!(run.code, 0, "{dir}: {}", run.dump());
    }
    assert_eq!(bytes(&written(&env, "again")), bytes(&custom));
    let plain = written(&env, "plain");
    let rows = listed(&plain);
    assert_eq!(rows[TWINS], ("Opportunity".into(), "Medium".into(), None));
    assert_eq!(rows[ALT], ("Issue".into(), "Low".into(), None));
    assert!(bytes(&written(&env, "unknown")) == bytes(&plain));
    let tab = |f: &BTreeMap<String, PathBuf>| {
        let hits: Vec<Vec<u8>> = f
            .iter()
            .filter(|(k, _)| !k.contains('/') && k.contains("duplicate"))
            .map(|(_, p)| std::fs::read(p).unwrap())
            .collect();
        assert_eq!(hits.len(), 1, "{:?}", f.keys());
        hits
    };
    assert_eq!(tab(&custom), tab(&plain));
}

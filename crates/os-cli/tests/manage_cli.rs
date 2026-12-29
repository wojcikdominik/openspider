//! Verwaltung von Crawls und Projekten in der Kommandozeile (OUT-287): 3 Projekte (eines gesperrt, eines leer),
//! 6 Crawls (einer gesperrt, einer laufend mit simuliertem Heartbeat, einer in einem gespeicherten Vergleich).

mod common;

use std::path::{Path, PathBuf};

use common::{Env, Run};
use os_model::time::SystemClock;
use os_model::{Clock, CrawlConfig, CrawlId, CrawlMode, IdSource, SeededIds, Timestamp};
use os_store::registry::{self, Manager};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use serde_json::{json, Value};

struct Fixture {
    env: Env,
    ids: Vec<String>,
}

const FREE: usize = 0;
const LOCKED: usize = 1;
const RUNNING: usize = 2;
const COMPARED: usize = 3;
const IN_LOCKED_PROJECT: usize = 4;
const PLAIN: usize = 5;

impl Fixture {
    fn new() -> Fixture {
        let env = Env::new();
        let dir = env.crawls_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let ids: Vec<CrawlId> = (0..6)
            .map(|i| SeededIds::new(i).new_crawl_id(Timestamp::from_unix_millis(1_790_000_000_000)))
            .collect();
        let projects = ["Kunde A", "Kunde A", "Kunde A", "", "Archiv", ""];
        for (i, id) in ids.iter().enumerate() {
            let file = CrawlFile::create(
                &registry::path_for(&dir, id),
                &CrawlInit {
                    crawl_id: *id,
                    mode: CrawlMode::Spider,
                    start_url: Some("http://site.test/".into()),
                    list_source: None,
                    project: projects[i].into(),
                    name: format!("Crawl {i}"),
                    config: CrawlConfig::default(),
                    created_at: Timestamp::from_unix_millis(1_790_000_000_000),
                },
                StorageProfile::Balanced,
            )
            .unwrap();
            file.set_meta("state", "Completed").unwrap();
        }
        let mut m = Manager::open(&dir).unwrap();
        m.projects().unwrap();
        m.create_project("leer", "Leer").unwrap();
        m.lock(&ids[LOCKED], true, SystemClock.now()).unwrap();
        m.lock_project("Archiv", true).unwrap();
        drop(m);
        let comparisons = dir.join("comparisons");
        std::fs::create_dir_all(&comparisons).unwrap();
        let name = format!(
            "{}-{}-0123456789abcdef.oscompare",
            ids[COMPARED], ids[PLAIN]
        );
        let file =
            CrawlFile::open(&registry::path_for(&dir, &ids[PLAIN]), OpenMode::ReadWrite).unwrap();
        attach(&file, &comparisons.join(name));
        file.conn()
            .execute_batch(
                "CREATE TABLE c.metadata(key TEXT PRIMARY KEY,value TEXT NOT NULL); \
                 INSERT INTO c.metadata VALUES('name','Kunde A – neu vs alt');",
            )
            .unwrap();
        drop(file);
        let f = Fixture {
            env,
            ids: ids.iter().map(CrawlId::to_string).collect(),
        };
        f.own(RUNNING, "Running");
        f
    }

    fn path(&self, crawl: usize) -> PathBuf {
        registry::path_for(&self.env.crawls_dir(), &self.ids[crawl].parse().unwrap())
    }

    /// Simulierter Heartbeat eines anderen Prozesses, mit Vorsprung für langsame Testläufe.
    fn own(&self, crawl: usize, state: &str) {
        let file = CrawlFile::open(&self.path(crawl), OpenMode::ReadWrite).unwrap();
        let soon = Timestamp::from_unix_millis(SystemClock.now().unix_millis() + 600_000);
        file.set_meta("state", state).unwrap();
        file.set_meta("owner_kind", "cli").unwrap();
        file.set_meta("owner_pid", "424242").unwrap();
        file.set_meta("heartbeat_at", &soon.to_db()).unwrap();
    }

    fn json(&self, args: &[&str]) -> (Run, Value) {
        let mut all = args.to_vec();
        all.push("--json");
        let run = self.env.run(&all);
        let v = serde_json::from_str(&run.stdout)
            .unwrap_or_else(|e| panic!("kein JSON ({e}): {}", run.dump()));
        (run, v)
    }

    fn listed(&self) -> Vec<Value> {
        self.json(&["--list-crawls"]).1.as_array().unwrap().clone()
    }

    fn entry(&self, crawl: usize) -> Option<Value> {
        self.listed()
            .into_iter()
            .find(|c| c["id"] == self.ids[crawl].as_str())
    }

    fn projects(&self) -> Vec<String> {
        self.json(&["--list-projects"])
            .1
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_string())
            .collect()
    }
}

/// Bindet eine gespeicherte Vergleichsdatei als `c` ein (die CLI-Tests haben kein eigenes SQLite).
/// `CrawlFile` legt keine Datenbanken an; eine leere Datei gilt als leere Datenbank.
fn attach(file: &CrawlFile, path: &Path) {
    std::fs::File::options()
        .append(true)
        .create(true)
        .open(path)
        .unwrap();
    file.conn()
        .execute("ATTACH DATABASE ?1 AS c", [path.to_string_lossy()])
        .unwrap();
}

fn bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

// spec: OUT-287
#[test]
fn deleting_frees_the_file_and_removes_the_id_from_the_list() {
    let f = Fixture::new();
    let size = std::fs::metadata(f.path(FREE)).unwrap().len();
    let (run, v) = f.json(&["--delete-crawl", &f.ids[FREE], "--yes"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(
        v,
        json!({"action":"delete-crawl","ok":true,"results":[
            {"id":f.ids[FREE],"result":"done","reason":null,"freed_bytes":size}]})
    );
    assert!(!f.path(FREE).exists());
    assert!(f.entry(FREE).is_none());
    assert_eq!(f.listed().len(), 5);
    // Ohne --json eine Zeile je Objekt.
    let run = f.env.run(&["--delete-crawl", &f.ids[PLAIN], "--yes"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(
        run.stdout
            .starts_with(&format!("deleted {} Crawl 5 (", f.ids[PLAIN])),
        "{}",
        run.dump()
    );
}

// spec: OUT-287, OUT-228
#[test]
fn protected_crawls_are_refused_and_nothing_else_changes() {
    let f = Fixture::new();
    for (crawl, reason) in [
        (LOCKED, "locked"),
        (IN_LOCKED_PROJECT, "project_locked"),
        (RUNNING, "running"),
    ] {
        let before = bytes(&f.path(crawl));
        let both = format!("{},{}", f.ids[FREE], f.ids[crawl]);
        let (run, v) = f.json(&["--delete-crawl", &both, "--yes"]);
        assert_eq!(run.code, 2, "{}", run.dump());
        assert_eq!(v["ok"], false);
        assert_eq!(
            v["results"],
            json!([{"id":f.ids[crawl],"result":"refused","reason":reason}])
        );
        assert!(f.path(FREE).exists(), "auch der zulässige Crawl bleibt");
        assert_eq!(bytes(&f.path(crawl)), before);
        let run = f.env.run(&["--delete-crawl", &f.ids[crawl], "--yes"]);
        assert_eq!(
            run.stdout,
            format!("refused {}: {reason}\n", f.ids[crawl]),
            "{}",
            run.dump()
        );
    }
    // Pausiert, aber der Besitzerprozess wartet noch.
    f.own(FREE, "Paused");
    for args in [
        vec!["--delete-crawl", &f.ids[FREE], "--yes"],
        vec!["--move-crawl", &f.ids[FREE], "--to-project", "Leer"],
    ] {
        let (run, v) = f.json(&args);
        assert_eq!(run.code, 2, "{}", run.dump());
        assert_eq!(v["results"][0]["reason"], "owner_waiting");
    }
    assert_eq!(f.listed().len(), 6);
}

// spec: OUT-287
#[test]
fn nothing_is_deleted_without_an_explicit_confirmation() {
    let f = Fixture::new();
    let (run, v) = f.json(&["--delete-crawl", &f.ids[FREE]]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(v["results"][0]["reason"], "confirmation_required");
    let (run, v) = f.json(&["--delete-project", "Voll"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(v["results"][0]["reason"], "project_not_found");
    assert_eq!(f.listed().len(), 6);
}

// spec: OUT-287
#[test]
fn unknown_ids_and_paths_are_refused() {
    let f = Fixture::new();
    let outside = f.env.work.path().join("fremd.ospider");
    std::fs::copy(f.path(FREE), &outside).unwrap();
    let foreign = SeededIds::new(99)
        .new_crawl_id(Timestamp::from_unix_millis(1_790_000_000_000))
        .to_string();
    let relative = format!("../crawls/{}.ospider", f.ids[FREE]);
    for id in [outside.to_str().unwrap(), &foreign, &relative, "*", ""] {
        let (run, v) = f.json(&["--delete-crawl", id, "--yes"]);
        assert_eq!(run.code, 2, "{id}: {}", run.dump());
        assert_eq!(v["results"][0]["reason"], "not_found", "{id}");
    }
    assert!(outside.exists());
    assert_eq!(f.listed().len(), 6);
}

// spec: OUT-287
#[cfg(unix)]
#[test]
fn a_symbolic_link_is_never_followed() {
    let f = Fixture::new();
    let outside = f.env.work.path().join("ziel.ospider");
    std::fs::rename(f.path(FREE), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, f.path(FREE)).unwrap();
    let before = bytes(&outside);
    for args in [
        vec!["--delete-crawl", &f.ids[FREE], "--yes"],
        vec!["--rename-crawl", &f.ids[FREE], "Neu"],
        vec!["--move-crawl", &f.ids[FREE], "--to-project", "Leer"],
    ] {
        let (run, v) = f.json(&args);
        assert_eq!(run.code, 2, "{}", run.dump());
        assert_eq!(v["results"][0]["reason"], "not_found");
    }
    assert_eq!(bytes(&outside), before);
    assert!(f.path(FREE).symlink_metadata().is_ok());
}

// spec: OUT-287, OUT-228
#[test]
fn renaming_and_moving_keep_the_id() {
    let f = Fixture::new();
    let (run, _) = f.json(&["--rename-crawl", &f.ids[FREE], "Neuer Name"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    let both = format!("{},{}", f.ids[FREE], f.ids[PLAIN]);
    let (run, v) = f.json(&["--move-crawl", &both, "--to-project", "Leer"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(v["results"].as_array().unwrap().len(), 2);
    let entry = f.entry(FREE).unwrap();
    assert_eq!(entry["name"], "Neuer Name");
    assert_eq!(entry["project"], "Leer");
    assert_eq!(f.entry(PLAIN).unwrap()["project"], "Leer");
    // Ein leerer Zielname entfernt die Zuordnung; ein unbekannter ändert nichts.
    let (run, _) = f.json(&["--move-crawl", &f.ids[FREE], "--to-project", ""]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(f.entry(FREE).unwrap()["project"], "");
    let (run, v) = f.json(&["--move-crawl", &f.ids[FREE], "--to-project", "Unbekannt"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(
        v["results"],
        json!([{"project":"Unbekannt","result":"refused","reason":"project_not_found"}])
    );
    let (run, v) = f.json(&["--rename-crawl", &f.ids[LOCKED], "Verboten"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(v["results"][0]["reason"], "locked");
}

// spec: OUT-287
#[test]
fn a_running_crawl_can_be_renamed_but_not_moved() {
    let f = Fixture::new();
    let (run, v) = f.json(&["--move-crawl", &f.ids[RUNNING], "--to-project", "Leer"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(v["results"][0]["reason"], "running");
    assert_eq!(f.entry(RUNNING).unwrap()["project"], "Kunde A");
    let (run, _) = f.json(&["--rename-crawl", &f.ids[RUNNING], "Läuft"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    let entry = f.entry(RUNNING).unwrap();
    assert_eq!(entry["name"], "Läuft");
    assert_eq!(entry["status"], "Running");
}

// spec: OUT-287
#[test]
fn projects_are_created_renamed_and_listed_with_unique_names() {
    let f = Fixture::new();
    let (run, v) = f.json(&["--create-project", "kunde a"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(
        v["results"],
        json!([{"project":"kunde a","result":"refused","reason":"name_exists"}])
    );
    let (run, _) = f.json(&["--create-project", "Neu"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    for (old, new, reason) in [
        ("Neu", "LEER", "name_exists"),
        ("Archiv", "Neuer Name", "project_locked"),
        ("Unbekannt", "Neuer Name", "project_not_found"),
        // Ein laufender Crawl darin würde mit verschoben.
        ("Kunde A", "Neuer Name", "running"),
    ] {
        let (run, v) = f.json(&["--rename-project", old, new]);
        assert_eq!(run.code, 2, "{}", run.dump());
        assert_eq!(v["results"][0]["reason"], reason);
    }
    // Nur die Schreibweise ändern ist kein doppelter Name.
    let (run, _) = f.json(&["--rename-project", "Neu", "NEU"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(f.projects(), ["Archiv", "Kunde A", "Leer", "NEU"]);
    let (_, v) = f.json(&["--list-projects"]);
    assert_eq!(v[0]["locked"], true);
    assert_eq!(v[1]["crawls"], 3);
    assert!(v[1]["size_bytes"].as_u64().unwrap() > 0);
    assert_eq!(v[2]["size_bytes"], 0);
    let table = f.env.run(&["--list-projects"]);
    assert!(table.stdout.starts_with("Name"), "{}", table.dump());
    let run = f.env.run(&["--create-project", "  "]);
    assert_eq!(run.code, 2, "{}", run.dump());
}

// spec: OUT-287
#[test]
fn projects_with_crawls_need_the_explicit_option() {
    let f = Fixture::new();
    let (run, v) = f.json(&["--delete-project", "Leer"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(v["results"][0]["result"], "done");
    let (run, v) = f.json(&["--delete-project", "Kunde A", "--yes"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(v["results"][0]["reason"], "project_not_empty");
    let (run, v) = f.json(&["--delete-project", "Archiv", "--with-crawls", "--yes"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(v["results"][0]["reason"], "project_locked");
    // Ein gesperrter und ein laufender Crawl schützen das ganze Projekt.
    let (run, v) = f.json(&["--delete-project", "Kunde A", "--with-crawls", "--yes"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    let mut reasons: Vec<_> = v["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["reason"].as_str().unwrap())
        .collect();
    reasons.sort();
    assert_eq!(reasons, ["locked", "running"]);
    assert_eq!(f.listed().len(), 6);

    let (run, _) = f.json(&["--create-project", "Voll"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    let both = format!("{},{}", f.ids[FREE], f.ids[PLAIN]);
    let (run, _) = f.json(&["--move-crawl", &both, "--to-project", "Voll"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    let (run, v) = f.json(&["--delete-project", "Voll", "--with-crawls"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(v["results"][0]["reason"], "confirmation_required");
    let (run, v) = f.json(&["--delete-project", "Voll", "--with-crawls", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(v["results"].as_array().unwrap().len(), 3);
    assert_eq!(
        v["results"][2],
        json!({"project":"Voll","result":"done","reason":null})
    );
    assert_eq!(f.projects(), ["Archiv", "Kunde A"]);
    assert_eq!(f.listed().len(), 4);
}

// spec: OUT-287
#[test]
fn a_reused_project_name_never_hits_the_renamed_project() {
    // „Alt“ heißt jetzt „Neu“, seine Kennung lautet aber weiter „Alt“; ein neuer Lauf legt „Alt“ erneut an.
    let f = Fixture::new();
    for (crawl, name) in [(FREE, "Alt"), (PLAIN, "Alt")] {
        let file = CrawlFile::open(&f.path(crawl), OpenMode::ReadWrite).unwrap();
        file.set_meta("project", name).unwrap();
        drop(file);
        if crawl == FREE {
            let (run, _) = f.json(&["--rename-project", "Alt", "Neu"]);
            assert_eq!(run.code, 0, "{}", run.dump());
        }
    }
    assert!(f.projects().contains(&"Alt".to_string()));
    let (run, _) = f.json(&["--delete-project", "Alt", "--with-crawls", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert!(f.entry(PLAIN).is_none());
    assert_eq!(f.entry(FREE).unwrap()["project"], "Neu");
}

// spec: OUT-287, OUT-150
#[test]
fn deleting_a_compared_crawl_names_the_comparison_and_marks_it() {
    let f = Fixture::new();
    let (run, v) = f.json(&["--delete-crawl", &f.ids[COMPARED], "--yes"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    assert_eq!(
        v["results"][0]["comparisons"],
        json!(["Kunde A – neu vs alt"])
    );
    let entry = std::fs::read_dir(f.env.crawls_dir().join("comparisons"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    let file = CrawlFile::open(&f.path(PLAIN), OpenMode::ReadWrite).unwrap();
    attach(&file, &entry.path());
    let status: String = file
        .conn()
        .query_row("SELECT value FROM c.metadata WHERE key='status'", [], |r| {
            r.get(0)
        })
        .unwrap();
    drop(file);
    assert_eq!(status, "unavailable");
    let run = f.env.run(&["--delete-crawl", &f.ids[PLAIN], "--yes"]);
    assert!(
        run.stdout.contains("Kunde A – neu vs alt"),
        "{}",
        run.dump()
    );
}

// spec: OUT-287
#[cfg(unix)]
#[test]
fn a_read_only_folder_is_an_io_error() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let dir = f.env.crawls_dir();
    let mode = |m| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    // Als root gelten Rechte nicht; dann gibt es hier nichts zu prüfen.
    let enforced = std::fs::write(dir.join("probe"), "x").is_err();
    let (run, v) = f.json(&["--delete-crawl", &f.ids[FREE], "--yes"]);
    mode(0o755);
    if !enforced {
        return;
    }
    assert_eq!(run.code, 3, "{}", run.dump());
    assert_eq!(v["ok"], false);
    assert_eq!(
        v["results"],
        json!([{"id":f.ids[FREE],"result":"failed","reason":"io_error"}])
    );
    assert!(f.path(FREE).exists());
}

// spec: OUT-287
#[test]
fn management_options_exclude_each_other_and_crawl_options() {
    let f = Fixture::new();
    let id = f.ids[FREE].clone();
    for args in [
        vec!["--delete-crawl", &id, "--yes", "--create-project", "X"],
        vec!["--delete-crawl", &id, "--yes", "--crawl", "http://a.test/"],
        vec!["--delete-crawl", &id, "--yes", "--crawl-list", "a.txt"],
        vec!["--delete-crawl", &id, "--yes", "--load-crawl", &id],
        vec!["--list-projects", "--run-task", "x"],
        vec!["--move-crawl", &id],
        vec!["--to-project", "Leer"],
        vec!["--with-crawls"],
        vec!["--yes"],
    ] {
        let run = f.env.run(&args);
        assert_eq!(run.code, 2, "{args:?}: {}", run.dump());
        assert!(run.stdout.is_empty(), "{args:?}: {}", run.dump());
    }
    assert_eq!(f.listed().len(), 6);
}

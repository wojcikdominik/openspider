//! Unabhängige Abnahmetests OUT-287: Crawls und Projekte über die Kommandozeile verwalten. Erwartungen nur aus der Spec
//! (OUT-287 mit den Regeln aus OUT-228, OUT-150, OUT-204, OUT-205). Aufbau nach der Testfixture des Eintrags: Projekte
//! „Voll“, „Leer“ und „Gesperrt“ sowie sechs Crawls (gesperrt, laufend mit simuliertem Heartbeat, …). Geprüft werden
//! Exit-Codes, Ausgaben und die Dateien; Heartbeats liegen in der Zukunft (gelten als aktuell) oder weit zurück.

mod common;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use common::{site, Env, Run};
use os_model::time::{IdSource, SeededIds};
use os_model::{Clock, CrawlConfig, CrawlId, CrawlMode, SystemClock, Timestamp};
use os_store::registry::Manager;
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use serde_json::{json, Value};

const FUTURE: &str = "2099-01-01T00:00:00.000Z";
const LONG_AGO: &str = "2020-01-01T00:00:00.000Z";
const FOREIGN_PID: &str = "4294967294";

struct Fixture {
    env: Env,
    /// Zwei gewöhnliche Crawls im Projekt „Voll“.
    a: String,
    b: String,
    /// Gesperrt, ohne Projekt.
    locked: String,
    /// `Running` mit aktuellem Heartbeat, ohne Projekt.
    running: String,
    /// `Paused`, Besitzer wartet (OUT-286), ohne Projekt.
    waiting: String,
    /// Im gesperrten Projekt „Gesperrt“.
    guarded: String,
}

fn create(env: &Env, seed: u64, name: &str, project: &str, meta: &[(&str, &str)]) -> String {
    let created = Timestamp::from_db("2026-12-01T12:00:00.000Z").unwrap();
    let id = SeededIds::new(seed).new_crawl_id(created);
    std::fs::create_dir_all(env.crawls_dir()).unwrap();
    let file = CrawlFile::create(
        &path_of(env, &id.to_string()),
        &CrawlInit {
            crawl_id: id,
            mode: CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: project.into(),
            name: name.into(),
            config: CrawlConfig::default(),
            created_at: created,
        },
        StorageProfile::Balanced,
    )
    .unwrap();
    file.set_meta("state", "Completed").unwrap();
    file.set_meta("started_at", &created.to_db()).unwrap();
    for (key, value) in meta {
        file.set_meta(key, value).unwrap();
    }
    id.to_string()
}

fn path_of(env: &Env, id: &str) -> PathBuf {
    env.crawls_dir().join(format!("{id}.ospider"))
}

fn manager(env: &Env) -> Manager {
    Manager::open(&env.crawls_dir()).unwrap()
}

fn owned(state: &'static str, heartbeat: &'static str) -> Vec<(&'static str, &'static str)> {
    vec![
        ("state", state),
        ("owner_kind", "cli"),
        ("owner_pid", FOREIGN_PID),
        ("control", "1"),
        ("heartbeat_at", heartbeat),
    ]
}

fn fixture() -> Fixture {
    let env = Env::new();
    std::fs::create_dir_all(env.crawls_dir()).unwrap();
    // Projekte zuerst: Namen, die schon an einem Crawl stehen, nimmt die Verwaltung selbst als Projekt auf.
    let mut m = manager(&env);
    m.create_project("p-voll", "Voll").unwrap();
    m.create_project("p-leer", "Leer").unwrap();
    m.create_project("p-gesperrt", "Gesperrt").unwrap();
    let a = create(&env, 1, "Erster", "Voll", &[]);
    let b = create(&env, 2, "Zweiter", "Voll", &[]);
    let locked = create(&env, 3, "Archiv", "", &[]);
    let running = create(&env, 4, "Läuft", "", &owned("Running", FUTURE));
    let waiting = create(&env, 5, "Wartet", "", &owned("Paused", FUTURE));
    let guarded = create(&env, 6, "Behütet", "Gesperrt", &[]);
    m.lock_project("p-gesperrt", true).unwrap();
    m.lock(&locked.parse::<CrawlId>().unwrap(), true, SystemClock.now())
        .unwrap();
    drop(m);
    Fixture {
        env,
        a,
        b,
        locked,
        running,
        waiting,
        guarded,
    }
}

/// Inhalt aller Crawl-Dateien; das Zusammenführen der WAL-Dateien ist mit dem Schließen oben abgeschlossen.
fn contents(env: &Env) -> BTreeMap<PathBuf, Vec<u8>> {
    env.crawl_files()
        .into_iter()
        .map(|p| (p.clone(), std::fs::read(&p).unwrap()))
        .collect()
}

/// stdout ist als Ganzes genau ein JSON-Objekt der Form aus OUT-287.
fn parsed(run: &Run) -> Value {
    let v: Value = serde_json::from_str(&run.stdout)
        .unwrap_or_else(|e| panic!("stdout ist kein reines JSON ({e}): {}", run.dump()));
    assert!(
        v["action"].as_str().is_some_and(|a| !a.is_empty()),
        "action fehlt: {v}"
    );
    assert_eq!(v["ok"], json!(run.code == 0), "{}", run.dump());
    for r in v["results"].as_array().expect("results") {
        assert!(r["id"].is_string() || r["project"].is_string(), "{r}");
        assert!(
            ["done", "refused", "failed"].contains(&r["result"].as_str().unwrap_or_default()),
            "{r}"
        );
    }
    v
}

fn result<'a>(v: &'a Value, target: &str) -> &'a Value {
    v["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == json!(target) || r["project"] == json!(target))
        .unwrap_or_else(|| panic!("{target} fehlt in {v}"))
}

/// Exit-Code 2, `reason` für `target`, keine Crawl-Datei verändert.
fn assert_refused(env: &Env, args: &[&str], target: &str, reason: &str) -> Value {
    let before = contents(env);
    let mut json_args = args.to_vec();
    json_args.push("--json");
    let run = env.run(&json_args);
    assert_eq!(run.code, 2, "{args:?}: {}", run.dump());
    let v = parsed(&run);
    let r = result(&v, target);
    assert_eq!(r["result"], "refused", "{args:?}: {v}");
    assert_eq!(r["reason"], reason, "{args:?}: {v}");
    assert!(
        v["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["result"] != "done"),
        "alles oder nichts: {v}"
    );
    assert!(contents(env) == before, "{args:?}: Crawl-Dateien verändert");
    v
}

fn assert_done(env: &Env, args: &[&str]) -> Value {
    let mut json_args = args.to_vec();
    json_args.push("--json");
    let run = env.run(&json_args);
    assert_eq!(run.code, 0, "{args:?}: {}", run.dump());
    let v = parsed(&run);
    for r in v["results"].as_array().unwrap() {
        assert_eq!(r["result"], "done", "{v}");
    }
    v
}

fn listed(env: &Env) -> BTreeMap<String, Value> {
    let run = env.run(&["--list-crawls", "--json"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    let v: Value = serde_json::from_str(&run.stdout).unwrap();
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| (r["id"].as_str().unwrap().to_owned(), r.clone()))
        .collect()
}

fn projects(env: &Env) -> Vec<String> {
    manager(env)
        .projects()
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect()
}

// spec: OUT-287
// spec: OUT-228
// acceptance: independent
#[test]
fn deleting_a_crawl_frees_exactly_its_file_and_touches_nothing_else() {
    let f = fixture();
    // Nachbarn im Crawl-Ordner und Dateien außerhalb.
    let neighbour = f.env.crawls_dir().join(format!("{}.txt", f.a));
    let copy = f.env.crawls_dir().join(format!("{}.ospider.bak", f.a));
    let outside = f.env.work.path().join(format!("{}.ospider", f.a));
    std::fs::write(&neighbour, "Notiz").unwrap();
    std::fs::copy(path_of(&f.env, &f.a), &copy).unwrap();
    std::fs::copy(path_of(&f.env, &f.a), &outside).unwrap();
    let mut expected = contents(&f.env);
    let size = expected.remove(&path_of(&f.env, &f.a)).unwrap().len();

    let v = assert_done(&f.env, &["--delete-crawl", &f.a, "--yes"]);
    assert_eq!(v["results"].as_array().unwrap().len(), 1);
    assert_eq!(result(&v, &f.a)["freed_bytes"], json!(size), "{v}");
    assert!(contents(&f.env) == expected, "andere Crawls verändert");
    for suffix in ["-wal", "-shm"] {
        assert!(!f
            .env
            .crawls_dir()
            .join(format!("{}.ospider{suffix}", f.a))
            .exists());
    }
    assert!(neighbour.exists() && copy.exists() && outside.exists());
    let listed = listed(&f.env);
    assert!(!listed.contains_key(&f.a));
    assert_eq!(listed.len(), 5);

    // Ohne `--json`: `deleted <id> <name> (<größe>)`, eine Zeile je Objekt; Meldungen auf stderr.
    let run = f.env.run(&["--delete-crawl", &f.b, "--yes"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 1, "{}", run.dump());
    assert!(
        lines[0].starts_with(&format!("deleted {} Zweiter (", f.b)) && lines[0].ends_with(')'),
        "{}",
        lines[0]
    );
    // Ein zweites Mal: unbekannt.
    assert_refused(
        &f.env,
        &["--delete-crawl", &f.b, "--yes"],
        &f.b,
        "not_found",
    );
}

// spec: OUT-287
// spec: OUT-228
// acceptance: independent
#[test]
fn locked_running_and_waiting_crawls_are_never_deleted() {
    let f = fixture();
    for (id, reason) in [
        (&f.locked, "locked"),
        (&f.running, "running"),
        (&f.waiting, "owner_waiting"),
    ] {
        assert_refused(&f.env, &["--delete-crawl", id, "--yes"], id, reason);
        // Ohne --json: `refused <id>: <grund>` auf stdout.
        let run = f.env.run(&["--delete-crawl", id, "--yes"]);
        assert_eq!(run.code, 2, "{}", run.dump());
        assert!(
            run.stdout
                .lines()
                .any(|l| l.starts_with(&format!("refused {id}: "))),
            "{}",
            run.dump()
        );
    }
    // Schutz über das Projekt; welcher der beiden Schlüssel gilt, lässt die Spec offen.
    let run = f
        .env
        .run(&["--delete-crawl", &f.guarded, "--yes", "--json"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    let v = parsed(&run);
    let reason = result(&v, &f.guarded)["reason"].as_str().unwrap();
    assert!(["locked", "project_locked"].contains(&reason), "{v}");
    assert!(path_of(&f.env, &f.guarded).exists());

    // Ohne aktuellen Heartbeat läuft nichts mehr und wartet niemand: löschbar.
    let crashed = create(&f.env, 7, "Abgestürzt", "", &owned("Running", LONG_AGO));
    let orphaned = create(&f.env, 8, "Verwaist", "", &owned("Paused", LONG_AGO));
    assert_done(
        &f.env,
        &["--delete-crawl", &format!("{crashed},{orphaned}"), "--yes"],
    );
    assert!(!path_of(&f.env, &crashed).exists() && !path_of(&f.env, &orphaned).exists());
}

/// Alles oder nichts: Eine ungültige Kennung in der Liste, egal an welcher Stelle, verhindert jede Änderung.
// spec: OUT-287
// acceptance: independent
#[test]
fn one_refused_id_in_a_list_keeps_every_crawl() {
    let f = fixture();
    let unknown = SeededIds::new(99)
        .new_crawl_id(Timestamp::from_db(FUTURE).unwrap())
        .to_string();
    for (bad, reason) in [
        (&f.locked, "locked"),
        (&f.running, "running"),
        (&f.waiting, "owner_waiting"),
        (&unknown, "not_found"),
    ] {
        for list in [
            format!("{},{bad}", f.a),
            format!("{bad},{}", f.a),
            format!("{},{bad},{}", f.a, f.b),
        ] {
            assert_refused(&f.env, &["--delete-crawl", &list, "--yes"], bad, reason);
        }
    }
    for (bad, reason) in [
        (&f.running, "running"),
        (&f.waiting, "owner_waiting"),
        (&unknown, "not_found"),
    ] {
        assert_refused(
            &f.env,
            &[
                "--move-crawl",
                &format!("{},{bad}", f.a),
                "--to-project",
                "Leer",
            ],
            bad,
            reason,
        );
        assert_eq!(listed(&f.env)[&f.a]["project"], "Voll");
    }
    // Mehrere abgelehnte werden alle genannt.
    let v = assert_refused(
        &f.env,
        &[
            "--delete-crawl",
            &format!("{},{},{unknown}", f.locked, f.a),
            "--yes",
        ],
        &f.locked,
        "locked",
    );
    assert_eq!(result(&v, &unknown)["reason"], "not_found");
    // Gültige Liste: beide weg.
    let v = assert_done(
        &f.env,
        &["--delete-crawl", &format!("{},{}", f.a, f.b), "--yes"],
    );
    assert_eq!(v["results"].as_array().unwrap().len(), 2);
    assert!(!path_of(&f.env, &f.a).exists() && !path_of(&f.env, &f.b).exists());
}

/// Ohne `--yes` und ohne Terminal wird nie gelöscht, auch nicht mit einer Zusage über eine Pipe.
// spec: OUT-287
// acceptance: independent
#[test]
fn without_yes_and_without_a_terminal_nothing_is_deleted() {
    let f = fixture();
    let v = assert_refused(
        &f.env,
        &["--delete-crawl", &f.a],
        &f.a,
        "confirmation_required",
    );
    assert_eq!(v["ok"], false);
    let before = contents(&f.env);
    let run = f
        .env
        .run(&["--delete-project", "Voll", "--with-crawls", "--json"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    let v = parsed(&run);
    assert!(
        v["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["reason"] == "confirmation_required"),
        "{v}"
    );
    assert!(contents(&f.env) == before);
    assert!(projects(&f.env).contains(&"Voll".to_owned()));

    for args in [
        vec!["--delete-crawl", f.a.as_str()],
        vec!["--delete-project", "Voll", "--with-crawls"],
    ] {
        let mut child = f
            .env
            .command()
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // Der Prozess darf stdin ungelesen schließen; ein Schreibfehler ist dann in Ordnung.
        let _ = child
            .stdin
            .take()
            .unwrap()
            .write_all("j\nja\ny\nyes\n".as_bytes());
        let run = Run::from_output(child.wait_with_output().unwrap());
        assert_eq!(run.code, 2, "{args:?}: {}", run.dump());
        assert!(contents(&f.env) == before, "{args:?}");
    }
}

// spec: OUT-287
// spec: OUT-228
// acceptance: independent
#[test]
fn renaming_and_moving_keep_the_id_and_any_name_survives_the_json_output() {
    let f = fixture();
    for name in [
        "Ümläute & Zeichen",
        r#"mit "Anführung" und 'Apostroph'"#,
        r"C:\pfad\zu/etwas",
        "Komma, Strichpunkt; <b>Tag</b> 100 %",
        "日本語 🕷",
        "$HOME `id` *",
    ] {
        assert_done(&f.env, &["--rename-crawl", &f.a, name]);
        let rows = listed(&f.env);
        assert_eq!(rows[&f.a]["name"], name);
        assert_eq!(rows[&f.a]["project"], "Voll");
        assert!(path_of(&f.env, &f.a).exists());
    }
    // Projekte mit Sonderzeichen, darunter ein Komma: `--to-project` ist ein Name, keine Liste.
    for name in [
        r#"Kunde "Ä", Nord / Süd"#,
        "../außerhalb",
        "日本語 🕷",
        "100 % <b>",
    ] {
        let v = assert_done(&f.env, &["--create-project", name]);
        assert_eq!(result(&v, name)["project"], name);
        assert_done(
            &f.env,
            &[
                "--move-crawl",
                &format!("{},{}", f.a, f.b),
                "--to-project",
                name,
            ],
        );
        let rows = listed(&f.env);
        assert_eq!(rows[&f.a]["project"], name);
        assert_eq!(rows[&f.b]["project"], name);
        assert_eq!(rows.len(), 6);
    }
    assert!(!f.env.home.path().join("außerhalb").exists());
    // Leerer Name entfernt die Zuordnung.
    assert_done(&f.env, &["--move-crawl", &f.a, "--to-project", ""]);
    assert_eq!(listed(&f.env)[&f.a]["project"], "");
    // Das Zielprojekt muss existieren und wird nicht nebenbei angelegt.
    let before = contents(&f.env);
    let run = f.env.run(&[
        "--move-crawl",
        &f.a,
        "--to-project",
        "Gibt es nicht",
        "--json",
    ]);
    assert_eq!(run.code, 2, "{}", run.dump());
    let v = parsed(&run);
    assert_eq!(v["results"][0]["reason"], "project_not_found", "{v}");
    assert!(contents(&f.env) == before);
    assert!(!projects(&f.env).contains(&"Gibt es nicht".to_owned()));
}

// spec: OUT-287
// acceptance: independent
#[test]
fn running_and_waiting_crawls_can_be_renamed_but_not_moved_and_locked_ones_not_renamed() {
    let f = fixture();
    for (id, reason) in [(&f.running, "running"), (&f.waiting, "owner_waiting")] {
        assert_refused(
            &f.env,
            &["--move-crawl", id, "--to-project", "Leer"],
            id,
            reason,
        );
        assert_done(&f.env, &["--rename-crawl", id, "Neuer Name"]);
        assert_eq!(listed(&f.env)[id]["name"], "Neuer Name");
        // Umbenennen betrifft nur die Metadaten: Zustand und Besitzer bleiben.
        let file = CrawlFile::open(&path_of(&f.env, id), OpenMode::ReadOnly).unwrap();
        assert_eq!(
            file.get_meta("owner_pid").unwrap().as_deref(),
            Some(FOREIGN_PID)
        );
        assert_eq!(
            file.get_meta("heartbeat_at").unwrap().as_deref(),
            Some(FUTURE)
        );
    }
    assert_refused(
        &f.env,
        &["--rename-crawl", &f.locked, "Neu"],
        &f.locked,
        "locked",
    );
    let unknown = "0199f000-0000-7000-8000-0000000c0287";
    assert_refused(
        &f.env,
        &["--rename-crawl", unknown, "Neu"],
        unknown,
        "not_found",
    );
}

// spec: OUT-287
// acceptance: independent
#[test]
fn project_names_are_unique_without_regard_to_case() {
    let f = fixture();
    assert_done(&f.env, &["--create-project", "kunde"]);
    assert_refused(
        &f.env,
        &["--create-project", "Kunde"],
        "Kunde",
        "name_exists",
    );
    assert_done(&f.env, &["--create-project", "Küche Süd"]);
    assert_refused(
        &f.env,
        &["--create-project", "KÜCHE SÜD"],
        "KÜCHE SÜD",
        "name_exists",
    );
    let before = projects(&f.env);
    let run = f.env.run(&["--rename-project", "Leer", "KUNDE", "--json"]);
    assert_eq!(run.code, 2, "{}", run.dump());
    assert_eq!(parsed(&run)["results"][0]["reason"], "name_exists");
    assert_eq!(projects(&f.env), before);

    // Ein Projekt, das nur über die Angabe eines Crawls entstanden ist, zählt mit.
    create(&f.env, 9, "Allein", "Nur am Crawl", &[]);
    assert_refused(
        &f.env,
        &["--create-project", "nur am crawl"],
        "nur am crawl",
        "name_exists",
    );

    // Umbenennen nimmt die Crawls mit; der alte Name ist frei.
    assert_done(&f.env, &["--rename-project", "Voll", "Übervoll"]);
    let rows = listed(&f.env);
    assert_eq!(rows[&f.a]["project"], "Übervoll");
    assert_eq!(rows[&f.b]["project"], "Übervoll");
    let names = projects(&f.env);
    assert!(names.contains(&"Übervoll".to_owned()) && !names.contains(&"Voll".to_owned()));
    assert_done(&f.env, &["--create-project", "voll"]);

    for (old, reason) in [
        ("Gesperrt", "project_locked"),
        ("Fehlt", "project_not_found"),
    ] {
        assert_refused(&f.env, &["--rename-project", old, "Anders"], old, reason);
    }
    let run = f.env.run(&["--create-project", ""]);
    assert_eq!(run.code, 2, "leerer Name: {}", run.dump());
}

// spec: OUT-287
// acceptance: independent
#[test]
fn projects_with_crawls_are_only_deleted_on_request_and_never_with_a_protected_crawl() {
    let f = fixture();
    // Leer: gelingt ohne `--yes`, kein Crawl betroffen.
    let before = contents(&f.env);
    let v = assert_done(&f.env, &["--delete-project", "Leer"]);
    assert_eq!(result(&v, "Leer")["result"], "done");
    assert!(contents(&f.env) == before);
    assert!(!projects(&f.env).contains(&"Leer".to_owned()));

    assert_refused(
        &f.env,
        &["--delete-project", "Voll"],
        "Voll",
        "project_not_empty",
    );
    // `--yes` allein ersetzt `--with-crawls` nicht.
    assert_refused(
        &f.env,
        &["--delete-project", "Voll", "--yes"],
        "Voll",
        "project_not_empty",
    );
    assert_refused(
        &f.env,
        &["--delete-project", "Gesperrt", "--with-crawls", "--yes"],
        "Gesperrt",
        "project_locked",
    );
    assert_refused(
        &f.env,
        &["--delete-project", "Fehlt", "--with-crawls", "--yes"],
        "Fehlt",
        "project_not_found",
    );

    // Ein geschützter Crawl im Projekt verhindert das Ganze.
    for (seed, name, meta, reason) in [
        (20, "Mit laufendem", owned("Running", FUTURE), "running"),
        (
            22,
            "Mit wartendem",
            owned("Paused", FUTURE),
            "owner_waiting",
        ),
        (24, "Mit gesperrtem", vec![("locked", "1")], "locked"),
    ] {
        create(&f.env, seed, "gewöhnlich", name, &[]);
        let blocked = create(&f.env, seed + 1, "geschützt", name, &meta);
        let before = contents(&f.env);
        let run = f
            .env
            .run(&["--delete-project", name, "--with-crawls", "--yes", "--json"]);
        assert_eq!(run.code, 2, "{name}: {}", run.dump());
        let v = parsed(&run);
        assert!(
            v["results"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["reason"] == reason),
            "{name} ({blocked}): {v}"
        );
        assert!(contents(&f.env) == before, "{name}");
        assert!(projects(&f.env).contains(&name.to_owned()));
    }

    let mut expected = contents(&f.env);
    expected.remove(&path_of(&f.env, &f.a));
    expected.remove(&path_of(&f.env, &f.b));
    let v = assert_done(
        &f.env,
        &["--delete-project", "Voll", "--with-crawls", "--yes"],
    );
    assert_eq!(result(&v, "Voll")["result"], "done", "{v}");
    assert!(contents(&f.env) == expected, "nur die Crawls des Projekts");
    assert!(!projects(&f.env).contains(&"Voll".to_owned()));
}

/// `--list-projects`: Name, Anzahl Crawls, Größe, gesperrt. Die JSON-Feldnamen legt die Spec nicht fest; geprüft werden
/// deshalb die Werte je Projekt.
// spec: OUT-287
// acceptance: independent
#[test]
fn projects_are_listed_with_count_size_and_lock() {
    fn row(v: &Value, name: &str) -> Option<Vec<Value>> {
        match v {
            Value::Object(map) => {
                if map.values().any(|x| x == name) {
                    return Some(map.values().cloned().collect());
                }
                map.values().find_map(|x| row(x, name))
            }
            Value::Array(list) => list.iter().find_map(|x| row(x, name)),
            _ => None,
        }
    }
    let f = fixture();
    let before = contents(&f.env);
    let size = |ids: &[&String]| -> u64 {
        ids.iter()
            .map(|id| std::fs::metadata(path_of(&f.env, id)).unwrap().len())
            .sum()
    };
    let run = f.env.run(&["--list-projects", "--json"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    let v: Value = serde_json::from_str(&run.stdout).unwrap();
    for (name, count, bytes, locked) in [
        ("Voll", 2, size(&[&f.a, &f.b]), false),
        ("Leer", 0, 0, false),
        ("Gesperrt", 1, size(&[&f.guarded]), true),
    ] {
        let values = row(&v, name).unwrap_or_else(|| panic!("{name} fehlt: {v}"));
        for want in [json!(count), json!(bytes), json!(locked)] {
            assert!(values.contains(&want), "{name}: {want} fehlt in {values:?}");
        }
    }
    let run = f.env.run(&["--list-projects"]);
    assert_eq!(run.code, 0, "{}", run.dump());
    for name in ["Voll", "Leer", "Gesperrt"] {
        assert!(run.stdout.contains(name), "{}", run.dump());
    }
    assert!(contents(&f.env) == before);
}

/// Die Verwaltungsbefehle schließen einander und die Crawl-Optionen aus: Exit-Code 2, nichts gelöscht, nichts abgerufen.
// spec: OUT-287
// spec: OUT-203
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn management_options_exclude_each_other_and_all_crawl_options() {
    let site = site("out-basic-site").await;
    let url = site.url("/");
    let f = fixture();
    let list = f.env.work.path().join("liste.txt");
    std::fs::write(&list, &url).unwrap();
    let list = list.to_string_lossy().into_owned();
    let commands: Vec<Vec<&str>> = vec![
        vec!["--delete-crawl", &f.a, "--yes"],
        vec!["--rename-crawl", &f.a, "Neu"],
        vec!["--move-crawl", &f.a, "--to-project", "Leer"],
        vec!["--create-project", "Neu"],
        vec!["--rename-project", "Leer", "Neu"],
        vec!["--delete-project", "Voll", "--with-crawls", "--yes"],
        vec!["--list-projects"],
    ];
    let crawl_options: Vec<Vec<&str>> = vec![
        vec!["--crawl", &url],
        vec!["--crawl-list", &list],
        vec!["--load-crawl", &f.b],
        vec!["--run-task", "nightly"],
    ];
    let before = contents(&f.env);
    let names = projects(&f.env);
    let mut combinations: Vec<Vec<&str>> = Vec::new();
    for (i, command) in commands.iter().enumerate() {
        for other in &crawl_options {
            combinations.push([command.clone(), other.clone()].concat());
            combinations.push([other.clone(), command.clone()].concat());
        }
        for other in &commands[i + 1..] {
            combinations.push([command.clone(), other.clone()].concat());
        }
    }
    combinations.push(vec!["--move-crawl", &f.a]);
    for args in combinations {
        let run = f.env.run(&args);
        assert_eq!(run.code, 2, "{args:?}: {}", run.dump());
    }
    assert!(contents(&f.env) == before, "Crawl-Dateien verändert");
    assert_eq!(projects(&f.env), names);
    assert_eq!(site.total_requests(), 0);
}

/// Kennungen sind keine Pfade: Nichts außerhalb des Crawl-Ordners wird gelöscht.
// spec: OUT-287
// acceptance: independent
#[test]
fn ids_are_never_treated_as_paths_or_patterns() {
    let f = fixture();
    let outside = f.env.home.path().join("wichtig.ospider");
    std::fs::copy(path_of(&f.env, &f.a), &outside).unwrap();
    let absolute = outside.to_string_lossy().into_owned();
    let inside = path_of(&f.env, &f.a).to_string_lossy().into_owned();
    let before = contents(&f.env);
    for bad in [
        "../wichtig",
        "../wichtig.ospider",
        absolute.as_str(),
        inside.as_str(),
        "*",
        ".",
        "",
        "Erster",
        &f.a[..8],
    ] {
        let run = f.env.run(&["--delete-crawl", bad, "--yes"]);
        assert_eq!(run.code, 2, "{bad:?}: {}", run.dump());
        assert!(outside.exists(), "{bad:?}");
        assert!(contents(&f.env) == before, "{bad:?}");
    }
}

/// Eine Verknüpfung im Crawl-Ordner darf das Original außerhalb nicht mitreißen.
// spec: OUT-287
// acceptance: independent
#[cfg(unix)]
#[test]
fn deleting_a_linked_crawl_never_removes_the_original_outside_the_folder() {
    let f = fixture();
    let outside = f.env.home.path().join("original.ospider");
    std::fs::rename(path_of(&f.env, &f.a), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, path_of(&f.env, &f.a)).unwrap();
    let original = std::fs::read(&outside).unwrap();
    let run = f.env.run(&["--delete-crawl", &f.a, "--yes"]);
    assert!([0, 2, 3].contains(&run.code), "{}", run.dump());
    assert_eq!(std::fs::read(&outside).unwrap(), original);
}

#[cfg(unix)]
fn set_mode(dir: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// Als root wirken die Rechte eines Ordners nicht; dann ist der Fall nicht herstellbar.
#[cfg(unix)]
fn permissions_apply(dir: &Path) -> bool {
    let probe = dir.join("probe");
    let writable = std::fs::write(&probe, "").is_ok();
    let _ = std::fs::remove_file(probe);
    !writable
}

// spec: OUT-287
// spec: OUT-204
// acceptance: independent
#[cfg(unix)]
#[test]
fn a_read_only_crawl_folder_is_an_io_error_with_exit_code_3() {
    let f = fixture();
    let before = contents(&f.env);
    set_mode(&f.env.crawls_dir(), 0o555);
    let applies = permissions_apply(&f.env.crawls_dir());
    let run = f.env.run(&["--delete-crawl", &f.a, "--yes", "--json"]);
    set_mode(&f.env.crawls_dir(), 0o755);
    if !applies {
        eprintln!("übersprungen: Ordnerrechte gelten für diesen Benutzer nicht");
        return;
    }
    assert_eq!(run.code, 3, "{}", run.dump());
    let v = parsed(&run);
    assert_eq!(result(&v, &f.a)["result"], "failed", "{v}");
    assert_eq!(result(&v, &f.a)["reason"], "io_error", "{v}");
    assert!(contents(&f.env) == before);
}

/// Teilausführung: Der erste Crawl ist gelöscht, der zweite liegt in einem schreibgeschützten Ordner. Erledigtes bleibt
/// bestehen, die Ausgabe nennt beides.
// spec: OUT-287
// spec: OUT-204
// acceptance: independent
#[cfg(unix)]
#[test]
fn a_file_system_error_after_the_first_crawl_reports_both_outcomes() {
    let f = fixture();
    let other = tempfile::tempdir().unwrap();
    let id: CrawlId = f.b.parse().unwrap();
    manager(&f.env)
        .move_file(&id, other.path(), SystemClock.now(), &|_, _| true)
        .unwrap();
    let moved = other.path().join(format!("{}.ospider", f.b));
    assert!(moved.exists());
    set_mode(other.path(), 0o555);
    let applies = permissions_apply(other.path());
    let run = f.env.run(&[
        "--delete-crawl",
        &format!("{},{}", f.a, f.b),
        "--yes",
        "--json",
    ]);
    set_mode(other.path(), 0o755);
    if !applies {
        eprintln!("übersprungen: Ordnerrechte gelten für diesen Benutzer nicht");
        return;
    }
    assert_eq!(run.code, 3, "{}", run.dump());
    let v = parsed(&run);
    assert_eq!(result(&v, &f.a)["result"], "done", "{v}");
    assert_eq!(result(&v, &f.b)["result"], "failed", "{v}");
    assert_eq!(result(&v, &f.b)["reason"], "io_error", "{v}");
    assert!(!path_of(&f.env, &f.a).exists());
    assert!(moved.exists());
}

fn saved_comparisons(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(saved_comparisons(&path));
        } else if path.extension().is_some_and(|e| e == "oscompare") {
            found.push(path);
        }
    }
    found
}

/// Metadaten der Vergleichsdatei; gelesen über die Verbindung der vorhandenen Crawl-Datei `crawl`.
fn comparison_metadata(env: &Env, crawl: &str, saved: &Path) -> BTreeMap<String, String> {
    let file = CrawlFile::open(&path_of(env, crawl), OpenMode::ReadWrite).unwrap();
    file.conn()
        .execute("ATTACH DATABASE ?1 AS vergleich", [saved.to_string_lossy()])
        .unwrap();
    let mut stmt = file
        .conn()
        .prepare("SELECT key, value FROM vergleich.metadata")
        .unwrap();
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Zwei echte Crawls eines Projekts mit gespeichertem Auto-Vergleich (OUT-150, OUT-152).
async fn compared(site: &os_testsite::TestSite) -> (Env, String, String) {
    let env = Env::new();
    let mut ids = Vec::new();
    for name in ["Vorher", "Nachher"] {
        let mut args: Vec<String> = [
            "--crawl",
            &site.url("/"),
            "--project-name",
            "Shop",
            "--set",
            "threads=1",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        if name == "Nachher" {
            args.push("--compare-with-previous".into());
        }
        let run = env.run_async(args).await;
        assert_eq!(run.code, 0, "{}", run.dump());
        let id = listed(&env)
            .into_keys()
            .find(|id| !ids.contains(id))
            .unwrap();
        assert_done(&env, &["--rename-crawl", &id, name]);
        ids.push(id);
    }
    let current = ids.pop().unwrap();
    (env, ids.pop().unwrap(), current)
}

// spec: OUT-287
// spec: OUT-150
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleting_a_compared_crawl_names_the_comparison_and_marks_it_unavailable() {
    let site = site("out-basic-site").await;
    for as_json in [true, false] {
        let (env, previous, current) = compared(&site).await;
        let saved = saved_comparisons(env.home.path());
        assert_eq!(saved.len(), 1, "Voraussetzung: ein gespeicherter Vergleich");
        let name = comparison_metadata(&env, &current, &saved[0])
            .remove("name")
            .unwrap();
        if as_json {
            let v = assert_done(&env, &["--delete-crawl", &previous, "--yes"]);
            let comparisons = &result(&v, &previous)["comparisons"];
            assert!(
                comparisons
                    .as_array()
                    .is_some_and(|c| c.len() == 1 && c[0].to_string().contains(&name)),
                "{name} fehlt: {v}"
            );
        } else {
            // Der andere Crawl des Paars, als Text.
            let run = env.run(&["--delete-crawl", &current, "--yes"]);
            assert_eq!(run.code, 0, "{}", run.dump());
            assert!(run.stdout.contains(&name), "{name} fehlt: {}", run.dump());
        }
        // Der Vergleich bleibt als „nicht verfügbar“ erhalten.
        let rest = if as_json { &current } else { &previous };
        let marks = comparison_metadata(&env, rest, &saved[0]);
        assert!(
            marks
                .values()
                .any(|v| v.eq_ignore_ascii_case("unavailable")),
            "nicht als nicht verfügbar markiert"
        );
        assert_eq!(listed(&env).len(), 1);
    }
}

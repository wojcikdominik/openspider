//! Unabhängige Abnahme EV-06: Der evnxt-Schlüssel steht weder im Log noch im Absturzbericht noch in der Prozessliste, wenn die
//! App mit verbundenem Konto hart endet (12-evnxt.md CLOUD-001; 06 OUT-246). Eigenes Binary: Log und Sitzungsmarke gelten je
//! Prozess; die App läuft in einem Kindprozess.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod acceptance_ev06_support;

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Arc;

use acceptance_ev06_support::*;
use os_app::evnxt::TestService;
use os_app::{App, AppConfig};
use os_fetch::MemorySecretStore;
use os_testsite::mocks::evnxt::*;
use serde_json::{json, Value};

const MODE: &str = "OPENSPIDER_EV06_CHILD";
const HOME: &str = "OPENSPIDER_EV06_HOME";
const BASE: &str = "OPENSPIDER_EV06_BASE";

/// Einstieg des Kindprozesses; ohne die Umgebungsvariable ein leerer Test.
#[test]
fn child_entry() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    let home = std::env::var(HOME).unwrap();
    os_app::crash::enable_session_tracking();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = App::new(
            AppConfig::new(&home)
                .with_secrets(Arc::new(MemorySecretStore::new()))
                .with_evnxt_test_service(TestService {
                    base: std::env::var(BASE).unwrap(),
                    environment: None,
                }),
        )
        .unwrap();
        if mode == "run" {
            // Der Mock gibt den Schlüssel im ersten Versuch in seiner Fehlermeldung zurück.
            for _ in 0..2 {
                let _ = app
                    .dispatch(ctx(), "evnxt.connect", json!({ "key": KEY_GOOD }))
                    .await;
                println!("CONNECTED");
                let mut line = String::new();
                std::io::stdin().read_line(&mut line).unwrap();
            }
            println!("READY");
            std::thread::sleep(std::time::Duration::from_secs(120));
        } else {
            let overview = app
                .dispatch(ctx(), "crash.overview", Value::Null)
                .await
                .unwrap();
            println!("OVERVIEW {overview}");
            os_app::crash::on_orderly_exit();
        }
    });
}

fn child(mode: &str, home: &std::path::Path, base: &str) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "child_entry", "--nocapture", "--test-threads=1"])
        .env(MODE, mode)
        .env(HOME, home)
        .env(BASE, base)
        .env("OPENSPIDER_SECRET_STORE", "memory")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}

// spec: CLOUD-001
// acceptance: independent
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_crash_with_a_connected_account_reveals_no_key() {
    use std::io::Write;
    let (service, home) = (Service::start().await, Home::new());
    let base = service.server.base_url("evnxt");
    service.mock.set_scenario(Scenario::EchoKey);
    let mock = service.mock.clone();
    let path = home.path().to_path_buf();
    let printed = tokio::task::spawn_blocking(move || {
        let mut c = child("run", &path, &base).spawn().unwrap();
        let mut stdin = c.stdin.take().unwrap();
        let mut out = String::new();
        let mut lines = BufReader::new(c.stdout.take().unwrap()).lines();
        let mut wait = |mark: &str| {
            for line in lines.by_ref() {
                let line = line.unwrap();
                out.push_str(&line);
                out.push('\n');
                if line.contains(mark) {
                    return;
                }
            }
            panic!("{mark} fehlt: {out}");
        };
        wait("CONNECTED");
        mock.set_scenario(Scenario::Ok);
        writeln!(stdin).unwrap();
        wait("CONNECTED");
        writeln!(stdin).unwrap();
        wait("READY");
        c.kill().unwrap();
        let rest = c.wait_with_output().unwrap();
        out + &String::from_utf8_lossy(&rest.stderr)
    })
    .await
    .unwrap();
    assert_eq!(service.count(Endpoint::Account), 2, "beide Versuche");
    assert!(!printed.contains(KEY_GOOD), "Ausgabe des Prozesses");

    let after = child("start", home.path(), &service.server.base_url("evnxt"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&after.stdout).into_owned();
    let overview = text
        .lines()
        .find_map(|l| l.split_once("OVERVIEW ").map(|(_, j)| j))
        .unwrap_or_else(|| panic!("kein Überblick: {text}"));
    assert!(
        overview.contains("unclean") || overview.contains("\"id\""),
        "Voraussetzung: ein Absturzbericht: {overview}"
    );
    assert!(!overview.contains(KEY_GOOD));
    assert_eq!(containing(home.path(), KEY_GOOD), Vec::<String>::new());
}

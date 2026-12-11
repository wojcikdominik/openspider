// acceptance: independent
//! Unabhängiger Abnahmetest zum Nachtrag 11.12.2026 von 05 UI-145 „Zählung ohne Link-Index“, Festlegung zum Log:
//! „Scheitert eine Zählung, schreibt er [der Kern] den Fehler als Warnung ins Log.“ Geprüft von außen über
//! `sidebar.overview` (gemeinsame Zählung, UI-018) mit einem Log-Mitschnitt (`tracing`), ohne Eingriff in den
//! Produktcode.
//!
//! Nicht geprüft (Grund im Bericht): „Eine Zählung über 10 s (injizierte Dauer) erzeugt genau einen Log-Eintrag mit Dauer
//! und URL-Zahl“ – Uhr und Zählfunktion der gemeinsamen Zählung lassen sich nur crate-intern ersetzen
//! (`pub(crate)`), und eine echte Wartezeit von über 10 s verbietet der Auftrag.
//!
//! Fixture: `apps/desktop/src/ipc/__fixtures__/k06/fx-ui-basic/scenario.sql` (unverändert benutzt).
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use os_app::{App, AppConfig, CallCtx, CmdResult};
use os_model::{CrawlConfig, CrawlMode, SeededIds, Timestamp};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};
use serde_json::json;

fn fixture() -> (tempfile::TempDir, App, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ui145-log.ospider");
    let file = CrawlFile::create(
        &path,
        &CrawlInit {
            crawl_id: "00000000-0000-0000-0000-000000001211".parse().unwrap(),
            mode: CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: "ui145".into(),
            name: "ui145".into(),
            config: CrawlConfig::default(),
            created_at: Timestamp::UNIX_EPOCH,
        },
        StorageProfile::Balanced,
    )
    .unwrap();
    file.conn()
        .execute_batch(include_str!(
            "../../../apps/desktop/src/ipc/__fixtures__/k06/fx-ui-basic/scenario.sql"
        ))
        .unwrap();
    file.set_meta("state", "Completed").unwrap();
    drop(file);
    let app =
        App::new(AppConfig::new(dir.path()).with_ids(Arc::new(SeededIds::new(1211)))).unwrap();
    (dir, app, path)
}

async fn call(app: &App, name: &str, args: serde_json::Value) -> CmdResult {
    app.dispatch(CallCtx::for_window("main"), name, args).await
}

/// Macht jede weitere Zählung unmöglich (Tabelle `links` fehlt) und erzeugt einen neuen Datenstand.
fn zaehlung_unmoeglich_machen(path: &Path) {
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    let seq = os_store::queries::change_seq(file.conn()).unwrap() + 1;
    file.conn().execute_batch("DROP TABLE links").unwrap();
    file.set_meta("change_seq", &seq.to_string()).unwrap();
}

// spec: UI-145
// spec: UI-018
#[tokio::test(flavor = "current_thread")]
async fn gescheiterte_zaehlung_schreibt_den_fehler_als_warnung_ins_log() {
    let (_dir, app, path) = fixture();
    let log = LogCapture::default();
    let _guard = tracing::subscriber::set_default(log.subscriber());

    call(&app, "crawl.open", json!({"kind": "path", "path": path}))
        .await
        .expect("crawl.open");
    call(&app, "sidebar.overview", json!({}))
        .await
        .expect("Übersicht vor dem Eingriff");
    let vorher = log.warnings().len();

    zaehlung_unmoeglich_machen(&path);
    let fehler = call(&app, "sidebar.overview", json!({}))
        .await
        .expect_err("die Zählung ohne Tabelle `links` muss scheitern");

    let neu: Vec<String> = log.warnings().into_iter().skip(vorher).collect();
    let passend: Vec<&String> = neu
        .iter()
        .filter(|l| {
            l.contains(&fehler.message_key)
                && fehler.detail.as_deref().is_none_or(|d| l.contains(d))
        })
        .collect();
    assert!(
        !passend.is_empty(),
        "kein Warnungseintrag mit dem Fehler der gescheiterten Zählung ({fehler:?});\nneue Warnungen: {neu:#?}\n\nLog:\n{}",
        log.text()
    );
}

// --- Log-Mitschnitt --------------------------------------------------------------------------------------------

#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<u8>>>);
struct LogWriter(Arc<Mutex<Vec<u8>>>);
impl std::io::Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl LogCapture {
    fn subscriber(&self) -> impl tracing::Subscriber + Send + Sync {
        let buf = self.0.clone();
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || LogWriter(buf.clone()))
            .finish()
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
    fn warnings(&self) -> Vec<String> {
        self.text()
            .lines()
            .filter(|l| l.contains("WARN"))
            .map(str::to_string)
            .collect()
    }
}

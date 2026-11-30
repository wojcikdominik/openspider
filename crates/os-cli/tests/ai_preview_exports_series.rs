//! M4-F02b (Klärung K4-89): Zeitreihe einer geplanten Aufgabe (OUT-210 … OUT-212) und Schalter „KI (Vorschau)“ der
//! App-Einstellungen (05 UI-004, Nachtrag 29.11.2026). Der Lauf liest den Schalter aus dem Datenordner
//! (`OPENSPIDER_HOME`); dieses Testziel enthält deshalb genau einen Test, der die Umgebungsvariable setzt.
//!
//! Fixture: `out-basic-site` (lokale Testsite), gecrawlt über das Binary mit Schalter aus; danach trägt die
//! Crawl-Datei die Marke `Invalid llms.txt` einer llms.txt-Prüfung.
#[path = "ai_preview_exports_support.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::Mutex;

use os_cli::run_task::{append_series, SeriesSink};
use os_export::timeseries::CellValue;
use os_sched::tasks::{
    CrawlSpec, CustomSummary, Execution, Notify, Output, Schedule, Source, Task,
};
use support::common::Env;
use support::{crawl, mark_invalid_llms, site};

/// Kopfzeile und Zeilen einer Tabelle.
type Table = (Vec<String>, Vec<Vec<CellValue>>);

#[derive(Default)]
struct Memory {
    rows: Mutex<BTreeMap<String, Table>>,
}

impl SeriesSink for Memory {
    fn header(&self, table: &str) -> Result<Vec<String>, String> {
        Ok(self
            .rows
            .lock()
            .unwrap()
            .get(table)
            .map(|t| t.0.clone())
            .unwrap_or_default())
    }
    fn append(&self, table: &str, header: &[String], row: &[CellValue]) -> Result<(), String> {
        let mut rows = self.rows.lock().unwrap();
        let t = rows.entry(table.to_string()).or_default();
        t.0 = header.to_vec();
        t.1.push(row.to_vec());
        Ok(())
    }
}

fn task(name: &str) -> Task {
    Task {
        id: name.to_lowercase(),
        name: name.into(),
        project: "Shop".into(),
        description: String::new(),
        enabled: true,
        schedule: Schedule::Daily {
            time: "03:00".into(),
            from: None,
        },
        crawl: CrawlSpec {
            source: Source::Spider {
                url: "http://site.test/".into(),
            },
            config: None,
            auth_profile: None,
            overrides: Default::default(),
        },
        execution: Execution::default(),
        apis: Vec::new(),
        output: Output::default(),
        exports: Vec::new(),
        export_options: None,
        preset: None,
        custom_summary: None,
        notify: Notify::default(),
    }
}

const AI_METRIC: &str = "AI Search:Invalid llms.txt";

/// Wert einer Spalte in der letzten Zeile.
fn last(sink: &Memory, column: &str) -> CellValue {
    let rows = sink.rows.lock().unwrap();
    let (header, data) = rows.values().next().expect("Tabelle");
    let i = header.iter().position(|h| h == column).expect("Spalte");
    data.last().unwrap()[i].clone()
}

// spec: UI-004 [M4]
// spec: OUT-212 [P2]
// spec: OUT-203
// Nachtrag 29.11.2026 (K4-89): Geplante Aufgabe, Zeitreihe. Schalter aus → die Kennzahl eines KI-Tabs wird nicht
// gemessen: leere Zelle und der Hinweis `metric '<Name>' is no longer populated` (OUT-212, wie eine nicht mehr
// befüllte Metrik), kein Abbruch; Schalter an → der Wert aus der Crawl-Datei (1).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_time_series_measures_no_ai_metric_while_the_switch_is_off() {
    let site = site("out-basic-site").await;
    let env = Env::new();
    let path = crawl(&env, &site, &[]).await;
    mark_invalid_llms(&path);
    // Einziger Test dieses Ziels: der Lauf liest den Schalter aus dem Datenordner wie `openspider --run-task`.
    std::env::set_var("OPENSPIDER_HOME", env.home.path());
    let summary = CustomSummary {
        account: "work".into(),
        target: "Series".into(),
        metrics: vec!["Internal:All".into(), AI_METRIC.into()],
    };

    let off = Memory::default();
    let warnings = append_series(
        &off,
        &task("Off"),
        &summary,
        &path,
        &os_sched::tasks::SystemZone,
    )
    .unwrap();
    assert!(matches!(last(&off, "Internal:All"), CellValue::Number(n) if n > 0.0));
    assert_eq!(last(&off, AI_METRIC), CellValue::Empty);
    assert_eq!(
        warnings,
        [format!("metric '{AI_METRIC}' is no longer populated")]
    );

    let mut s = os_model::settings::AppSettings::load(env.home.path()).unwrap();
    s.ai_app.preview_enabled = true;
    s.save(env.home.path()).unwrap();
    let on = Memory::default();
    let warnings = append_series(
        &on,
        &task("On"),
        &summary,
        &path,
        &os_sched::tasks::SystemZone,
    )
    .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(last(&on, AI_METRIC), CellValue::Number(1.0));
}

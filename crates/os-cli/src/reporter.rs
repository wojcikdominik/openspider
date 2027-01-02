//! Ausgaben nach stderr: Hinweise, Warnungen, Fortschritt (OUT-205).
//!
//! stdout bleibt Nutzdaten vorbehalten (`--list-crawls`, `--help`); alles andere geht nach stderr. Es gibt
//! keine ANSI-Sequenzen und keine Fortschrittsbalken. Mit `--json-progress` erscheint je Phase und höchstens
//! einmal je Sekunde eine JSON-Zeile. Warnungen werden gezählt (für `--strict`).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_model::budget::MicroUsd;
use os_model::{CrawlId, Progress};
use serde_json::json;

/// Gemeinsame Ausgabe des Laufs.
#[derive(Debug)]
pub struct Reporter {
    warnings: AtomicU32,
    json: bool,
    quiet: bool,
    snapshot: Mutex<serde_json::Value>,
    /// Meldungen zusätzlich als `tracing`-Ereignisse ins Lauf-Log schreiben (geplante Läufe, OUT-240).
    log_events: AtomicBool,
    /// Text der Warnungen (für die Laufhistorie, OUT-169); höchstens [`MAX_KEPT`].
    kept_warnings: Mutex<Vec<String>>,
    /// Geschriebene Exportdateien (für die Laufhistorie).
    exported: Mutex<Vec<PathBuf>>,
    /// Kosten bezahlter Dienste und Budget für die JSON-Zeilen (05 UI-013).
    cost: Mutex<Option<(MicroUsd, Option<MicroUsd>)>>,
    /// Crawl dieses Laufs und ob er auf das Fortsetzen wartet (für die Laufhistorie, OUT-286).
    run: Mutex<RunState>,
}

/// Crawl des Laufs und seine Pausen; Zeitpunkte nach der monotonen Uhr des Laufs.
#[derive(Debug, Default)]
struct RunState {
    crawl: Option<CrawlId>,
    /// Beginn der laufenden Pause; ab da ruht die Laufzeit.
    paused_since: Option<Duration>,
    /// Der Crawl ist angehalten und wartet auf das Fortsetzen.
    waiting: bool,
    paused_total: Duration,
}

impl RunState {
    fn paused_until(&self, now: Duration) -> Duration {
        let current = self.paused_since.map(|since| now.saturating_sub(since));
        self.paused_total + current.unwrap_or_default()
    }
}

/// Höchstzahl gemerkter Warnungen.
const MAX_KEPT: usize = 200;

fn write_stderr(text: &str) {
    let mut err = std::io::stderr().lock();
    // Ein geschlossenes stderr darf den Lauf nicht beenden.
    let _ = writeln!(err, "{text}");
}

impl Reporter {
    /// Neuer Berichterstatter; `json` = `--json-progress`.
    pub fn new(json: bool) -> Arc<Self> {
        Self::configured(json, false)
    }

    pub fn configured(json: bool, quiet: bool) -> Arc<Self> {
        Arc::new(Reporter {
            warnings: AtomicU32::new(0),
            json,
            quiet,
            snapshot: Mutex::new(
                json!({"crawled":0,"queued":0,"errors":0,"elapsed_s":0,"eta_s":null}),
            ),
            log_events: AtomicBool::new(false),
            kept_warnings: Mutex::new(Vec::new()),
            exported: Mutex::new(Vec::new()),
            cost: Mutex::new(None),
            run: Mutex::default(),
        })
    }

    /// Wie [`Reporter::new`], schreibt Hinweise, Warnungen und Fehler zusätzlich ins Lauf-Log.
    pub fn for_task(json: bool) -> Arc<Self> {
        let rep = Reporter::new(json);
        rep.log_events.store(true, Ordering::SeqCst);
        rep
    }

    /// Merkt eine geschriebene Exportdatei.
    pub fn note_export(&self, path: &Path) {
        self.exported
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(path.to_path_buf());
    }

    pub fn forget_staging(&self, directory: &Path) {
        self.exported
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|p| !p.starts_with(directory));
    }

    /// Die geschriebenen Exportdateien in Reihenfolge.
    pub fn exported_files(&self) -> Vec<PathBuf> {
        self.exported
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Der Text der bisherigen Warnungen (ohne das Präfix „Warnung:“).
    pub fn warning_messages(&self) -> Vec<String> {
        self.kept_warnings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn task_configured(json: bool, quiet: bool) -> Arc<Self> {
        let rep = Self::configured(json, quiet);
        rep.log_events.store(true, Ordering::SeqCst);
        rep
    }

    /// Mit `--json-progress`?
    pub fn json(&self) -> bool {
        self.json
    }

    /// Hinweis ohne Warnwirkung.
    pub fn info(&self, msg: impl AsRef<str>) {
        if !self.quiet {
            write_stderr(msg.as_ref());
        }
        if self.log_events.load(Ordering::SeqCst) {
            tracing::info!(target: "os_cli::task", "{}", msg.as_ref());
        }
    }

    /// Warnung; zählt für `--strict`.
    pub fn warn(&self, msg: impl AsRef<str>) {
        self.warnings.fetch_add(1, Ordering::SeqCst);
        if !self.quiet {
            write_stderr(&format!("Warnung: {}", msg.as_ref()));
        }
        {
            let mut kept = self.kept_warnings.lock().unwrap_or_else(|p| p.into_inner());
            if kept.len() < MAX_KEPT {
                kept.push(msg.as_ref().to_string());
            }
        }
        if self.log_events.load(Ordering::SeqCst) {
            tracing::warn!(target: "os_cli::task", "{}", msg.as_ref());
        }
    }

    /// Ein Schritt nach dem Crawl ist gescheitert, ohne den Lauf scheitern zu lassen (CLOUD-015): als Fehler gemeldet, auch mit
    /// `--quiet`, und als Warnung gezählt (für `--strict` und die Laufhistorie).
    pub fn failed_step(&self, msg: impl AsRef<str>) {
        self.error(&msg);
        self.warnings.fetch_add(1, Ordering::SeqCst);
        let mut kept = self.kept_warnings.lock().unwrap_or_else(|p| p.into_inner());
        if kept.len() < MAX_KEPT {
            kept.push(msg.as_ref().to_string());
        }
    }

    /// Setzt das Feld `evnxt` der folgenden JSON-Zeilen (Phasen `send`, `notify`, `done`; CLOUD-015).
    pub fn evnxt(&self, value: serde_json::Value) {
        self.snapshot.lock().unwrap_or_else(|p| p.into_inner())["evnxt"] = value;
    }

    /// Setzt `cost_usd` und `budget_usd` der folgenden JSON-Zeilen; ohne Budgetgrenze steht dort `null`.
    pub fn cost(&self, spent: MicroUsd, budget: Option<MicroUsd>) {
        *self.cost.lock().unwrap_or_else(|p| p.into_inner()) = Some((spent, budget));
    }

    fn with_cost(&self, mut line: serde_json::Value) -> String {
        let usd = |m: MicroUsd| m.0 as f64 / MicroUsd::USD as f64;
        if let Some((spent, budget)) = *self.cost.lock().unwrap_or_else(|p| p.into_inner()) {
            line["cost_usd"] = json!(usd(spent));
            line["budget_usd"] = json!(budget.map(usd));
        }
        line.to_string()
    }

    /// Fehlermeldung (Export fehlgeschlagen o. Ä.); zählt nicht als Warnung.
    pub fn error(&self, msg: impl AsRef<str>) {
        write_stderr(&format!("Fehler: {}", msg.as_ref()));
        if self.log_events.load(Ordering::SeqCst) {
            tracing::error!(target: "os_cli::task", "{}", msg.as_ref());
        }
    }

    /// Anzahl der Warnungen bisher.
    pub fn warnings(&self) -> u32 {
        self.warnings.load(Ordering::SeqCst)
    }

    /// Der Crawl dieses Laufs hat begonnen.
    pub fn run_started(&self, id: CrawlId) {
        self.run_mut().crawl = Some(id);
    }

    /// Eine Pause ist angefordert (OUT-286); ab `now` (monotone Uhr des Laufs) zählt die Laufzeit nicht weiter. Aufzurufen,
    /// bevor die Engine anhält: „Paused“ steht in der Datei, bevor sie ihr Ende meldet, und ein Rechner, der dazwischen in
    /// den Ruhezustand geht, stellt die Uhr um Stunden vor. `now` darf zurückliegen.
    pub fn pausing(&self, now: Duration) {
        self.run_mut().paused_since.get_or_insert(now);
    }

    /// Der Crawl ist angehalten und wartet auf das Fortsetzen.
    pub fn paused(&self, now: Duration) {
        self.pausing(now);
        self.run_mut().waiting = true;
        self.phase("paused");
    }

    /// Die Pause endet zum Zeitpunkt `now`.
    pub fn unpaused(&self, now: Duration) {
        let mut run = self.run_mut();
        run.paused_total = run.paused_until(now);
        run.paused_since = None;
        run.waiting = false;
    }

    /// Crawl dieses Laufs und ob er auf das Fortsetzen wartet.
    pub fn run_state(&self) -> (Option<CrawlId>, bool) {
        let run = self.run_mut();
        (run.crawl, run.waiting)
    }

    /// Zeit, die der Lauf bis `now` auf das Fortsetzen gewartet hat; sie zählt nicht zur Höchstlaufzeit (OUT-286).
    pub fn paused_time(&self, now: Duration) -> Duration {
        self.run_mut().paused_until(now)
    }

    fn run_mut(&self) -> std::sync::MutexGuard<'_, RunState> {
        self.run.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Beginn einer Phase (`validate`, `crawl`, `paused`, `analysis`, `ai`, `export`, `send`, `notify`, `done`), nur mit
    /// `--json-progress`.
    pub fn phase(&self, name: &str) {
        if self.json && !self.quiet {
            let mut line = self
                .snapshot
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            line["phase"] = json!(name);
            write_stderr(&self.with_cost(line));
        }
    }

    pub fn snapshot(&self, p: &Progress, errors: Option<u64>) {
        *self.snapshot.lock().unwrap_or_else(|p| p.into_inner()) = json!({
            "crawled":p.crawled,"queued":p.queued,"errors":errors,
            "elapsed_s":p.elapsed_s,"eta_s":p.eta_s
        });
    }

    /// Fortschrittszeile des Crawls: JSON mit `--json-progress`, sonst eine Textzeile.
    pub fn progress(&self, phase: &str, p: &Progress, errors: Option<u64>) {
        if self.quiet {
            return;
        }
        if self.json {
            // CRAWL-149: Wartet der ganze Crawl auf nicht antwortende Hosts, heißt die Phase `paused`.
            let phase = if p.waiting_for_hosts { "paused" } else { phase };
            let line = json!({
                "phase": phase,
                "crawled": p.crawled,
                "queued": p.queued,
                "errors": errors,
                "elapsed_s": p.elapsed_s,
                "eta_s": p.eta_s,
                "percent": p.percent,
                "rate": (p.rate * 10.0).round() / 10.0,
                "state": p.state.as_str(),
                "finishing": p.finishing,
                "paused_hosts": p.paused_hosts.len(),
            });
            *self.snapshot.lock().unwrap_or_else(|p| p.into_inner()) = line.clone();
            write_stderr(&self.with_cost(line));
        } else {
            write_stderr(&progress_text(p));
        }
    }
}

/// Fortschrittszeile des Crawls ohne `--json-progress`; nach dem letzten Abruf mit dem Text der Statusleiste (CRAWL-130).
fn progress_text(p: &Progress) -> String {
    if p.finishing {
        return format!(
            "Crawl wird abgeschlossen: {} gecrawlt, {} in der Warteschlange ({} s)",
            p.crawled, p.queued, p.elapsed_s
        );
    }
    if p.waiting_for_hosts {
        return format!(
            "Pausiert – keine Antwort: {} gecrawlt, {} in der Warteschlange ({} s)",
            p.crawled, p.queued, p.elapsed_s
        );
    }
    format!(
        "Crawl: {} gecrawlt, {} in der Warteschlange ({:.1} URLs/s, {} s)",
        p.crawled, p.queued, p.rate, p.elapsed_s
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: OUT-286
    // spec: OUT-171
    #[test]
    fn a_clock_jump_while_the_crawl_is_being_halted_counts_as_pause() {
        const HOUR: Duration = Duration::from_secs(3600);
        let rep = Reporter::for_task(false);
        rep.pausing(HOUR);
        assert!(!rep.run_state().1, "noch hält die Engine an");
        // Ruhezustand, bevor der Lauf vom Anhalten erfährt.
        rep.paused(4 * HOUR);
        assert!(rep.run_state().1);
        assert_eq!(rep.paused_time(5 * HOUR), 4 * HOUR);
        rep.unpaused(6 * HOUR);
        assert_eq!(rep.paused_time(9 * HOUR), 5 * HOUR);
        assert!(!rep.run_state().1);
        // Eine zweite Pause kommt hinzu; ohne laufende Pause ändert `unpaused` nichts.
        rep.unpaused(9 * HOUR);
        rep.pausing(10 * HOUR);
        rep.unpaused(11 * HOUR);
        assert_eq!(rep.paused_time(20 * HOUR), 6 * HOUR);
    }

    #[test]
    fn warnings_are_counted() {
        let rep = Reporter::new(false);
        assert_eq!(rep.warnings(), 0);
        rep.warn("a");
        rep.warn("b");
        rep.info("c");
        rep.error("d");
        assert_eq!(rep.warnings(), 2);
    }

    // spec: UI-013 [M4]
    // `--json-progress` liefert die Kosten als Zahl mit Punkt, unabhängig von der Sprache der Oberfläche; ohne bezahlte
    // Dienste fehlen die Felder.
    #[test]
    fn json_lines_carry_raw_amounts() {
        let rep = Reporter::new(true);
        assert_eq!(
            rep.with_cost(json!({"phase": "crawl"})),
            r#"{"phase":"crawl"}"#
        );
        rep.cost(MicroUsd(3_210_000), Some(MicroUsd(5_000_000)));
        let line = rep.with_cost(json!({}));
        assert!(line.contains(r#""cost_usd":3.21"#), "{line}");
        assert!(line.contains(r#""budget_usd":5.0"#), "{line}");
        rep.cost(MicroUsd(0), None);
        let line = rep.with_cost(json!({}));
        assert!(line.contains(r#""budget_usd":null"#), "{line}");
    }

    fn running(finishing: bool) -> Progress {
        serde_json::from_value(json!({
            "state": "Running", "end_reason": null, "crawled": 1000, "queued": 20, "percent": 98, "rate": 12.5,
            "avg_response_time": 0.1, "elapsed_s": 80, "eta_s": null, "active_threads": 0,
            "started_at": "2026-12-28T08:00:00.000Z", "finishing": finishing
        }))
        .unwrap()
    }

    // spec: CRAWL-130
    #[test]
    fn the_text_line_says_that_the_crawl_is_being_finished() {
        assert_eq!(
            progress_text(&running(false)),
            "Crawl: 1000 gecrawlt, 20 in der Warteschlange (12.5 URLs/s, 80 s)"
        );
        assert_eq!(
            progress_text(&running(true)),
            "Crawl wird abgeschlossen: 1000 gecrawlt, 20 in der Warteschlange (80 s)"
        );
    }

    // spec: CRAWL-149
    // spec: OUT-205
    #[test]
    fn json_progress_counts_paused_hosts_and_names_the_crawl_pause() {
        let rep = Reporter::new(true);
        let mut p = running(false);
        let line = |p: &Progress| {
            rep.progress("crawl", p, Some(0));
            rep.snapshot.lock().unwrap().clone()
        };
        assert_eq!(line(&p)["paused_hosts"], 0);
        p.paused_hosts.push(os_model::PausedHost {
            host: "down.site.test".into(),
            since_s: 60,
            next_check_s: Some(30),
            checking: false,
            waiting: 9,
        });
        assert_eq!(line(&p)["paused_hosts"], 1);
        assert_eq!(line(&p)["phase"], "crawl", "andere Hosts laufen weiter");
        p.waiting_for_hosts = true;
        assert_eq!(line(&p)["phase"], "paused");
        assert_eq!(
            progress_text(&p),
            "Pausiert – keine Antwort: 1000 gecrawlt, 20 in der Warteschlange (80 s)"
        );
    }

    // spec: CRAWL-130
    #[test]
    fn json_progress_names_finishing_and_keeps_the_running_state() {
        let rep = Reporter::new(true);
        for finishing in [false, true] {
            rep.progress("crawl", &running(finishing), Some(0));
            let line = rep.snapshot.lock().unwrap().clone();
            assert_eq!(line["finishing"], json!(finishing));
            assert_eq!(line["state"], "Running");
        }
    }
}

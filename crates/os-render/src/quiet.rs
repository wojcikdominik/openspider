//! Warten auf Netzwerkruhe (CRAWL-150): Das DOM wird übernommen, sobald die Seite ein Ruhefenster lang keine offene
//! Anfrage, keine DOM-Änderung und keine lange Hauptthread-Aufgabe hatte, spätestens an der Obergrenze ab `load`.
//!
//! [`Quiet`] rechnet nur mit übergebenen Zeiten; [`wait`] liest sie von der Tokio-Uhr. Die Obergrenze hält auch dann,
//! wenn die Seite nicht antwortet (endlose Schleife) oder ständig neu navigiert.
use super::{
    capture::{Capture, OpenRequest},
    protocol, RenderError,
};
use chromiumoxide::{
    cdp::{
        browser_protocol::page::CreateIsolatedWorldParams,
        js_protocol::runtime::{EvaluateParams, ExecutionContextId},
    },
    Page,
};
use std::time::Duration;
use tokio::time::Instant;

/// Einstellungen der Strategie „Netzwerkruhe“ (`rendering.idle_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleOpts {
    /// Ruhefenster in ms (100 – 5000).
    pub window_ms: u32,
    /// Obergrenze ab `load` in ms (1000 – 60000).
    pub max_ms: u32,
    /// Anfragen, die länger offen sind, zählen nicht mehr als offen.
    pub ignore_open_ms: u32,
}

/// Womit das Warten nach `load` endete (`Render Wait Result`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WaitResult {
    /// Feste Wartezeit (CRAWL-080).
    #[default]
    Fixed,
    /// Seite war ein Ruhefenster lang ruhig.
    Idle,
    /// Obergrenze erreicht.
    MaxReached,
}

/// Abstand der Prüfungen.
const POLL: Duration = Duration::from_millis(50);

/// Netzwerkruhe einer Seite. Alle Zeiten zählen ab `load`.
#[derive(Debug)]
struct Quiet {
    window: Duration,
    ignore_open: Duration,
    last_request: Duration,
}

impl Quiet {
    fn new(opts: IdleOpts) -> Self {
        Self {
            window: Duration::from_millis(opts.window_ms.into()),
            ignore_open: Duration::from_millis(opts.ignore_open_ms.into()),
            last_request: Duration::ZERO,
        }
    }

    /// Eine Anfrage endete vor `ago`.
    fn ended(&mut self, now: Duration, ago: Duration) {
        self.last_request = self.last_request.max(now.saturating_sub(ago));
    }

    /// Eine Anfrage ist seit `age` offen; sie zählt höchstens `ignore_open` lang.
    fn open(&mut self, now: Duration, age: Duration) {
        self.ended(now, age.saturating_sub(self.ignore_open));
    }

    /// Ruhig, wenn Netzwerk und Dokument (`page` = Zeit ohne Änderung und lange Aufgabe) das ganze Fenster lang
    /// ruhig waren.
    fn is_quiet(&self, now: Duration, page: Duration) -> bool {
        page >= self.window && now.saturating_sub(self.last_request) >= self.window
    }
}

/// Beobachter in einer eigenen Skriptwelt: Die Seite sieht ihn nicht, das DOM bleibt unverändert. Ein Aufruf liefert
/// die Millisekunden seit der letzten Änderung bzw. dem Ende der letzten langen Aufgabe.
const OBSERVER: &str = r"(() => {
  const state = globalThis.__openspiderQuiet ||= (() => {
    let last = performance.now();
    const changed = records => { if (records.length) last = performance.now(); };
    const tasks = entries => { for (const e of entries) last = Math.max(last, e.startTime + e.duration); };
    const dom = new MutationObserver(changed);
    dom.observe(document, {subtree: true, childList: true, attributes: true, characterData: true});
    let long = null;
    try { long = new PerformanceObserver(list => tasks(list.getEntries())); long.observe({type: 'longtask'}); } catch { long = null; }
    return () => { changed(dom.takeRecords()); if (long) tasks(long.takeRecords()); return performance.now() - last; };
  })();
  return state();
})()";

async fn world(page: &Page) -> Result<ExecutionContextId, RenderError> {
    let frame = page
        .mainframe()
        .await
        .map_err(protocol)?
        .ok_or_else(|| protocol("Seite ohne Hauptframe"))?;
    let params = CreateIsolatedWorldParams::builder()
        .frame_id(frame)
        .world_name("openspider-quiet")
        .build()
        .map_err(protocol)?;
    Ok(page
        .execute(params)
        .await
        .map_err(protocol)?
        .result
        .execution_context_id)
}

/// Zeit seit der letzten Aktivität im Dokument.
async fn page_quiet_for(
    page: &Page,
    context: &mut Option<ExecutionContextId>,
) -> Result<Duration, RenderError> {
    let id = match *context {
        Some(id) => id,
        None => *context.insert(world(page).await?),
    };
    let params = EvaluateParams::builder()
        .expression(OBSERVER)
        .context_id(id)
        .return_by_value(true)
        .build()
        .map_err(protocol)?;
    let ms: f64 = page
        .evaluate_expression(params)
        .await
        .map_err(protocol)?
        .into_value()
        .map_err(protocol)?;
    Ok(Duration::from_secs_f64(ms.max(0.0) / 1000.0))
}

/// Wartet ab `loaded` auf Ruhe, höchstens bis zur Obergrenze. Ergebnis: Ausgang und Wartezeit ab `load` in ms.
pub(super) async fn wait(
    page: &Page,
    capture: &Capture,
    opts: IdleOpts,
    loaded: Instant,
) -> (WaitResult, u32) {
    let limit = Duration::from_millis(opts.max_ms.into());
    let quiet = async {
        let mut quiet = Quiet::new(opts);
        let mut context = None;
        loop {
            let document = page_quiet_for(page, &mut context).await;
            if document.is_err() {
                // Das Dokument wurde gewechselt: Beobachter neu einsetzen, das Fenster beginnt von vorn.
                context = None;
            }
            let now = loaded.elapsed();
            for request in capture.requests() {
                match request {
                    OpenRequest::Open(at) => quiet.open(now, at.elapsed()),
                    OpenRequest::Ended(at) => quiet.ended(now, at.elapsed()),
                }
            }
            if document.is_ok_and(|since| quiet.is_quiet(now, since)) {
                return;
            }
            tokio::time::sleep(POLL).await;
        }
    };
    let result = match tokio::time::timeout_at(loaded + limit, quiet).await {
        Ok(()) => WaitResult::Idle,
        Err(_) => WaitResult::MaxReached,
    };
    let waited = u32::try_from(loaded.elapsed().as_millis()).unwrap_or(u32::MAX);
    (result, waited)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPTS: IdleOpts = IdleOpts {
        window_ms: 500,
        max_ms: 10_000,
        ignore_open_ms: 2_000,
    };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    // spec: CRAWL-150
    #[test]
    fn quiet_starts_with_load_and_needs_the_whole_window_for_network_and_document() {
        let mut quiet = Quiet::new(OPTS);
        assert!(!quiet.is_quiet(ms(499), ms(900)));
        assert!(quiet.is_quiet(ms(500), ms(500)));
        assert!(!quiet.is_quiet(ms(800), ms(499)));
        // Eine Anfrage, die vor `load` endete, verschiebt nichts; eine spätere beginnt das Fenster neu.
        quiet.ended(ms(500), ms(700));
        assert!(quiet.is_quiet(ms(500), ms(500)));
        quiet.ended(ms(500), ms(50));
        assert!(!quiet.is_quiet(ms(949), ms(949)));
        assert!(quiet.is_quiet(ms(950), ms(950)));
    }

    // spec: CRAWL-150
    #[test]
    fn open_requests_count_until_they_are_open_too_long() {
        // Bei `load` schon seit 300 ms offen: zählt bis 1.700 ms, das Fenster endet bei 2.200 ms.
        let mut quiet = Quiet::new(OPTS);
        for now in (0..2_200).step_by(50) {
            quiet.open(ms(now), ms(now + 300));
            assert!(!quiet.is_quiet(ms(now), ms(now)), "{now}");
        }
        quiet.open(ms(2_200), ms(2_500));
        assert!(quiet.is_quiet(ms(2_200), ms(2_200)));
    }

    // spec: CRAWL-150
    #[test]
    fn requests_in_a_row_keep_the_page_busy() {
        let mut quiet = Quiet::new(OPTS);
        for start in [0, 400, 800] {
            for age in (0..400).step_by(50) {
                quiet.open(ms(start + age), ms(age));
                assert!(!quiet.is_quiet(ms(start + age), ms(9_000)));
            }
            quiet.ended(ms(start + 400), ms(0));
        }
        assert!(!quiet.is_quiet(ms(1_699), ms(9_000)));
        assert!(quiet.is_quiet(ms(1_700), ms(9_000)));
    }
}

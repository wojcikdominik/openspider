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
        browser_protocol::{
            page::{AddScriptToEvaluateOnNewDocumentParams, CreateIsolatedWorldParams},
            target::{CreateBrowserContextParams, CreateTargetParams},
        },
        js_protocol::runtime::{EvaluateParams, ExecutionContextId},
    },
    page::ScreenshotParams,
    Browser, Page,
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

/// Größter Abstand der Prüfungen.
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

    /// Was zur Ruhe noch fehlt; null, wenn Netzwerk und Dokument (`page` = Zeit ohne Änderung und lange Aufgabe) das
    /// ganze Fenster lang ruhig waren. `page` kann vor `load` begonnen haben, das Fenster beginnt frühestens mit `load`.
    fn missing(&self, now: Duration, page: Duration) -> Duration {
        let network = now.saturating_sub(self.last_request);
        self.window.saturating_sub(page.min(network))
    }
}

/// Skriptwelt des Beobachters. Chromium führt sie je Frame unter diesem Namen: [`observe`] und [`world`] meinen dieselbe.
const WORLD: &str = "openspider-quiet";

/// Beobachter in einer eigenen Skriptwelt: Die Seite sieht ihn nicht, das DOM bleibt unverändert. Der erste Aufruf im
/// Dokument setzt ihn ein, jeder liefert die Millisekunden seit der letzten Änderung bzw. dem Ende der letzten langen
/// Aufgabe. Nur das Hauptdokument wird abgefragt, Frames bleiben ohne Beobachter.
const OBSERVER: &str = r"(() => {
  if (self !== top) return 0;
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

/// Grenze für [`warm_up`]; danach rendert die erste Seite ohne Anlauf.
const WARM_UP_LIMIT: Duration = Duration::from_secs(10);

/// Zeichnet nach dem Browserstart eine kleine Seite mit Text in einem eigenen Kontext und verwirft sie. Das erste
/// Zeichnen lädt Schriften und Grafik; unter Windows blockierte es den Hauptthread der ersten Website-Seite direkt nach
/// `load` für rund 200 ms und länger (Messung vom 29.12.2026). Das ist Arbeit des Browsers, nicht der Seite, und soll
/// ihr Ruhefenster nicht verlängern. Die Seite ist leer (`about:blank`) und löst keine Anfrage aus; ein Fehler bleibt
/// ohne Folgen.
pub(super) async fn warm_up(browser: &Browser) {
    let Ok(context) = browser
        .create_browser_context(
            CreateBrowserContextParams::builder()
                .dispose_on_detach(true)
                .build(),
        )
        .await
    else {
        return;
    };
    let draw = async {
        let target = CreateTargetParams::builder()
            .url("about:blank")
            .browser_context_id(context.clone())
            .build()
            .map_err(protocol)?;
        let page = browser.new_page(target).await.map_err(protocol)?;
        page.evaluate(WARM_UP_PAGE).await.map_err(protocol)?;
        // Ein Bild erzwingt Layout und Zeichnen auch in einem Tab im Hintergrund.
        page.screenshot(ScreenshotParams::builder().build())
            .await
            .map_err(protocol)?;
        Ok::<_, RenderError>(())
    };
    match tokio::time::timeout(WARM_UP_LIMIT, draw).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::debug!(%error, "browser warm-up failed"),
        Err(_) => tracing::debug!("browser warm-up timed out"),
    }
    let _ = tokio::time::timeout(
        Duration::from_secs(5),
        super::intercept::dispose_context(browser.websocket_address(), context, None),
    )
    .await;
}

const WARM_UP_PAGE: &str = r#"document.body.innerHTML = '<h1>Aa</h1><p>Aa <b>Bb</b> <i>Cc</i></p>' +
  '<p style="font-family:sans-serif">Aa</p><pre>Aa</pre><button>Aa</button><input value="Aa">'"#;

/// Setzt den Beobachter in jedes neue Dokument ein, bevor dessen Skripte laufen. So zählt er ab Dokumentbeginn, und die
/// Zeit bis zur ersten Abfrage nach `load` verlängert das Warten nicht.
pub(super) async fn observe(page: &Page) -> Result<(), RenderError> {
    let script = AddScriptToEvaluateOnNewDocumentParams::builder()
        .source(OBSERVER)
        .world_name(WORLD)
        .build()
        .map_err(protocol)?;
    page.evaluate_on_new_document(script)
        .await
        .map_err(protocol)?;
    Ok(())
}

async fn world(page: &Page) -> Result<ExecutionContextId, RenderError> {
    let frame = page
        .mainframe()
        .await
        .map_err(protocol)?
        .ok_or_else(|| protocol("Seite ohne Hauptframe"))?;
    let params = CreateIsolatedWorldParams::builder()
        .frame_id(frame)
        .world_name(WORLD)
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

#[cfg(test)]
tokio::task_local! {
    /// Hält die erste Abfrage nach `load` auf, wie es ein langsamer Browser tut.
    static FIRST_ACCESS_DELAY: Duration;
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
        #[cfg(test)]
        if let Ok(delay) = FIRST_ACCESS_DELAY.try_with(|delay| *delay) {
            tokio::time::sleep(delay).await;
        }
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
            // Nicht länger schlafen, als bis zur Ruhe noch fehlt.
            let missing = document.map_or(POLL, |since| quiet.missing(now, since));
            if missing.is_zero() {
                return;
            }
            tokio::time::sleep(missing.min(POLL)).await;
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
    use crate::{LaunchOpts, RenderOpts, RenderedPage, Renderer};

    const OPTS: IdleOpts = IdleOpts {
        window_ms: 500,
        max_ms: 10_000,
        ignore_open_ms: 2_000,
    };

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    impl Quiet {
        fn is_quiet(&self, now: Duration, page: Duration) -> bool {
            self.missing(now, page).is_zero()
        }
    }

    /// Rendert eine Seite der Fixture `render-r01`; die erste Abfrage nach `load` kommt erst nach `delay`.
    async fn render_with_late_access(path: &str, idle: IdleOpts, delay: Duration) -> RenderedPage {
        let _chromium = super::super::browser::tests::CHROMIUM.lock().await;
        let site = os_testsite::TestSite::start("render-r01").await.unwrap();
        let renderer = Renderer::launch(LaunchOpts::default())
            .await
            .expect("requires_chromium");
        let opts = RenderOpts {
            page_timeout_ms: 60_000,
            idle: Some(idle),
            screenshots: false,
            ..RenderOpts::default()
        };
        let page = FIRST_ACCESS_DELAY
            .scope(delay, renderer.render(&site.url(path), &opts))
            .await
            .unwrap();
        renderer.close().await;
        page
    }

    // Käme die Zeit bis zur ersten Abfrage zum Fenster hinzu, wäre die Seite erst nach 10 s ruhig und die Obergrenze
    // käme vorher.
    // spec: CRAWL-150
    #[tokio::test]
    async fn requires_chromium_a_late_first_access_does_not_extend_the_wait() {
        let idle = IdleOpts {
            window_ms: 5_000,
            max_ms: 9_500,
            ..OPTS
        };
        let page = render_with_late_access("/static.html", idle, ms(5_000)).await;
        assert_eq!(page.wait_result, WaitResult::Idle, "{:?}", page.timings);
        assert!(page.timings.wait_ms >= 5_000, "{:?}", page.timings);
    }

    // Die Änderung (2.000 ms nach `load`) und die lange Aufgabe (2.000 – 2.300 ms) liegen vor der ersten Abfrage; ohne
    // sie wäre die Seite schon bei dieser Abfrage ruhig.
    // spec: CRAWL-150
    #[tokio::test]
    async fn requires_chromium_activity_before_the_first_access_counts() {
        let idle = IdleOpts {
            window_ms: 2_000,
            max_ms: 30_000,
            ..OPTS
        };
        for (path, quiet_from) in [("/delayed.html", 2_000), ("/late-task.html", 2_300)] {
            let page = render_with_late_access(path, idle, ms(2_500)).await;
            assert_eq!(page.wait_result, WaitResult::Idle, "{path}");
            // `load` kommt über einen eigenen Kanal an, etwas nach dem Ereignis in der Seite.
            assert!(
                page.timings.wait_ms >= quiet_from + 2_000 - 500,
                "{path}: {:?}",
                page.timings
            );
        }
    }

    // spec: CRAWL-150
    #[test]
    fn the_next_check_comes_when_the_window_can_end() {
        let mut quiet = Quiet::new(OPTS);
        // Der Beobachter zählt schon vor `load`, das Fenster erst ab `load`.
        assert_eq!(quiet.missing(ms(20), ms(900)), ms(480));
        assert_eq!(quiet.missing(ms(490), ms(470)), ms(30));
        quiet.ended(ms(490), ms(100));
        assert_eq!(quiet.missing(ms(490), ms(470)), ms(400));
        assert_eq!(quiet.missing(ms(900), ms(900)), ms(0));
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

//! Annahme von Anforderungen anderer Prozesse an einen Crawl, den dieser Prozess führt (06 OUT-286).
//!
//! Ein eigener Thread sieht alle [`os_store::control::POLL_INTERVAL`] nach der Steuerdatei. Er hält auch den Heartbeat,
//! solange der Crawl angehalten ist und der Prozess auf das Fortsetzen wartet – in dieser Zeit läuft keine Engine.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use os_model::{Clock, CrawlId, Timestamp};
use os_store::control::{Inbox, Request, Tick, POLL_INTERVAL};
use os_store::{CrawlFile, OpenMode, StoreError};

/// Eine angenommene Anforderung. Die Zeitpunkte liegen vor der Quittung: Was die Uhr danach tut, etwa ein Sprung durch
/// den Ruhezustand, gehört schon zur Pause.
#[derive(Debug, Clone, Copy)]
pub struct Accepted {
    /// Was verlangt ist.
    pub request: Request,
    /// Zeitpunkt der Annahme.
    pub at: Timestamp,
    /// Derselbe Zeitpunkt auf der monotonen Uhr.
    pub monotonic: Duration,
}

/// Nimmt Anforderungen an, bis der Prozess den Crawl abgibt oder der Wert fällt. Beim Fallen wird ein wartender Crawl zu
/// einem gewöhnlichen pausierten.
#[derive(Debug)]
pub struct Listener {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// Beginnt die Annahme. `on_request` läuft im Thread der Annahme und soll nicht lange aufhalten: Solange er läuft,
    /// ruht der Heartbeat eines wartenden Crawls.
    pub fn start(
        path: &Path,
        id: CrawlId,
        clock: Arc<dyn Clock>,
        on_request: impl Fn(Accepted) + Send + 'static,
    ) -> Result<Listener, StoreError> {
        let file = CrawlFile::open(path, OpenMode::ReadWrite)?;
        let mut inbox = Inbox::new(path, &id, std::process::id());
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let run = move || {
            while !stopped.load(Ordering::SeqCst) {
                let (at, monotonic) = (clock.now(), clock.monotonic());
                match inbox.tick(file.conn(), at) {
                    Ok(Tick::Request(request)) => on_request(Accepted {
                        request,
                        at,
                        monotonic,
                    }),
                    Ok(Tick::Released) => break,
                    Ok(Tick::Idle) => {}
                    // Meist eine kurz belegte Datei; der nächste Durchgang versucht es wieder.
                    Err(e) => tracing::warn!("Steuerkanal: {e}"),
                }
                std::thread::park_timeout(POLL_INTERVAL);
            }
            if let Err(e) = inbox.close(file.conn(), clock.now()) {
                tracing::warn!("Steuerkanal nicht geschlossen: {e}");
            }
        };
        let thread = std::thread::Builder::new()
            .name("crawl-control".into())
            .spawn(run)
            .map_err(|source| StoreError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        Ok(Listener {
            stop,
            thread: Some(thread),
        })
    }

    /// Ob die Annahme beendet ist (der Prozess führt den Crawl nicht mehr).
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            // Fällt der Wert im eigenen Rückruf, endet der Thread danach von selbst.
            if thread.thread().id() != std::thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

/// Ob dieser Prozess den angehaltenen Crawl weiter führt und auf das Fortsetzen wartet.
pub fn waits(path: &Path, id: &CrawlId) -> Result<bool, StoreError> {
    let file = CrawlFile::open(path, OpenMode::ReadOnly)?;
    Inbox::new(path, id, std::process::id()).waits(file.conn())
}

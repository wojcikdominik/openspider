//! Simulierter Prozess, der einen Crawl führt und Anforderungen annimmt (OUT-286): `owner_pid` nennt eine fremde PID, ein
//! Thread arbeitet mit der echten Annahme (`os_store::control::Inbox`) und stellt statt einer Engine nur den Zustand um.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use os_model::Clock;
use os_store::control::{Inbox, Request, Tick};
use os_store::{CrawlFile, OpenMode};

/// PID, die weder dem Test noch einem Kindprozess gehört.
pub const FOREIGN_PID: u32 = 424_242;

/// Trägt einen fremden Besitzer mit frischem Heartbeat ein; `control`, wenn er Anforderungen annimmt.
pub fn occupy(path: &Path, state: &str, control: bool, clock: &dyn Clock) {
    let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
    for (key, value) in [
        ("state", state),
        ("owner_kind", "cli"),
        ("owner_pid", &FOREIGN_PID.to_string()),
        ("heartbeat_at", &clock.now().to_db()),
        ("control", if control { "1" } else { "" }),
    ] {
        file.set_meta(key, value).unwrap();
    }
}

/// Der laufende Besitzer; mit dem Wert endet er wie nach SIGKILL, ohne den Crawl freizugeben.
pub struct Owner {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Owner {
    pub fn start(path: &Path, clock: Arc<dyn Clock>) -> Owner {
        occupy(path, "Running", true, clock.as_ref());
        let file = CrawlFile::open(path, OpenMode::ReadWrite).unwrap();
        let id = file.meta().unwrap().crawl_id;
        let mut inbox = Inbox::new(path, &id, FOREIGN_PID);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::SeqCst) {
                file.set_meta("heartbeat_at", &clock.now().to_db()).unwrap();
                match inbox.tick(file.conn(), clock.now()).unwrap() {
                    Tick::Request(Request::Pause) => file.set_meta("state", "Paused").unwrap(),
                    Tick::Request(Request::Resume) => file.set_meta("state", "Running").unwrap(),
                    Tick::Idle => {}
                    Tick::Released => break,
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        });
        Owner {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

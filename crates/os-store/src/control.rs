//! Steuerkanal für Crawls, die ein anderer Prozess führt (06 OUT-286): Pausieren und Fortsetzen.
//!
//! Wer steuern will, legt `<crawl-id>.control` neben die Crawl-Datei ([`send`]); der Besitzerprozess holt die
//! Anforderung ab, quittiert sie in den Crawl-Metadaten (`control_ack`) und führt sie aus ([`Inbox`]). Wer den Crawl
//! führt, entscheidet weiterhin allein der Heartbeat (CRAWL-125, [`crate::owner`]); diese Datei gibt nur einen Wunsch
//! weiter. Ein Besitzer nimmt Anforderungen an, wenn er `control` = `1` meldet; ältere Versionen melden nichts.
//!
//! Wartet ein Besitzer auf das Fortsetzen, steht in der Datei `state` = `Paused`, `owner_pid` bleibt gesetzt und der
//! Heartbeat läuft weiter. Endet er, bleibt ein gewöhnlicher pausierter Crawl zurück.

use std::path::{Path, PathBuf};
use std::time::Duration;

use os_model::{Clock, CrawlId, CrawlState, IdSource, RandomIds, Timestamp};
use rusqlite::Connection;

use crate::error::StoreError;
use crate::meta::set_meta;
use crate::open::{CrawlFile, OpenMode};
use crate::owner::{immediate, is_own_pid};

/// Höchstalter des Heartbeats eines erreichbaren Besitzers.
pub const REACHABLE_MS: i64 = 5_000;
/// Gültigkeit einer Anforderung.
pub const VALID_MS: i64 = 10_000;
/// Abstand, in dem der Besitzer nach Anforderungen sieht (Spec: mindestens einmal je Sekunde).
pub const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// So lange wartet der Absender auf die Quittung.
pub const ACK_TIMEOUT: Duration = Duration::from_secs(3);

/// Größte gelesene Steuerdatei; eine Anforderung hat rund 150 Bytes.
const MAX_BYTES: u64 = 4096;

/// Eine Anforderung an den Besitzer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Anhalten und warten.
    Pause,
    /// Weiter crawlen.
    Resume,
}

impl Request {
    fn as_str(self) -> &'static str {
        match self {
            Request::Pause => "pause",
            Request::Resume => "resume",
        }
    }
}

/// Inhalt der Steuerdatei.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Order {
    request: Request,
    request_id: String,
    /// Danach wird die Anforderung verworfen (UTC, Datenbankform).
    valid_until: String,
}

impl Order {
    fn to_json(&self) -> String {
        serde_json::json!({
            "request": self.request.as_str(),
            "request_id": self.request_id,
            "valid_until": self.valid_until,
        })
        .to_string()
    }

    fn from_json(bytes: &[u8]) -> Option<Order> {
        let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let text = |key: &str| value.get(key)?.as_str().filter(|v| !v.is_empty());
        Some(Order {
            request: match text("request")? {
                "pause" => Request::Pause,
                "resume" => Request::Resume,
                _ => return None,
            },
            request_id: text("request_id")?.to_string(),
            valid_until: text("valid_until")?.to_string(),
        })
    }
}

/// Steuerdatei eines Crawls: `<crawl-id>.control` im Ordner der Crawl-Datei.
pub fn path_for(crawl: &Path, id: &CrawlId) -> PathBuf {
    crawl.with_file_name(format!("{id}.control"))
}

/// Wert von `crawl_meta.pause_reason`, solange ein Crawl mit laufender Engine nur auf nicht antwortende Hosts wartet
/// (CRAWL-149).
pub const NO_RESPONSE: &str = "no_response";

/// Ob ein Besitzer mit diesen Angaben Anforderungen annimmt: `control` gemeldet, `owner_pid` gesetzt, Heartbeat
/// höchstens [`REACHABLE_MS`] alt (Grenze eingeschlossen; ein Zeitpunkt in der Zukunft gilt als aktuell).
pub fn reachable_at(
    control: bool,
    owner_pid: Option<&str>,
    heartbeat_at: Option<Timestamp>,
    now: Timestamp,
) -> bool {
    control
        && owner_pid.is_some_and(|pid| !pid.is_empty())
        && heartbeat_at
            .is_some_and(|t| now.unix_millis().saturating_sub(t.unix_millis()) <= REACHABLE_MS)
}

/// Warum eine Anforderung nicht angekommen ist.
#[derive(Debug, thiserror::Error)]
pub enum ControlError {
    /// Kein fremder Besitzer, der Anforderungen annimmt; es wurde keine Steuerdatei geschrieben.
    #[error("Besitzerprozess nicht erreichbar – Steuerung nicht möglich")]
    Unreachable,
    /// Der Zustand passt nicht zur Anforderung; es wurde keine Steuerdatei geschrieben.
    #[error("Der Crawl ist im Zustand {}", .0.as_str())]
    WrongState(CrawlState),
    /// Keine Quittung innerhalb von [`ACK_TIMEOUT`].
    #[error("Keine Antwort vom Besitzerprozess")]
    NoAnswer,
    /// Fehler beim Zugriff auf die Crawl- oder Steuerdatei.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Schreibt eine Anforderung, ohne auf die Quittung zu warten. Liefert ihre Kennung.
pub fn send(crawl: &Path, request: Request, now: Timestamp) -> Result<String, ControlError> {
    let file = CrawlFile::open(crawl, OpenMode::ReadOnly)?;
    let meta = file.meta()?;
    let owner_pid = meta.owner_pid.as_deref();
    let control = file.get_meta("control")?.as_deref() == Some("1");
    if is_own_pid(owner_pid, std::process::id())
        || !reachable_at(control, owner_pid, meta.heartbeat_at, now)
    {
        return Err(ControlError::Unreachable);
    }
    let fits = match request {
        // Wartet der Crawl nur auf Hosts, arbeitet die Engine noch und lässt sich anhalten (CRAWL-149).
        Request::Pause => {
            meta.state == CrawlState::Running
                || meta.state == CrawlState::Paused
                    && file.get_meta("pause_reason")?.as_deref() == Some(NO_RESPONSE)
        }
        Request::Resume => meta.state == CrawlState::Paused,
    };
    if !fits {
        return Err(ControlError::WrongState(meta.state));
    }
    let request_id = RandomIds.new_crawl_id(now).to_string();
    let valid_until = Timestamp::from_unix_millis(now.unix_millis() + VALID_MS).to_db();
    let order = Order {
        request,
        request_id: request_id.clone(),
        valid_until,
    };
    write_private(&path_for(crawl, &meta.crawl_id), &order, &request_id)?;
    Ok(request_id)
}

/// Schreibt eine Anforderung und wartet höchstens [`ACK_TIMEOUT`] auf die Quittung; blockiert den Thread. Ohne Antwort
/// wird die Anforderung zurückgezogen. Endet der Crawl in dieser Zeit, gilt sie als erledigt (CRAWL-126, Pause am Ende).
pub fn send_and_wait(
    crawl: &Path,
    request: Request,
    clock: &dyn Clock,
) -> Result<(), ControlError> {
    let request_id = send(crawl, request, clock.now())?;
    let deadline = std::time::Instant::now() + ACK_TIMEOUT;
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let file = CrawlFile::open(crawl, OpenMode::ReadOnly)?;
        let acknowledged = file.get_meta("control_ack")?.as_deref() == Some(&request_id);
        let meta = file.meta()?;
        if acknowledged || !matches!(meta.state, CrawlState::Running | CrawlState::Paused) {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            let path = path_for(crawl, &meta.crawl_id);
            if read(&path).is_some_and(|order| order.request_id == request_id) {
                let _ = std::fs::remove_file(&path);
            }
            return Err(ControlError::NoAnswer);
        }
    }
}

/// Atomar: eigene temporäre Datei nur für den Benutzer, dann Umbenennen.
fn write_private(path: &Path, order: &Order, request_id: &str) -> Result<(), StoreError> {
    use std::io::Write;
    let tmp = path.with_file_name(format!(".{request_id}.control.tmp"));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(&tmp)
        .and_then(|mut f| f.write_all(order.to_json().as_bytes()))
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            StoreError::io(path, e)
        })
}

/// Liest eine Steuerdatei. Keine Verknüpfungen, nichts Übergroßes, unter Unix nur eine Datei des eigenen Benutzers.
fn read(path: &Path) -> Option<Order> {
    let info = std::fs::symlink_metadata(path).ok()?;
    if !info.is_file() || info.len() > MAX_BYTES {
        return None;
    }
    #[cfg(unix)]
    // SAFETY: `geteuid` hat keine Vorbedingungen und schlägt nie fehl.
    if std::os::unix::fs::MetadataExt::uid(&info) != unsafe { libc::geteuid() } {
        return None;
    }
    Order::from_json(&std::fs::read(path).ok()?)
}

/// Was [`Inbox::tick`] vorgefunden hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// Nichts zu tun.
    Idle,
    /// Eine gültige Anforderung ist quittiert und jetzt auszuführen.
    Request(Request),
    /// Dieser Prozess führte den Crawl und führt ihn nicht mehr (Ende des Laufs oder Übernahme).
    Released,
}

/// Annahme auf der Seite des Besitzers. Nur der eingetragene Besitzer liest, quittiert und löscht Anforderungen.
#[derive(Debug)]
pub struct Inbox {
    path: PathBuf,
    own_pid: u32,
    owned: bool,
    last_beat: Option<std::time::Instant>,
}

impl Inbox {
    /// Annahme für den Crawl `id` in `crawl`, den der Prozess `own_pid` führt.
    pub fn new(crawl: &Path, id: &CrawlId, own_pid: u32) -> Inbox {
        Inbox {
            path: path_for(crawl, id),
            own_pid,
            owned: false,
            last_beat: None,
        }
    }

    /// Ein Durchgang, aufzurufen alle [`POLL_INTERVAL`]: meldet `control` = `1`, solange die Engine crawlt, hält den
    /// Heartbeat, solange der Crawl auf das Fortsetzen wartet, und holt eine Anforderung ab.
    pub fn tick(&mut self, conn: &Connection, now: Timestamp) -> Result<Tick, StoreError> {
        let owner = Owner::read(conn)?;
        if !is_own_pid(owner.pid.as_deref(), self.own_pid) {
            return Ok(if std::mem::take(&mut self.owned) {
                Tick::Released
            } else {
                Tick::Idle
            });
        }
        self.owned = true;
        let waiting = owner.waiting();
        if !owner.accepts() {
            // Ein KI-Lauf nach dem Ende des Crawls hat keinen Steuerkanal.
            return Ok(Tick::Idle);
        }
        let due = self
            .last_beat
            .is_none_or(|at| at.elapsed() >= crate::owner::HEARTBEAT_INTERVAL);
        if waiting && due {
            self.write(conn, &[("heartbeat_at", &now.to_db())])?;
            self.last_beat = Some(std::time::Instant::now());
        } else if !owner.control {
            self.write(conn, &[("control", "1")])?;
        }
        self.take(conn, &owner, now)
    }

    fn take(
        &mut self,
        conn: &Connection,
        owner: &Owner,
        now: Timestamp,
    ) -> Result<Tick, StoreError> {
        if std::fs::symlink_metadata(&self.path).is_err() {
            return Ok(Tick::Idle);
        }
        let order = read(&self.path);
        let valid = order.filter(|o| {
            Timestamp::from_db(&o.valid_until).is_ok_and(|until| now <= until)
                && owner.ack.as_deref() != Some(&o.request_id)
        });
        let Some(order) = valid else {
            let _ = std::fs::remove_file(&self.path);
            return Ok(Tick::Idle);
        };
        // Zuerst die Quittung: Bliebe sie aus, käme dieselbe Anforderung beim nächsten Durchgang wieder.
        if !self.write(conn, &[("control_ack", &order.request_id)])? {
            return Ok(Tick::Idle);
        }
        if read(&self.path).is_some_and(|o| o.request_id == order.request_id) {
            let _ = std::fs::remove_file(&self.path);
        }
        Ok(Tick::Request(order.request))
    }

    /// Schreibt, solange dieser Prozess Besitzer ist und der Crawl läuft oder auf das Fortsetzen wartet.
    fn write(&self, conn: &Connection, values: &[(&str, &str)]) -> Result<bool, StoreError> {
        let tx = immediate(conn)?;
        let owner = Owner::read(&tx)?;
        if !is_own_pid(owner.pid.as_deref(), self.own_pid) || !owner.accepts() {
            return Ok(false);
        }
        for (key, value) in values {
            set_meta(&tx, key, value)?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// Ob dieser Prozess den angehaltenen Crawl weiter führt und auf das Fortsetzen wartet.
    pub fn waits(&self, conn: &Connection) -> Result<bool, StoreError> {
        let owner = Owner::read(conn)?;
        Ok(owner.waiting() && is_own_pid(owner.pid.as_deref(), self.own_pid))
    }

    /// Ende der Annahme: Ein wartender Crawl wird zu einem gewöhnlichen pausierten, und eine liegen gebliebene
    /// Anforderung wird gelöscht. Hat die Engine den Besitz schon abgegeben, bleibt die Crawl-Datei unverändert
    /// (`control` nimmt dann ihr letzter Batch zurück); einen fremden Besitzer lässt es unberührt.
    pub fn close(&mut self, conn: &Connection, now: Timestamp) -> Result<(), StoreError> {
        let tx = immediate(conn)?;
        let owner = Owner::read(&tx)?;
        let own = is_own_pid(owner.pid.as_deref(), self.own_pid);
        if own || owner.pid.is_none() {
            if own && owner.waiting() {
                set_meta(&tx, "heartbeat_at", &now.to_db())?;
                set_meta(&tx, "owner_pid", "")?;
            }
            if own && owner.accepts() {
                withdraw(&tx)?;
            }
            let _ = std::fs::remove_file(&self.path);
        }
        tx.commit()?;
        self.owned = false;
        Ok(())
    }
}

/// Nimmt `control` zurück, sofern gemeldet; Dateien ohne Steuerkanal bleiben unverändert.
pub(crate) fn withdraw(conn: &Connection) -> Result<(), StoreError> {
    conn.execute("DELETE FROM crawl_meta WHERE key = 'control'", [])?;
    Ok(())
}

/// Ob ein Besitzer mit Steuerkanal auf das Fortsetzen wartet; sein `owner_pid` gibt dann nur er selbst frei.
pub(crate) fn is_waiting(conn: &Connection) -> Result<bool, StoreError> {
    Ok(Owner::read(conn)?.waiting())
}

#[derive(Debug, Default)]
struct Owner {
    pid: Option<String>,
    state: String,
    control: bool,
    ack: Option<String>,
}

impl Owner {
    fn read(conn: &Connection) -> Result<Owner, StoreError> {
        let mut owner = Owner::default();
        let mut stmt = conn.prepare_cached(
            "SELECT key, value FROM crawl_meta WHERE key IN ('owner_pid', 'state', 'control', 'control_ack')",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let (key, value): (String, String) = (row.get(0)?, row.get(1)?);
            match key.as_str() {
                "owner_pid" => owner.pid = Some(value).filter(|v| !v.is_empty()),
                "state" => owner.state = value,
                "control" => owner.control = value == "1",
                _ => owner.ack = Some(value),
            }
        }
        Ok(owner)
    }

    /// Läuft oder wartet auf das Fortsetzen.
    fn accepts(&self) -> bool {
        self.state == CrawlState::Running.as_str() || self.waiting()
    }

    fn waiting(&self) -> bool {
        self.pid.is_some() && self.control && self.state == CrawlState::Paused.as_str()
    }
}

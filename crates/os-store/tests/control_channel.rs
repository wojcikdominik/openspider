//! Steuerkanal für fremde Crawls (OUT-286): Erreichbarkeit, Anforderung, Quittung, Ablauf und Freigabe.
#[path = "../../../tests/hilfen/fremder_besitzer.rs"]
mod besitzer;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use besitzer::{occupy, Owner, FOREIGN_PID};
use os_model::{
    Clock, CrawlConfig, CrawlMode, CrawlState, IdSource, ManualClock, SeededIds, Timestamp,
};
use os_store::control::{self, ControlError, Inbox, Request, Tick};
use os_store::{CrawlFile, CrawlInit, OpenMode, StorageProfile};

struct World {
    dir: tempfile::TempDir,
    path: PathBuf,
    clock: Arc<ManualClock>,
}

impl World {
    fn new(state: &str, control: bool) -> World {
        let dir = tempfile::tempdir().unwrap();
        let start = Timestamp::from_unix_millis(1_800_000_000_000);
        let id = SeededIds::new(1).new_crawl_id(start);
        let path = dir.path().join(format!("{id}.ospider"));
        let init = CrawlInit {
            crawl_id: id,
            mode: CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: String::new(),
            name: "control".into(),
            config: CrawlConfig::default(),
            created_at: start,
        };
        drop(CrawlFile::create(&path, &init, StorageProfile::Balanced).unwrap());
        let clock = Arc::new(ManualClock::new(start));
        occupy(&path, state, control, clock.as_ref());
        World { dir, path, clock }
    }
    fn file(&self) -> CrawlFile {
        CrawlFile::open(&self.path, OpenMode::ReadWrite).unwrap()
    }
    fn order(&self) -> PathBuf {
        control::path_for(&self.path, &self.file().meta().unwrap().crawl_id)
    }
    fn inbox(&self, pid: u32) -> Inbox {
        Inbox::new(&self.path, &self.file().meta().unwrap().crawl_id, pid)
    }
    fn meta(&self, key: &str) -> Option<String> {
        self.file().get_meta(key).unwrap().filter(|v| !v.is_empty())
    }
    fn send(&self, request: Request) -> Result<String, ControlError> {
        control::send(&self.path, request, self.clock.now())
    }
    fn control_files(&self) -> usize {
        std::fs::read_dir(self.dir.path())
            .unwrap()
            .filter(|e| {
                let name = e.as_ref().unwrap().file_name();
                name.to_string_lossy().contains(".control")
            })
            .count()
    }
}

// spec: OUT-286
#[test]
fn only_a_foreign_owner_with_the_capability_and_a_fresh_heartbeat_gets_an_order() {
    // Ältere Version ohne `control`.
    let old = World::new("Running", false);
    assert!(matches!(
        old.send(Request::Pause),
        Err(ControlError::Unreachable)
    ));
    assert_eq!(old.control_files(), 0);

    let w = World::new("Running", true);
    w.clock.advance(Duration::from_millis(5_000));
    w.send(Request::Pause).unwrap();
    std::fs::remove_file(w.order()).unwrap();
    w.clock.advance(Duration::from_millis(1));
    assert!(matches!(
        w.send(Request::Pause),
        Err(ControlError::Unreachable)
    ));
    assert_eq!(w.control_files(), 0);

    // Der eigene Prozess steuert seine Crawls selbst.
    let own = World::new("Running", true);
    own.file()
        .set_meta("owner_pid", &std::process::id().to_string())
        .unwrap();
    assert!(matches!(
        own.send(Request::Pause),
        Err(ControlError::Unreachable)
    ));

    // Der Zustand passt nicht zur Anforderung.
    let paused = World::new("Paused", true);
    assert!(matches!(
        paused.send(Request::Pause),
        Err(ControlError::WrongState(CrawlState::Paused))
    ));
    assert_eq!(paused.control_files() + own.control_files(), 0);
}

// spec: OUT-286
#[test]
fn an_order_is_private_carried_out_once_and_acknowledged() {
    let w = World::new("Running", true);
    let request_id = w.send(Request::Pause).unwrap();
    let text = std::fs::read_to_string(w.order()).unwrap();
    let order: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(order["request"], "pause");
    assert_eq!(order["request_id"], request_id.as_str());
    let until = w.clock.now().plus(Duration::from_secs(10)).to_db();
    assert_eq!(order["valid_until"], until.as_str());
    #[cfg(unix)]
    {
        let mode = std::fs::metadata(w.order()).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::mode(&mode.permissions());
        assert_eq!(mode & 0o777, 0o600);
    }
    // Nur der eingetragene Besitzer holt sie ab.
    let (file, now) = (w.file(), w.clock.now());
    assert_eq!(w.inbox(7).tick(file.conn(), now).unwrap(), Tick::Idle);
    assert!(w.order().exists());

    let mut inbox = w.inbox(FOREIGN_PID);
    let first = inbox.tick(file.conn(), now).unwrap();
    assert_eq!(first, Tick::Request(Request::Pause));
    assert_eq!(w.meta("control_ack"), Some(request_id));
    assert_eq!(w.control_files(), 0);
    // Dieselbe Anforderung noch einmal (z. B. nach einem Absturz zwischen Quittung und Löschen).
    std::fs::write(w.order(), text).unwrap();
    assert_eq!(inbox.tick(file.conn(), now).unwrap(), Tick::Idle);
    assert_eq!(w.control_files(), 0);
}

// spec: OUT-286
#[test]
fn expired_and_unreadable_orders_are_deleted_without_being_carried_out() {
    let w = World::new("Running", true);
    let file = w.file();
    let mut inbox = w.inbox(FOREIGN_PID);
    w.send(Request::Pause).unwrap();
    w.clock.advance(Duration::from_millis(10_001));
    assert_eq!(inbox.tick(file.conn(), w.clock.now()).unwrap(), Tick::Idle);
    assert_eq!(w.control_files(), 0);
    for text in [
        "",
        "{",
        r#"{"request":"stop","request_id":"a","valid_until":"2099-01-01T00:00:00.000Z"}"#,
    ] {
        std::fs::write(w.order(), text).unwrap();
        assert_eq!(inbox.tick(file.conn(), w.clock.now()).unwrap(), Tick::Idle);
        assert_eq!(w.control_files(), 0, "{text}");
    }
    assert_eq!(w.meta("control_ack"), None);
}

// spec: OUT-286
#[cfg(unix)]
#[test]
fn a_link_in_place_of_the_order_is_removed_and_its_target_stays() {
    let w = World::new("Running", true);
    let target = w.dir.path().join("elsewhere.json");
    std::fs::write(
        &target,
        r#"{"request":"pause","request_id":"a","valid_until":"2099-01-01T00:00:00.000Z"}"#,
    )
    .unwrap();
    std::os::unix::fs::symlink(&target, w.order()).unwrap();
    let tick = w.inbox(FOREIGN_PID).tick(w.file().conn(), w.clock.now());
    assert_eq!(tick.unwrap(), Tick::Idle);
    assert!(std::fs::symlink_metadata(w.order()).is_err());
    assert!(target.exists());
}

fn wait(path: &Path, request: Request, clock: &ManualClock) -> Result<(), ControlError> {
    control::send_and_wait(path, request, clock)
}

// spec: OUT-286
#[test]
fn the_sender_waits_for_the_answer_and_takes_an_unanswered_order_back() {
    let w = World::new("Running", true);
    let owner = Owner::start(&w.path, w.clock.clone());
    wait(&w.path, Request::Pause, &w.clock).unwrap();
    while w.meta("state").as_deref() != Some("Paused") {
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(owner);
    let silent = wait(&w.path, Request::Resume, &w.clock).unwrap_err();
    assert!(matches!(silent, ControlError::NoAnswer), "{silent}");
    assert_eq!(silent.to_string(), "Keine Antwort vom Besitzerprozess");
    assert_eq!(w.control_files(), 0);
}

// spec: OUT-286
// spec: CRAWL-126
#[test]
fn a_crawl_that_ends_while_the_pause_is_requested_counts_as_answered() {
    let w = World::new("Running", true);
    let (path, clock) = (w.path.clone(), w.clock.clone());
    let sender = std::thread::spawn(move || wait(&path, Request::Pause, &clock));
    while w.control_files() == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    w.file().set_meta("state", "Completed").unwrap();
    sender.join().unwrap().unwrap();
}

// spec: OUT-286
// spec: CRAWL-125
#[test]
fn a_waiting_owner_keeps_the_heartbeat_and_leaves_an_ordinary_paused_crawl_behind() {
    let w = World::new("Paused", true);
    let file = w.file();
    let mut inbox = w.inbox(FOREIGN_PID);
    w.clock.advance(Duration::from_secs(8));
    inbox.tick(file.conn(), w.clock.now()).unwrap();
    assert_eq!(w.meta("heartbeat_at"), Some(w.clock.now().to_db()));
    assert!(inbox.waits(file.conn()).unwrap());
    // Das Ende eines KI-Laufs im selben Prozess gibt den wartenden Crawl nicht frei.
    assert!(!os_store::owner::release(file.conn(), FOREIGN_PID, w.clock.now()).unwrap());
    assert_eq!(w.meta("owner_pid"), Some(FOREIGN_PID.to_string()));

    inbox.close(file.conn(), w.clock.now()).unwrap();
    assert_eq!(w.meta("owner_pid"), None);
    assert_eq!(w.meta("control"), None);
    assert_eq!(w.meta("state").as_deref(), Some("Paused"));
}

// spec: OUT-286
#[test]
fn an_owner_that_was_replaced_neither_writes_nor_releases() {
    let w = World::new("Running", true);
    let file = w.file();
    let mut inbox = w.inbox(FOREIGN_PID);
    assert_eq!(inbox.tick(file.conn(), w.clock.now()).unwrap(), Tick::Idle);
    file.set_meta("owner_pid", "7").unwrap();
    assert_eq!(
        inbox.tick(file.conn(), w.clock.now()).unwrap(),
        Tick::Released
    );
    inbox.close(file.conn(), w.clock.now()).unwrap();
    assert_eq!(w.meta("owner_pid").as_deref(), Some("7"));
    assert_eq!(w.meta("control").as_deref(), Some("1"));
}

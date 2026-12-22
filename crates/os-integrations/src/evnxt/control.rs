//! Steuerung und Anzeige eines Vorgangs: Phase, Fortschritt, Abbruch, `angehalten` (CLOUD-012).
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use os_model::{CancelToken, Clock, Timestamp};
use os_store::share::{Finding, ShareProgress};
use tokio::sync::Notify;

use crate::BoxFuture;

/// Kleinster gemeldeter Fortschritt in Bytes.
const REPORT_STEP: u64 = 256 * 1024;

/// Uhr des Ablaufs. Jede Wartezeit läuft über sie, damit Tests ohne echtes Warten auskommen.
pub trait FlowClock: Clock {
    /// Wartet `duration`.
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()>;
}

/// Echte Uhr.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemFlowClock;

impl Clock for SystemFlowClock {
    fn now(&self) -> Timestamp {
        os_model::SystemClock.now()
    }
    fn monotonic(&self) -> Duration {
        os_model::SystemClock.monotonic()
    }
}

impl FlowClock for SystemFlowClock {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        Box::pin(tokio::time::sleep(duration))
    }
}

/// Phase eines Vorgangs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Phase {
    /// Konto, Rechte, Kontingent, Speicherplatz.
    #[default]
    Preflight,
    /// Bereinigte Kopie mit Nachweis.
    Copy,
    /// Inhaltskennung, Packen, Prüfsumme.
    Checksum,
    /// Anmeldung.
    Announce,
    /// Übertragung der Teile.
    Transfer,
    /// Abschluss.
    Complete,
}

/// Warum ein Vorgang angehalten ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HaltReason {
    /// Keine Verbindung.
    Connection,
    /// Drosselung.
    Throttled,
    /// Fehler des Dienstes (5xx).
    ServiceError,
    /// Der Dienst ist abgeschaltet (404 auf F1).
    ServiceOff,
    /// Schlüssel ungültig oder widerrufen.
    KeyInvalid,
    /// Dem Schlüssel fehlt das Recht zum Senden.
    ScopeMissing,
}

/// Zustand `angehalten`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Halt {
    /// Grund.
    pub reason: HaltReason,
    /// Nächster Versuch; `None`: erst nach neuem Verbinden mit demselben Konto.
    pub until: Option<Timestamp>,
}

/// Anzeige eines Vorgangs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SendStatus {
    /// Phase.
    pub phase: Phase,
    /// Erledigte Bytes der Phase.
    pub done_bytes: u64,
    /// Gesamtzahl, soweit bekannt.
    pub total_bytes: Option<u64>,
    /// `angehalten`; der Vorgang versucht es zu diesem Zeitpunkt oder nach [`Control::retry_now`] erneut.
    pub halted: Option<Halt>,
    /// Wartet auf eine andere Übertragung des Kontos oder eine belegte Crawl-Datei.
    pub waiting: bool,
    /// Offene Rückfrage zu Cookie-Werten im Quelltext; Antwort mit [`Control::answer`].
    pub question: Vec<Finding>,
}

type Observer = Box<dyn Fn(&SendStatus) + Send + Sync>;

struct Inner {
    cancel: CancelToken,
    cancelled: Notify,
    retry: Notify,
    answered: Notify,
    answer: Mutex<Option<bool>>,
    /// Anzeige und zuletzt gemeldete Bytes.
    status: Mutex<(SendStatus, u64)>,
    observer: Observer,
}

/// Griff für einen Vorgang; Kopien teilen ihn. Für jeden Vorgang ein neuer.
#[derive(Clone)]
pub struct Control(Arc<Inner>);

impl Default for Control {
    fn default() -> Self {
        Self::new(|_| {})
    }
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("status", &self.status())
            .field("cancelled", &self.is_cancelled())
            .finish_non_exhaustive()
    }
}

impl Control {
    /// `observer` erhält jede Änderung der Anzeige, auch aus Hilfsthreads; er darf nicht blockieren.
    pub fn new(observer: impl Fn(&SendStatus) + Send + Sync + 'static) -> Self {
        Self(Arc::new(Inner {
            cancel: CancelToken::new(),
            cancelled: Notify::new(),
            retry: Notify::new(),
            answered: Notify::new(),
            answer: Mutex::default(),
            status: Mutex::default(),
            observer: Box::new(observer),
        }))
    }

    /// Aktuelle Anzeige.
    pub fn status(&self) -> SendStatus {
        self.lock().0.clone()
    }

    /// Abbruch durch den Nutzer; wirkt in jeder Phase. Der Vorgang räumt auf und endet dann.
    pub fn cancel(&self) {
        self.0.cancel.cancel();
        self.0.cancelled.notify_waiters();
    }

    /// Ob abgebrochen wurde.
    pub fn is_cancelled(&self) -> bool {
        self.0.cancel.is_cancelled()
    }

    /// „Jetzt fortsetzen“: beendet die Wartezeit eines angehaltenen Vorgangs.
    pub fn retry_now(&self) {
        self.0.retry.notify_waiters();
    }

    /// Antwort auf [`SendStatus::question`].
    pub fn answer(&self, send: bool) {
        *self.0.answer.lock().unwrap_or_else(|p| p.into_inner()) = Some(send);
        self.0.answered.notify_waiters();
    }

    pub(super) async fn cancelled(&self) {
        wait(&self.0.cancelled, || self.is_cancelled().then_some(())).await;
    }

    pub(super) fn retry_requested(&self) -> impl Future<Output = ()> + '_ {
        self.0.retry.notified()
    }

    pub(super) async fn ask(&self, question: Vec<Finding>) -> bool {
        *self.0.answer.lock().unwrap_or_else(|p| p.into_inner()) = None;
        self.update(|s| s.question = question);
        let answer = wait(&self.0.answered, || {
            *self.0.answer.lock().unwrap_or_else(|p| p.into_inner())
        })
        .await;
        self.update(|s| s.question = Vec::new());
        answer
    }

    pub(super) fn update(&self, change: impl FnOnce(&mut SendStatus)) {
        let snapshot = {
            let mut guard = self.lock();
            let before = guard.0.clone();
            change(&mut guard.0);
            if guard.0 == before {
                return;
            }
            guard.1 = guard.0.done_bytes;
            guard.0.clone()
        };
        (self.0.observer)(&snapshot);
    }

    /// Beginn eines Vorgangs; wird immer gemeldet.
    pub(super) fn begin(&self) {
        let snapshot = {
            let mut guard = self.lock();
            *guard = Default::default();
            guard.0.clone()
        };
        (self.0.observer)(&snapshot);
    }

    pub(super) fn phase(&self, phase: Phase) {
        self.update(|s| {
            if s.phase != phase {
                *s = SendStatus {
                    phase,
                    halted: s.halted,
                    ..SendStatus::default()
                };
            }
        });
    }

    /// Fortschritt; kleine Schritte werden gehalten, aber nicht gemeldet.
    pub(super) fn bytes(&self, done: u64, total: Option<u64>) {
        let snapshot = {
            let mut guard = self.lock();
            guard.0.done_bytes = done;
            guard.0.total_bytes = total;
            if Some(done) != total && done.abs_diff(guard.1) < REPORT_STEP {
                return;
            }
            guard.1 = done;
            guard.0.clone()
        };
        (self.0.observer)(&snapshot);
    }

    pub(super) fn build_progress(&self, p: ShareProgress) {
        use os_store::share::Phase as Build;
        self.phase(match p.phase {
            Build::Fingerprint | Build::Pack => Phase::Checksum,
            _ => Phase::Copy,
        });
        self.bytes(p.done_bytes, p.total_bytes);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (SendStatus, u64)> {
        self.0.status.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Wartet, bis `ready` einen Wert liefert; geprüft wird nach der Anmeldung am `Notify`, damit kein Signal verloren geht.
async fn wait<T>(notify: &Notify, ready: impl Fn() -> Option<T>) -> T {
    loop {
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if let Some(value) = ready() {
            return value;
        }
        notified.await;
    }
}

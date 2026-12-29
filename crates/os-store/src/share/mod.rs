//! Bereinigte Kopie einer Crawl-Datei für den Versand an evnxt (12 CLOUD-011, Inhaltskennung aus CLOUD-014, Erkennung aus
//! CLOUD-018). Nur Bibliothek: kein Netz, keine Oberfläche; den Ablauf führt `os-integrations`.
//!
//! * [`assess`] sagt, ob ein Crawl sendbar ist, und sonst warum nicht.
//! * [`build_copy`] baut die Kopie in der Reihenfolge der Spec: Schnappschuss, Migration, Bereinigung nach Positivliste,
//!   Neuaufbau der Datei, Nachweis an der fertigen Datei, Inhaltskennung, Packen mit zstd, Größe und SHA-256. Das Original wird nur gelesen.
//!
//! **Zwischendateien** liegen neben dem Ziel (`<ziel>.snapshot`, `<ziel>.cookies`, `<ziel>.part`, `<ziel>.packing`) und verschwinden bei jedem
//! Ausgang; unter dem Zielnamen erscheint nur eine fertige, nachgewiesene Datei. Nach einem harten Prozessende räumt sie
//! der nächste Bau mit demselben Ziel oder der Aufrufer auf (CLOUD-012). Je Ziel darf nur ein Bau laufen.
//!
//! **Speicher:** Nichts wird im Ganzen geladen; begrenzt sind der SQLite-Cache, die Suchmuster ([`needles`]) und je Zeile
//! ein komprimierter Quelltext. Dekomprimiert wird im Strom mit Obergrenze ([`body::MAX_BODY_BYTES`]).
//!
//! **Geheimnisse:** Weder Fehler noch `Debug`-Ausgaben nennen einen gesuchten Wert, nur Tabelle, Spalte und Anzahl.

mod assess;
mod body;
mod clean;
mod fingerprint;
mod needles;
mod pack;
mod proof;
mod userinfo;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use os_model::{CancelToken, Clock};
use rusqlite::{Connection, OpenFlags};

pub use assess::{assess, crawled_with_login, Assessment, NotSendable};
pub use clean::{
    shareable_config, CLEARED_COLUMNS, CONTENT_COLUMNS, FETCH_COLUMNS, RESPONSE_HEADERS,
    SHARED_TABLES,
};

use crate::error::StoreError;
use crate::schema::{self, Migration, MIGRATIONS};

/// Kennung des Standardumfangs (CLOUD-011).
pub const SCOPE: &str = "evnxt";

/// Version der Bereinigungsregeln; geht in die Inhaltskennung ein (CLOUD-014). Jede Änderung an Positivliste, Header-Liste
/// oder Konfigurationsregel erhöht sie. 2: keine Inhalte fremder Hosts
/// (robots.txt, Header außer der Länge, Quelltext, Inhaltsfelder, eigene Links und Canonicals).
/// 3: Zugangsdaten in Antwort-Headern und robots.txt ersetzt. 4: auch bei gemischter Kodierung; Belege des Fallenwächters.
/// 5: ohne Linktabelle; Zugangsdaten in Linkzielen verweigern das Senden weiterhin.
pub const RULES_VERSION: u32 = 5;

/// Seitencache der Arbeitsverbindungen in KiB (negativ = KiB, wie `PRAGMA cache_size`).
const CACHE_KIB: i64 = -65_536;

/// Abschnitt des Baus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Konsistenter Schnappschuss des Originals.
    Snapshot,
    /// Schnappschuss auf das aktuelle Schema bringen (nur bei älteren Dateien).
    Migrate,
    /// Bereinigung nach Positivliste.
    Clean,
    /// Neuaufbau der Datei ohne freie Seiten.
    Rebuild,
    /// Nachweis an der fertigen Datei.
    Verify,
    /// Inhaltskennung der fertigen Datei.
    Fingerprint,
    /// Packen mit zstd; Größe und SHA-256 der gepackten Datei entstehen dabei.
    Pack,
}

/// Fortschritt; kommt auch aus einem Hilfsthread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareProgress {
    /// Laufender Abschnitt.
    pub phase: Phase,
    /// Erledigte Bytes dieses Abschnitts (bei `Migrate` und `Clean` 0). Beim Nachweis und
    /// bei der Kennung zählen die gelesenen Inhalte.
    pub done_bytes: u64,
    /// Gesamtzahl der Bytes, soweit bekannt. Beim Neuaufbau eine Obergrenze: Die fertige Datei ist meist kleiner.
    pub total_bytes: Option<u64>,
}

/// Ein bekanntes Geheimnis, nach dem die Kopie durchsucht wird. `Debug` zeigt nur die Bezeichnung.
#[derive(Clone, PartialEq, Eq)]
pub struct KnownSecret {
    label: String,
    value: String,
    username: Option<String>,
}

impl KnownSecret {
    /// `label` benennt die Herkunft für die Meldung (z. B. die Integration) und darf selbst kein Geheimnis sein.
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        KnownSecret {
            label: label.into(),
            value: value.into(),
            username: None,
        }
    }

    /// Kennwort einer Basic-Anmeldung; gesucht wird zusätzlich `user:pass` in Base64.
    pub fn basic(
        label: impl Into<String>,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        KnownSecret {
            username: Some(username.into()),
            ..Self::new(label, password)
        }
    }

    /// Bezeichnung.
    pub fn label(&self) -> &str {
        &self.label
    }
}

impl fmt::Debug for KnownSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KnownSecret")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// Art eines Funds.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum FindingKind {
    /// Zugangsdaten in einer Adresse (`user@` oder `user:pass@`) oder in einer zweiten Adresse in ihrem Pfad oder ihrer Abfrage. In Antwort-Headern und robots.txt ersetzt sie die Bereinigung.
    Userinfo {
        /// Eine Seite, die auf die betroffene Adresse weiterleitet oder verlinkt; Zugangsdaten in ihrer eigenen Adresse sind
        /// ersetzt.
        source: Option<String>,
    },
    /// Ein bekanntes Geheimnis, benannt nach [`KnownSecret::label`].
    Secret {
        /// Bezeichnung der Herkunft.
        label: String,
    },
    /// Ein Cookie-Wert der gecrawlten Website.
    SiteCookie,
    /// Der Wert eines eigenen Request-Headers, der weder nach Namen noch nach Form Zugangsdaten trägt.
    OwnHeader {
        /// Name des Headers.
        name: String,
    },
}

/// Fundstelle; nennt nie den Wert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Art.
    pub kind: FindingKind,
    /// Tabelle.
    pub table: String,
    /// Spalte.
    pub column: String,
    /// Betroffene Zeilen.
    pub count: u64,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            FindingKind::Userinfo { source: None } => f.write_str("Zugangsdaten in Adressen")?,
            FindingKind::Userinfo {
                source: Some(source),
            } => write!(f, "Zugangsdaten in Adressen (Verweis von {source})")?,
            FindingKind::Secret { label } => write!(f, "bekanntes Geheimnis ({label})")?,
            FindingKind::SiteCookie => f.write_str("Cookie-Wert der Website")?,
            FindingKind::OwnHeader { name } => {
                write!(f, "Wert des eigenen Request-Headers {name}")?
            }
        }
        write!(f, ": {}.{}, Anzahl {}", self.table, self.column, self.count)
    }
}

fn join(findings: &[Finding]) -> String {
    findings
        .iter()
        .map(Finding::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Warum keine Kopie entstanden ist. Nach jedem Fehler liegt keine Zwischendatei mehr da.
#[derive(Debug, thiserror::Error)]
pub enum ShareError {
    /// Der Crawl ist nicht sendbar (CLOUD-010, CLOUD-018).
    #[error("Crawl ist nicht sendbar: {0}")]
    NotSendable(NotSendable),
    /// Durch den Aufrufer abgebrochen.
    #[error("abgebrochen")]
    Cancelled,
    /// Ein anderer Vorgang führt oder schreibt die Crawl-Datei.
    #[error("Crawl-Datei ist belegt")]
    Busy,
    /// Der Speicherplatz im Zielordner reicht nicht.
    #[error("Speicherplatz reicht nicht")]
    DiskFull,
    /// Die eingebettete Konfiguration fehlt oder ist nicht lesbar (ohne Ausschnitt, sie kann Geheimnisse enthalten).
    #[error("Konfiguration der Crawl-Datei ist nicht lesbar")]
    ConfigUnreadable,
    /// Ein gespeicherter Quelltext lässt sich nicht prüfen (beschädigt, unbekannte Kompression oder über der Obergrenze).
    #[error("gespeicherter Quelltext nicht prüfbar (URL {url_id}): {reason}")]
    SourceUnreadable {
        /// `urls.id` der Seite.
        url_id: i64,
        /// Grund.
        reason: &'static str,
    },
    /// Der Nachweis hat Zugangsdaten gefunden; Senden verweigert.
    #[error("Senden verweigert: {}", join(.0))]
    Refused(Vec<Finding>),
    /// Die fertige Kopie entspricht nicht der Positivliste (Programmfehler).
    #[error("Nachweis fehlgeschlagen: {table}: {reason}")]
    Structure {
        /// Tabelle.
        table: String,
        /// Grund.
        reason: &'static str,
    },
    /// Datei- oder Datenbankfehler (fehlt, keine Crawl-Datei, beschädigt, neuere Version …).
    #[error(transparent)]
    Store(StoreError),
}

impl From<rusqlite::Error> for ShareError {
    fn from(e: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode;
        match e.sqlite_error_code() {
            Some(ErrorCode::DiskFull) => ShareError::DiskFull,
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => ShareError::Busy,
            // Unterbrochen wird nur bei Abbruch.
            Some(ErrorCode::OperationInterrupted) => ShareError::Cancelled,
            _ => ShareError::Store(StoreError::Sqlite(e)),
        }
    }
}

impl From<StoreError> for ShareError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Sqlite(e) => e.into(),
            StoreError::Io { source, .. } if source.kind() == std::io::ErrorKind::StorageFull => {
                ShareError::DiskFull
            }
            // Der Text eines Konfigurationsfehlers zitiert die Zeile.
            StoreError::Model(_) | StoreError::MissingConfig => ShareError::ConfigUnreadable,
            other => ShareError::Store(other),
        }
    }
}

/// Auftrag für [`build_copy`].
pub struct CopyRequest<'a> {
    /// Crawl-Datei; wird nur gelesen.
    pub source: &'a Path,
    /// Ziel der fertigen Kopie; darf nicht existieren. Der Ordner braucht kurz Platz für zwei Dateien der Originalgröße.
    pub dest: &'a Path,
    /// Bekannte Geheimnisse. Die Werte der eigenen Request-Header des Crawls kommen aus seiner Konfiguration dazu.
    pub secrets: &'a [KnownSecret],
    /// Abbruch, jederzeit und aus jedem Thread.
    pub cancel: &'a CancelToken,
    /// Uhr für „läuft noch“ (CRAWL-125).
    pub clock: &'a dyn Clock,
    /// Fortschritt.
    pub progress: &'a (dyn Fn(ShareProgress) + Sync),
}

/// Fertige, nachgewiesene und gepackte Kopie (ein zstd-Frame). Die Datei gehört dem Aufrufer; er löscht sie nach der Übertragung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedCopy {
    /// Pfad (= [`CopyRequest::dest`]).
    pub path: PathBuf,
    /// Größe der gepackten Datei in Bytes.
    pub size_bytes: u64,
    /// SHA-256 der gepackten Datei (hex, Kleinbuchstaben).
    pub sha256: String,
    /// Größe der entpackten Crawl-Datei in Bytes.
    pub unpacked_bytes: u64,
    /// Inhaltskennung (CLOUD-014; hex, Kleinbuchstaben).
    pub content_sha256: String,
    /// `q_manifest` der Kopie (Schlüssel aufsteigend), für die Anmeldung beim Dienst.
    pub manifest: Vec<(String, Option<String>)>,
    /// Der Crawl lief mit Anmeldung (Basic, Formular-Login oder Auth-Profil).
    pub with_login: bool,
    /// Funde, mit denen nur nach eigener Bestätigung gesendet wird: Cookie-Werte der Website bei einem Crawl ohne Anmeldung
    /// ([`FindingKind::SiteCookie`]) und Werte harmloser eigener Request-Header ([`FindingKind::OwnHeader`]).
    pub needs_confirmation: Vec<Finding>,
}

/// Baut die bereinigte Kopie (CLOUD-011).
pub fn build_copy(request: &CopyRequest<'_>) -> Result<PreparedCopy, ShareError> {
    build_copy_with(request, MIGRATIONS)
}

/// Wie [`build_copy`] mit eigener Migrationsliste (Test: eine neue Tabelle ist in der Kopie leer).
pub fn build_copy_with(
    request: &CopyRequest<'_>,
    migrations: &[Migration],
) -> Result<PreparedCopy, ShareError> {
    let ctx = Ctx { request };
    ctx.check()?;
    if request.dest.exists() {
        return Err(StoreError::AlreadyExists(request.dest.to_path_buf()).into());
    }
    let latest = schema::latest_version(migrations);
    assess::require_sendable(assess::assess_source(
        request.source,
        request.clock,
        latest,
    )?)?;

    // Vor den Verbindungen angelegt, also nach ihnen verworfen: Windows löscht keine offenen Dateien.
    let work = WorkFiles::new(request.dest);

    ctx.copy(Phase::Snapshot, request.source, &work.snapshot)?;
    let origin = {
        let mut conn = open_work(&work.snapshot)?;
        // Zwischen Vorprüfung und Schnappschuss kann sich das Original geändert haben.
        assess::require_sendable(assess::assess_conn(&conn, request.clock.now(), latest)?)?;
        let found = schema::user_version(&conn)?;
        if found < latest {
            ctx.report(Phase::Migrate, 0, None);
            let guard = conn.get_interrupt_handle();
            ctx.interruptible(guard, || clean::migrate(&mut conn, found, migrations))?;
        }
        ctx.report(Phase::Clean, 0, None);
        let guard = conn.get_interrupt_handle();
        ctx.interruptible(guard, || clean::clean(&conn, &work.cookies, &ctx))?
    };

    ctx.copy(Phase::Rebuild, &work.snapshot, &work.part)?;
    remove_file(&work.snapshot);

    let (needs_confirmation, content_sha256, manifest) = {
        let conn = crate::open::open_sqlite_immutable(&work.part)?;
        conn.pragma_update(None, "cache_size", CACHE_KIB)?;
        let cookies = crate::open::open_sqlite_immutable(&work.cookies)?;
        let guard = conn.get_interrupt_handle();
        ctx.interruptible(guard, || {
            let findings = proof::prove(&conn, &cookies, &origin, &ctx)?;
            let content = fingerprint::content_sha256(&conn, &ctx)?;
            Ok((findings, content, crate::read_api::manifest(&conn)?))
        })?
    };
    remove_file(&work.cookies);
    let packed = pack::pack(&work.part, &work.packing, &ctx)?;
    ctx.check()?;
    std::fs::rename(&work.packing, request.dest).map_err(|e| StoreError::io(request.dest, e))?;
    Ok(PreparedCopy {
        path: request.dest.to_path_buf(),
        size_bytes: packed.size_bytes,
        sha256: packed.sha256,
        unpacked_bytes: packed.unpacked_bytes,
        content_sha256,
        manifest,
        with_login: origin.with_login,
        needs_confirmation,
    })
}

/// Arbeitsverbindung auf den Schnappschuss. Ohne Journal: Schlägt ein Schritt fehl, wird die Datei verworfen.
fn open_work(path: &Path) -> Result<Connection, ShareError> {
    // `CREATE` gilt auch für `ATTACH` (Ablage der Cookie-Werte).
    let conn = crate::open::open_sqlite(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    crate::collation::ensure(&conn)?;
    conn.pragma_update_and_check(None, "journal_mode", "OFF", |_| Ok(()))?;
    conn.pragma_update(None, "synchronous", "OFF")?;
    conn.pragma_update(None, "cache_size", CACHE_KIB)?;
    Ok(conn)
}

/// Abbruch und Fortschritt eines Baus.
struct Ctx<'a> {
    request: &'a CopyRequest<'a>,
}

impl Ctx<'_> {
    fn check(&self) -> Result<(), ShareError> {
        if self.request.cancel.is_cancelled() {
            Err(ShareError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn report(&self, phase: Phase, done_bytes: u64, total_bytes: Option<u64>) {
        (self.request.progress)(ShareProgress {
            phase,
            done_bytes,
            total_bytes,
        });
    }

    /// Abbruchprüfung je Zeile; Fortschritt höchstens alle 4 MiB.
    fn step(&self, phase: Phase, bytes: u64, reported: &mut u64) -> Result<(), ShareError> {
        if bytes - *reported >= 4 << 20 {
            *reported = bytes;
            self.report(phase, bytes, None);
        }
        self.check()
    }

    /// Eigenständige, neu aufgebaute Kopie über `VACUUM INTO`.
    fn copy(&self, phase: Phase, src: &Path, dest: &Path) -> Result<(), ShareError> {
        crate::registry::copy_snapshot(src, dest, &|done, total| {
            self.report(phase, done, Some(total));
            !self.request.cancel.is_cancelled()
        })?;
        self.check()
    }

    /// Führt `work` aus; ein Hilfsthread unterbricht bei Abbruch auch eine lange SQL-Anweisung. Er wiederholt das, bis `work`
    /// endet: Ein Aufruf zwischen zwei Anweisungen bliebe wirkungslos.
    fn interruptible<T>(
        &self,
        handle: rusqlite::InterruptHandle,
        work: impl FnOnce() -> Result<T, ShareError>,
    ) -> Result<T, ShareError> {
        let done = AtomicBool::new(false);
        let result = std::thread::scope(|scope| {
            let watcher = scope.spawn(|| {
                while !done.load(Ordering::Acquire) {
                    if self.request.cancel.is_cancelled() {
                        handle.interrupt();
                    }
                    std::thread::park_timeout(Duration::from_millis(20));
                }
            });
            // Auch bei einer Panik in `work` endet der Hilfsthread, sonst wartete der Bereich ewig.
            let _stop = OnDrop(|| {
                done.store(true, Ordering::Release);
                watcher.thread().unpark();
            });
            work()
        });
        self.check()?;
        result
    }
}

struct OnDrop<F: FnMut()>(F);

impl<F: FnMut()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Zwischendateien eines Baus; der Drop entfernt sie samt Begleitdateien.
struct WorkFiles {
    snapshot: PathBuf,
    cookies: PathBuf,
    part: PathBuf,
    packing: PathBuf,
}

impl WorkFiles {
    fn new(dest: &Path) -> Self {
        let files = WorkFiles {
            snapshot: with_suffix(dest, ".snapshot"),
            cookies: with_suffix(dest, ".cookies"),
            part: with_suffix(dest, ".part"),
            packing: with_suffix(dest, ".packing"),
        };
        // Reste eines hart beendeten Baus.
        files.remove();
        files
    }

    fn remove(&self) {
        for path in [&self.snapshot, &self.cookies, &self.part, &self.packing] {
            remove_file(path);
        }
    }
}

impl Drop for WorkFiles {
    fn drop(&mut self) {
        self.remove();
    }
}

fn remove_file(path: &Path) {
    for suffix in [
        "",
        "-wal",
        "-shm",
        "-journal",
        ".copying",
        ".copying-journal",
    ] {
        let _ = std::fs::remove_file(with_suffix(path, suffix));
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// SQL-Bezeichner in Anführungszeichen.
fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

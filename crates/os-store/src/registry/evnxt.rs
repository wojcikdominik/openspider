//! Verlauf und Journal der Uploads an evnxt (CLOUD-012, CLOUD-013, CLOUD-014) in `.registry.sqlite`.
//!
//! Die Tabelle liegt in den dauerhaften Verwaltungsdaten, nicht im verwerfbaren Metadaten-Index und nicht in der
//! Crawl-Datei. Der evnxt-Schlüssel gehört nie hierher; kein Typ dieses Moduls hat ein Feld dafür. Je Anmeldung
//! (Wiederholungsschlüssel) gibt es eine Zeile: So bleibt die vorige Auswertung erreichbar, wenn die neue Fassung
//! desselben Crawls scheitert (Abschnitt F, F2). [`EvnxtJournal::history`] fasst sie je Crawl und Website zusammen.
use super::*;
use std::collections::BTreeSet;

use os_model::evnxt::{is_valid_id, FailReason, IdempotencyKey, UploadRequest, UploadState};
use rusqlite::{params, OptionalExtension, Row, Transaction, TransactionBehavior};

mod facts;
pub use facts::{crawl_config, upload_facts, UploadFacts};

/// Migrationen von `.registry.sqlite` (`PRAGMA user_version`). Stand 0 sind Dateien bis 1.1; deren Tabellen `projects`
/// und `locations` legt weiterhin `open_state` an. Neue Schritte nur anhängen und nur additiv: Ältere Programmversionen
/// öffnen dieselbe Datei.
const MIGRATIONS: &[&str] = &["CREATE TABLE evnxt_uploads(
        idempotency_key TEXT PRIMARY KEY,
        crawl_id TEXT NOT NULL,
        account_id TEXT NOT NULL,
        account_name TEXT NOT NULL,
        website_id TEXT NOT NULL,
        website_domain TEXT NOT NULL,
        size_bytes INTEGER NOT NULL,
        sha256 TEXT NOT NULL,
        content_sha256 TEXT NOT NULL,
        request TEXT NOT NULL,
        package_path TEXT,
        upload_id TEXT,
        part_bytes INTEGER,
        expires_at TEXT,
        state TEXT,
        gone INTEGER NOT NULL DEFAULT 0,
        counted INTEGER NOT NULL DEFAULT 0,
        abort_pending INTEGER NOT NULL DEFAULT 0,
        reason TEXT,
        detail TEXT,
        report_url TEXT,
        crawl_deleted INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );
    CREATE INDEX evnxt_uploads_crawl ON evnxt_uploads(crawl_id, created_at);
    CREATE INDEX evnxt_uploads_content ON evnxt_uploads(account_id, website_id, content_sha256);
    CREATE TABLE evnxt_upload_parts(
        idempotency_key TEXT NOT NULL REFERENCES evnxt_uploads(idempotency_key) ON DELETE CASCADE,
        part INTEGER NOT NULL,
        PRIMARY KEY(idempotency_key, part)
    ) WITHOUT ROWID;
    CREATE TABLE evnxt_wishes(
        crawl_id TEXT NOT NULL,
        website_id TEXT NOT NULL,
        requested_at TEXT NOT NULL,
        error_code TEXT,
        PRIMARY KEY(crawl_id, website_id)
    ) WITHOUT ROWID;"];

/// Unerledigt: Es gibt noch eine lokale Kopie oder der Abbruch ist dem Dienst noch nicht gemeldet.
const UNFINISHED: &str = "(package_path IS NOT NULL OR abort_pending = 1)";

const COLUMNS: &str =
    "idempotency_key, account_id, account_name, website_id, website_domain, request, package_path, upload_id, \
     part_bytes, expires_at, state, gone, counted, abort_pending, reason, detail, report_url, created_at, updated_at";

/// Bringt die Verwaltungsdatei auf den aktuellen Stand; ohne Schreibsperre, wenn nichts zu tun ist.
pub(super) fn migrate(conn: &Connection) -> Result<(), StoreError> {
    if schema::user_version(conn)? as usize >= MIGRATIONS.len() {
        return Ok(());
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    // Ein anderer Prozess kann inzwischen migriert haben.
    let from = schema::user_version(&tx)? as usize;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(from) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
    }
    tx.commit()?;
    Ok(())
}

/// Ein Upload im Journal bzw. Verlauf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    /// Wiederholungsschlüssel der Anmeldung; Kennung des Eintrags.
    pub key: IdempotencyKey,
    /// Konto-ID aus F1.
    pub account_id: String,
    /// Kontoname zur Anzeige, bei leerem Namen die Konto-ID.
    pub account_name: String,
    /// Website-ID.
    pub website_id: String,
    /// Domain der Website zur Anzeige.
    pub website_domain: String,
    /// Die Anmeldung mit Crawl-ID, Größe, SHA-256 und Inhaltskennung; für eine Wiederholung unverändert zu senden.
    pub request: UploadRequest,
    /// Lokale, gepackte Kopie; `None`, sobald sie gelöscht ist.
    pub package: Option<PathBuf>,
    /// Kennung des Uploads, sobald angemeldet.
    pub upload_id: Option<String>,
    /// Verbindliche Teilgröße aus F2.
    pub part_bytes: Option<u64>,
    /// Verfall beim Dienst.
    pub expires_at: Option<Timestamp>,
    /// Bestätigte Teile (ab 1).
    pub confirmed_parts: BTreeSet<u32>,
    /// Letzter gemeldeter Zustand; `None` vor der Anmeldung.
    pub state: Option<UploadState>,
    /// Der Dienst kennt den Upload nicht mehr („nicht mehr in evnxt“).
    pub gone: bool,
    /// Ob der Upload aufs Kontingent gezählt wurde.
    pub counted: bool,
    /// Der Abbruch (F6) ist beim nächsten Kontakt nachzuholen.
    pub abort_pending: bool,
    /// Grund des Dienstes bei `failed`.
    pub reason: Option<FailReason>,
    /// Meldung zu „angehalten“ oder „fehlgeschlagen“, ohne Schlüssel.
    pub detail: Option<String>,
    /// Adresse der Auswertung, wie der Dienst sie meldet.
    pub report_url: Option<String>,
    /// Angelegt.
    pub created_at: Timestamp,
    /// Zuletzt geändert.
    pub updated_at: Timestamp,
}

impl JournalEntry {
    /// Neuer Eintrag vor der Anmeldung.
    pub fn new(
        key: IdempotencyKey,
        account: &os_model::evnxt::Account,
        website: &os_model::evnxt::Website,
        request: UploadRequest,
        package: PathBuf,
        now: Timestamp,
    ) -> Self {
        Self {
            key,
            account_id: account.id.clone(),
            account_name: account.display_name().to_string(),
            website_id: website.id.clone(),
            website_domain: website.domain.clone(),
            request,
            package: Some(package),
            upload_id: None,
            part_bytes: None,
            expires_at: None,
            confirmed_parts: BTreeSet::new(),
            state: None,
            gone: false,
            counted: false,
            abort_pending: false,
            reason: None,
            detail: None,
            report_url: None,
            created_at: now,
            updated_at: now,
        }
    }

    /// Kennung des Crawls.
    pub fn crawl_id(&self) -> CrawlId {
        self.request.manifest.crawl_id
    }

    /// Ob es noch eine lokale Kopie gibt oder ein Abbruch zu melden ist.
    pub fn is_unfinished(&self) -> bool {
        self.package.is_some() || self.abort_pending
    }

    /// Ob die Auswertung in evnxt erreichbar ist.
    pub fn is_ready(&self) -> bool {
        !self.gone && self.state == Some(UploadState::Ready)
    }
}

/// „Senden ausstehend“ (CLOUD-015): Der Crawl soll gesendet werden, ist es aber nicht. Gilt auch ohne Journaleintrag, wenn schon
/// die Vorprüfung scheiterte. Höchstens einer je Crawl und Website.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendWish {
    /// Der Crawl.
    pub crawl_id: CrawlId,
    /// ID der Website; war der Dienst noch nie erreichbar, die Angabe des Aufrufs (ID oder Domain).
    pub website_id: String,
    /// Zeitpunkt des Wunsches.
    pub requested_at: Timestamp,
    /// Letzter Fehlercode (`evnxt.error`); `None`, solange kein Versuch zu Ende ging.
    pub error_code: Option<String>,
}

/// Verlauf eines Crawls bei einer Website: ein Eintrag mit dem neuen Stand (CLOUD-013, CLOUD-014).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlHistory {
    /// Jüngster Upload.
    pub current: JournalEntry,
    /// Vorige Fassung, deren Auswertung noch erreichbar ist, solange die jüngste nicht `ready` ist.
    pub previous_ready: Option<JournalEntry>,
}

/// Zugriff auf Verlauf und Journal mit eigener Verbindung; blockiert die Crawl-Verwaltung nicht.
pub struct EvnxtJournal {
    conn: Connection,
}

impl EvnxtJournal {
    /// Öffnet die Verwaltungsdaten unter `root` (App: `paths.crawls`), legt sie bei Bedarf an.
    pub fn open(root: &Path) -> Result<Self, StoreError> {
        std::fs::create_dir_all(root).map_err(|e| StoreError::io(root, e))?;
        Ok(Self {
            conn: super::management::open_state(root)?,
        })
    }

    /// Legt den Eintrag an oder ersetzt ihn vollständig, einschließlich der bestätigten Teile. Wurde der Crawl
    /// inzwischen gelöscht und ist der Upload erledigt, verschwindet der Eintrag. Kennungen, die kein einzelner
    /// Pfadabschnitt sind (`is_valid_id`), werden abgelehnt. Ein übertragener Upload erledigt den Wunsch zu senden, wenn
    /// der nicht jünger ist als der Eintrag: Die Abfrage eines alten Uploads löscht keinen neuen Wunsch.
    pub fn put(&mut self, e: &JournalEntry) -> Result<(), StoreError> {
        if !is_valid_id(&e.website_id) || e.upload_id.as_deref().is_some_and(|id| !is_valid_id(id))
        {
            return Err(StoreError::InvalidInput(
                "Ungültige Kennung von evnxt".into(),
            ));
        }
        let request = serde_json::to_string(&e.request)
            .map_err(|_| StoreError::InvalidInput("Anmeldung nicht serialisierbar".into()))?;
        let key = e.key.to_string();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO evnxt_uploads(idempotency_key, crawl_id, account_id, account_name, website_id, website_domain,
                 size_bytes, sha256, content_sha256, request, package_path, upload_id, part_bytes, expires_at, state,
                 gone, counted, abort_pending, reason, detail, report_url, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23)
             ON CONFLICT(idempotency_key) DO UPDATE SET crawl_id=excluded.crawl_id, account_id=excluded.account_id,
                 account_name=excluded.account_name, website_id=excluded.website_id,
                 website_domain=excluded.website_domain, size_bytes=excluded.size_bytes, sha256=excluded.sha256,
                 content_sha256=excluded.content_sha256, request=excluded.request, package_path=excluded.package_path,
                 upload_id=excluded.upload_id, part_bytes=excluded.part_bytes, expires_at=excluded.expires_at,
                 state=excluded.state, gone=excluded.gone, counted=excluded.counted,
                 abort_pending=excluded.abort_pending, reason=excluded.reason, detail=excluded.detail, report_url=excluded.report_url,
                 created_at=excluded.created_at, updated_at=excluded.updated_at",
            params![
                key,
                e.crawl_id().to_string(),
                e.account_id,
                e.account_name,
                e.website_id,
                e.website_domain,
                to_i64(e.request.size_bytes)?,
                e.request.sha256,
                e.request.content_sha256,
                request,
                e.package.as_ref().map(|p| p.to_string_lossy().into_owned()),
                e.upload_id,
                e.part_bytes.map(to_i64).transpose()?,
                e.expires_at.map(|t| t.to_db()),
                e.state.as_ref().map(UploadState::as_str),
                e.gone,
                e.counted,
                e.abort_pending,
                e.reason.as_ref().map(FailReason::as_str),
                e.detail,
                e.report_url,
                e.created_at.to_db(),
                e.updated_at.to_db(),
            ],
        )?;
        tx.execute(
            "DELETE FROM evnxt_upload_parts WHERE idempotency_key=?1",
            [&key],
        )?;
        {
            let mut insert = tx
                .prepare("INSERT INTO evnxt_upload_parts(idempotency_key, part) VALUES (?1, ?2)")?;
            for part in &e.confirmed_parts {
                insert.execute(params![key, part])?;
            }
        }
        tx.execute(
            &format!(
                "DELETE FROM evnxt_uploads
                 WHERE idempotency_key=?1 AND crawl_deleted=1 AND NOT {UNFINISHED}"
            ),
            [&key],
        )?;
        let sent = |s: &UploadState| s.is_transferred() && *s != UploadState::Failed;
        if e.state.as_ref().is_some_and(sent) {
            tx.execute(
                "DELETE FROM evnxt_wishes WHERE crawl_id=?1 AND requested_at<=?2 AND website_id IN (?3, ?4)",
                params![
                    e.crawl_id().to_string(),
                    e.created_at.to_db(),
                    e.website_id,
                    e.website_domain
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Hält einen bestätigten Teil fest.
    pub fn confirm_part(
        &self,
        key: &IdempotencyKey,
        part: u32,
        now: Timestamp,
    ) -> Result<(), StoreError> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let known = tx.execute(
            "UPDATE evnxt_uploads SET updated_at=?2 WHERE idempotency_key=?1",
            params![key.to_string(), now.to_db()],
        )?;
        if known == 0 {
            return Err(StoreError::InvalidInput("Unbekannter Upload".into()));
        }
        tx.execute(
            "INSERT OR IGNORE INTO evnxt_upload_parts(idempotency_key, part) VALUES (?1, ?2)",
            params![key.to_string(), part],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Eintrag zum Wiederholungsschlüssel.
    pub fn get(&self, key: &IdempotencyKey) -> Result<Option<JournalEntry>, StoreError> {
        Ok(self
            .select("idempotency_key=?1", &[&key.to_string()])?
            .pop())
    }

    /// Alle Uploads eines Crawls an jede Website, jüngster zuerst.
    pub fn for_crawl(&self, crawl: &CrawlId) -> Result<Vec<JournalEntry>, StoreError> {
        self.select("crawl_id=?1", &[&crawl.to_string()])
    }

    /// Alle Uploads eines Crawls an eine Website, jüngster zuerst.
    pub fn for_website(
        &self,
        account_id: &str,
        website_id: &str,
        crawl: &CrawlId,
    ) -> Result<Vec<JournalEntry>, StoreError> {
        self.select(
            "account_id=?1 AND website_id=?2 AND crawl_id=?3",
            &[account_id, website_id, &crawl.to_string()],
        )
    }

    /// Verlauf je Crawl und Website, jüngster Upload zuerst. Derselbe Crawl an zwei Websites steht zweimal darin.
    pub fn history(&self) -> Result<Vec<CrawlHistory>, StoreError> {
        let mut out: Vec<CrawlHistory> = Vec::new();
        let mut index = HashMap::new();
        for e in self.select("crawl_deleted=0", &[])? {
            let target = (e.crawl_id(), e.account_id.clone(), e.website_id.clone());
            match index.get(&target) {
                None => {
                    index.insert(target, out.len());
                    out.push(CrawlHistory {
                        current: e,
                        previous_ready: None,
                    });
                }
                Some(&i) => {
                    let h = &mut out[i];
                    if h.previous_ready.is_none() && !h.current.is_ready() && e.is_ready() {
                        h.previous_ready = Some(e);
                    }
                }
            }
        }
        Ok(out)
    }

    /// Unerledigte Uploads aller Konten (Fortsetzen, Verwerfen, nachzuholende Abbrüche, Aufräumen nach 24 h).
    pub fn unfinished(&self) -> Result<Vec<JournalEntry>, StoreError> {
        self.select(UNFINISHED, &[])
    }

    /// Jüngster übertragener, noch vorhandener Upload mit dieser Inhaltskennung (CLOUD-014).
    pub fn find_content(
        &self,
        account_id: &str,
        website_id: &str,
        content_sha256: &str,
    ) -> Result<Option<JournalEntry>, StoreError> {
        Ok(self
            .select(
                "account_id=?1 AND website_id=?2 AND content_sha256=?3",
                &[account_id, website_id, content_sha256],
            )?
            .into_iter()
            .find(|e| {
                !e.gone
                    && e.state
                        .as_ref()
                        .is_some_and(|s| s.is_transferred() && *s != UploadState::Failed)
            }))
    }

    /// Ob dieser Crawl bei dieser Website schon gezählt wurde; dann sperrt die Vorprüfung des Kontingents nicht
    /// (CLOUD-010). Das Kontingent hängt an der Website (CLOUD-003). Gescheiterte Fassungen zählen nie, auch wenn ihr Eintrag
    /// noch als gezählt markiert ist: Scheitern alle, kommt das Kontingent zurück (Abschnitt F).
    pub fn is_counted(
        &self,
        account_id: &str,
        website_id: &str,
        crawl: &CrawlId,
    ) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM evnxt_uploads
                 WHERE account_id=?1 AND website_id=?2 AND crawl_id=?3 AND counted=1
                   AND state IS NOT 'failed')",
            params![account_id, website_id, crawl.to_string()],
            |r| r.get(0),
        )?)
    }

    /// Entfernt einen Eintrag; ein fehlender ist kein Fehler.
    pub fn remove(&self, key: &IdempotencyKey) -> Result<(), StoreError> {
        self.conn.execute(
            "DELETE FROM evnxt_uploads WHERE idempotency_key=?1",
            [key.to_string()],
        )?;
        Ok(())
    }

    /// Merkt „Senden ausstehend“ vor oder ersetzt den Vermerk zu Crawl und Website.
    pub fn put_wish(&self, wish: &SendWish) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO evnxt_wishes(crawl_id, website_id, requested_at, error_code) VALUES (?1,?2,?3,?4)",
            params![
                wish.crawl_id.to_string(),
                wish.website_id,
                wish.requested_at.to_db(),
                wish.error_code
            ],
        )?;
        Ok(())
    }

    /// Alle Vermerke, jüngster zuerst.
    pub fn wishes(&self) -> Result<Vec<SendWish>, StoreError> {
        let raw = self
            .conn
            .prepare(
                "SELECT crawl_id, website_id, requested_at, error_code FROM evnxt_wishes
                 ORDER BY requested_at DESC, crawl_id DESC, website_id",
            )?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get(1)?,
                    r.get::<_, String>(2)?,
                    r.get(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        raw.into_iter()
            .map(|(crawl_id, website_id, requested_at, error_code)| {
                Ok(SendWish {
                    crawl_id: crawl_id.parse()?,
                    website_id,
                    requested_at: Timestamp::from_db(&requested_at)?,
                    error_code,
                })
            })
            .collect()
    }

    /// Entfernt den Vermerk zu einer Website (gesendet oder verworfen); ein fehlender ist kein Fehler. `website_id` steht so
    /// da, wie der Vermerk sie nennt.
    pub fn remove_wish(&self, crawl: &CrawlId, website_id: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "DELETE FROM evnxt_wishes WHERE crawl_id=?1 AND website_id=?2",
            [crawl.to_string().as_str(), website_id],
        )?;
        Ok(())
    }

    fn select(&self, filter: &str, args: &[&str]) -> Result<Vec<JournalEntry>, StoreError> {
        // Eine Lesetransaktion, damit Einträge und Teile zusammenpassen.
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Deferred)?;
        let raw = tx
            .prepare(&format!(
                "SELECT {COLUMNS} FROM evnxt_uploads WHERE {filter} ORDER BY created_at DESC, idempotency_key DESC"
            ))?
            .query_map(rusqlite::params_from_iter(args), RawEntry::read)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut parts =
            tx.prepare("SELECT part FROM evnxt_upload_parts WHERE idempotency_key=?1")?;
        raw.into_iter()
            .map(|r| {
                let confirmed = parts
                    .query_map([&r.key], |p| p.get(0))?
                    .collect::<Result<BTreeSet<u32>, _>>()?;
                r.into_entry(confirmed)
            })
            .collect()
    }
}

/// Der Crawl wurde gelöscht (CLOUD-013): Sein Verlauf und der Wunsch zu senden verschwinden. Eine laufende Übertragung hängt nicht am Original
/// (CLOUD-012); ihr Eintrag bleibt bis zum Ende im Journal, erscheint aber nicht mehr im Verlauf.
pub(super) fn crawl_deleted(conn: &Connection, crawl: &CrawlId) -> Result<(), StoreError> {
    let id = crawl.to_string();
    conn.execute("DELETE FROM evnxt_wishes WHERE crawl_id=?1", [&id])?;
    let any: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM evnxt_uploads WHERE crawl_id=?1 LIMIT 1",
            [&id],
            |r| r.get(0),
        )
        .optional()?;
    if any.is_none() {
        return Ok(());
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    tx.execute(
        &format!("DELETE FROM evnxt_uploads WHERE crawl_id=?1 AND NOT {UNFINISHED}"),
        [&id],
    )?;
    tx.execute(
        "UPDATE evnxt_uploads SET crawl_deleted=1 WHERE crawl_id=?1",
        [&id],
    )?;
    tx.commit()?;
    Ok(())
}

fn to_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| StoreError::InvalidInput("Größe außerhalb des Bereichs".into()))
}

struct RawEntry {
    key: String,
    account_id: String,
    account_name: String,
    website_id: String,
    website_domain: String,
    request: String,
    package: Option<String>,
    upload_id: Option<String>,
    part_bytes: Option<i64>,
    expires_at: Option<String>,
    state: Option<String>,
    gone: bool,
    counted: bool,
    abort_pending: bool,
    reason: Option<String>,
    detail: Option<String>,
    report_url: Option<String>,
    created_at: String,
    updated_at: String,
}

impl RawEntry {
    fn read(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            key: r.get(0)?,
            account_id: r.get(1)?,
            account_name: r.get(2)?,
            website_id: r.get(3)?,
            website_domain: r.get(4)?,
            request: r.get(5)?,
            package: r.get(6)?,
            upload_id: r.get(7)?,
            part_bytes: r.get(8)?,
            expires_at: r.get(9)?,
            state: r.get(10)?,
            gone: r.get(11)?,
            counted: r.get(12)?,
            abort_pending: r.get(13)?,
            reason: r.get(14)?,
            detail: r.get(15)?,
            report_url: r.get(16)?,
            created_at: r.get(17)?,
            updated_at: r.get(18)?,
        })
    }

    fn into_entry(self, confirmed_parts: BTreeSet<u32>) -> Result<JournalEntry, StoreError> {
        Ok(JournalEntry {
            key: self.key.parse()?,
            account_id: self.account_id,
            account_name: self.account_name,
            website_id: self.website_id,
            website_domain: self.website_domain,
            request: serde_json::from_str(&self.request).map_err(|_| {
                StoreError::InvalidInput("Journal: gespeicherte Anmeldung unlesbar".into())
            })?,
            package: self.package.map(PathBuf::from),
            upload_id: self.upload_id,
            part_bytes: self.part_bytes.and_then(|v| u64::try_from(v).ok()),
            expires_at: self
                .expires_at
                .as_deref()
                .map(Timestamp::from_db)
                .transpose()?,
            confirmed_parts,
            state: self.state.as_deref().map(UploadState::from),
            gone: self.gone,
            counted: self.counted,
            abort_pending: self.abort_pending,
            reason: self.reason.as_deref().map(FailReason::from),
            detail: self.detail,
            report_url: self.report_url,
            created_at: Timestamp::from_db(&self.created_at)?,
            updated_at: Timestamp::from_db(&self.updated_at)?,
        })
    }
}

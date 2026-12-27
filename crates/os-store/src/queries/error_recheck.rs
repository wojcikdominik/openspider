//! Auswahl und Ergebnis von „Fehler erneut prüfen“ (CRAWL-131, Nachtrag 27.12.2026).
//!
//! * [`counts`]: Fehlerseiten je Gruppe (Anzeige im Dialog, UI-114).
//! * [`plan`]: die gewählten Fehlerseiten und die Seiten, die auf sie verlinken, je Fehlerseite höchstens so viele
//!   wie eingestellt, in der Reihenfolge der gespeicherten Seiten (Kennung).
//! * [`outcome`]: Einordnung der geprüften Fehlerseiten nach dem neuen Stand der Datei.
//!
//! Links lesen [`plan`] und [`outcome`] in je **einer** Abfrage über alle Fehlerseiten: mit dem Index `links_target` über ihre
//! Kennungen, ohne ihn (K-74: pausierter Crawl, nach „Neu crawlen“) mit einem Lauf über `links`, nie einem je
//! Fehlerseite. Sortiert und zusammengefasst wird in SQLite; im Speicher stehen nur die Kennungen der gewählten
//! Seiten, keine Linkzeilen.
//!
//! **Verlinkt** ist eine URL durch einen direkten Link einer anderen internen Seite. Weiterleitungen stehen auch in
//! `links`, zählen hier aber nicht, ebenso wenig Links einer Seite auf sich selbst. Der Zähler `inlinks_all` enthält
//! beides und taugt deshalb nicht dafür.

use std::collections::HashSet;

use os_model::UrlId;
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::StoreError;

/// Welche Fehlergruppen geprüft werden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorGroups {
    /// Statuscode 4xx.
    pub client: bool,
    /// Statuscode 5xx.
    pub server: bool,
    /// Ohne Antwort: alles, was ohne HTTP-Status endete (Verbindung, Zeitüberschreitung, TLS, DNS, ungültige Antwort).
    pub no_response: bool,
}

/// Fehlerseiten je Gruppe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ErrorCounts {
    /// Statuscode 4xx.
    pub client: u64,
    /// Statuscode 5xx.
    pub server: u64,
    /// Ohne Antwort.
    pub no_response: u64,
}

/// Eine gewählte Fehlerseite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErrorPage {
    /// Kennung.
    pub id: UrlId,
    /// Mindestens eine andere gespeicherte interne Seite verlinkte vor der Prüfung auf sie.
    pub linked: bool,
    /// Die Höchstzahl reicht nicht für alle verlinkenden Seiten. Bei „keine“ nie: Dann ist keine einzige gewünscht.
    pub incomplete: bool,
}

/// Was abgerufen wird: jede URL steht genau einmal in `errors` oder `linking`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecheckPlan {
    /// Fehlerseiten, nach Kennung.
    pub errors: Vec<ErrorPage>,
    /// Verlinkende Seiten, die nicht selbst gewählte Fehlerseiten sind, nach Kennung.
    pub linking: Vec<UrlId>,
}

impl RecheckPlan {
    /// Zahl der URLs, die abgerufen werden.
    pub fn urls(&self) -> u64 {
        (self.errors.len() + self.linking.len()) as u64
    }
}

/// Ergebnis der geprüften Fehlerseiten; jede zählt in genau einer der drei Gruppen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecheckOutcome {
    /// Statuscode jetzt 2xx oder 3xx.
    pub fixed: u64,
    /// Weiterhin Fehler, aber keine andere gespeicherte Seite verlinkt mehr auf sie; vorher tat es mindestens eine.
    pub unlinked: u64,
    /// Alle übrigen.
    pub failing: u64,
}

/// Fehlerseiten: angezeigte, abgerufene URLs. Hilfsabrufe (robots.txt, Sitemap-Dateien) sind nicht angezeigt. Gesperrte,
/// vom Zielschutz abgelehnte und an der Weiterleitungsgrenze beendete URLs haben Status 0, aber einen anderen Grund.
macro_rules! error_page {
    () => {
        "u.in_tables = 1 AND u.state = 'done' AND u.robots_blocked = 0"
    };
}
macro_rules! client {
    () => {
        "u.status_code BETWEEN 400 AND 499"
    };
}
macro_rules! server {
    () => {
        "u.status_code BETWEEN 500 AND 599"
    };
}
macro_rules! no_response {
    () => {
        "(u.status_code = 0 AND COALESCE(u.no_response_reason, '') NOT IN \
         ('blocked_by_robots', 'blocked_by_robots_unreachable', 'blocked_private_target', 'too_many_redirects'))"
    };
}
/// Gewählte Fehlerseiten; `?1`–`?3` schalten die Gruppen.
macro_rules! selected {
    () => {
        concat!(
            error_page!(),
            " AND ((?1 AND ",
            client!(),
            ") OR (?2 AND ",
            server!(),
            ") OR (?3 AND ",
            no_response!(),
            "))"
        )
    };
}

/// Direkter Link `l` der internen Seite `s` auf eine andere URL.
macro_rules! direct_link {
    () => {
        "l.source_id <> l.target_id AND l.crawlable = 1 AND s.is_internal = 1 AND l.link_type NOT IN \
         ('HTTP Redirect', 'HSTS Policy', 'JavaScript Redirect', 'Meta Refresh', 'HTTP Refresh')"
    };
}

/// Der Zugriffsweg auf `links` steht fest: Ohne Index liefe SQLite sonst je nach Schätzung über `links_source` mit einem
/// Tabellenzugriff je Link.
fn access(conn: &Connection) -> Result<&'static str, StoreError> {
    Ok(if crate::link_index::present(conn)? {
        "INDEXED BY links_target"
    } else {
        "NOT INDEXED"
    })
}

/// Zählt die Fehlerseiten je Gruppe.
pub fn counts(conn: &Connection) -> Result<ErrorCounts, StoreError> {
    let n = |v: i64| u64::try_from(v).unwrap_or(0);
    Ok(conn.query_row(
        concat!(
            "SELECT COUNT(CASE WHEN ",
            client!(),
            " THEN 1 END), COUNT(CASE WHEN ",
            server!(),
            " THEN 1 END), COUNT(CASE WHEN ",
            no_response!(),
            " THEN 1 END) FROM urls u WHERE ",
            error_page!(),
            " AND (u.status_code = 0 OR u.status_code BETWEEN 400 AND 599)"
        ),
        [],
        |r| {
            Ok(ErrorCounts {
                client: n(r.get(0)?),
                server: n(r.get(1)?),
                no_response: n(r.get(2)?),
            })
        },
    )?)
}

/// Wählt die Fehlerseiten der Gruppen und je Fehlerseite höchstens `max_linking` verlinkende Seiten (`None` = alle,
/// `Some(0)` = keine).
pub fn plan(
    conn: &Connection,
    groups: ErrorGroups,
    max_linking: Option<u32>,
) -> Result<RecheckPlan, StoreError> {
    let switches = params![groups.client, groups.server, groups.no_response];
    let mut plan = RecheckPlan::default();
    {
        let mut stmt = conn.prepare(concat!(
            "SELECT u.id FROM urls u WHERE ",
            selected!(),
            " ORDER BY u.id"
        ))?;
        let mut rows = stmt.query(switches)?;
        while let Some(row) = rows.next()? {
            plan.errors.push(ErrorPage {
                id: UrlId(row.get(0)?),
                linked: false,
                incomplete: false,
            });
        }
    }
    if plan.errors.is_empty() {
        return Ok(plan);
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT l.source_id, l.target_id FROM links l {} CROSS JOIN urls s ON s.id = l.source_id \
          WHERE l.target_id IN (SELECT u.id FROM urls u WHERE {}) AND {} \
          GROUP BY l.source_id, l.target_id ORDER BY l.source_id, l.target_id",
        access(conn)?,
        selected!(),
        direct_link!()
    ))?;
    let mut rows = stmt.query(switches)?;
    let mut picker = Picker {
        seen: vec![0; plan.errors.len()],
        max: max_linking.unwrap_or(u32::MAX),
        plan: &mut plan,
    };
    let mut source = None;
    let mut targets: Vec<usize> = Vec::new();
    while let Some(row) = rows.next()? {
        let (from, to): (i64, i64) = (row.get(0)?, row.get(1)?);
        if source != Some(from) {
            if let Some(done) = source.replace(from) {
                picker.page(done, &targets);
            }
            targets.clear();
        }
        if let Ok(i) = picker.plan.errors.binary_search_by_key(&to, |e| e.id.0) {
            targets.push(i);
        }
    }
    if let Some(done) = source {
        picker.page(done, &targets);
    }
    Ok(plan)
}

struct Picker<'a> {
    plan: &'a mut RecheckPlan,
    /// Bisher gesehene verlinkende Seiten je Fehlerseite.
    seen: Vec<u32>,
    max: u32,
}

impl Picker<'_> {
    /// Eine verlinkende Seite mit den Fehlerseiten, auf die sie verlinkt. Sie gehört dazu, wenn sie für mindestens
    /// eine davon unter den ersten `max` ist; dann ist sie für alle geprüft.
    fn page(&mut self, source: i64, targets: &[usize]) {
        let mut wanted = false;
        for &i in targets {
            self.plan.errors[i].linked = true;
            wanted |= self.seen[i] < self.max;
            self.seen[i] = self.seen[i].saturating_add(1);
        }
        let is_error = self
            .plan
            .errors
            .binary_search_by_key(&source, |e| e.id.0)
            .is_ok();
        if is_error {
            return;
        }
        if wanted {
            self.plan.linking.push(UrlId(source));
        } else if self.max > 0 {
            for &i in targets {
                self.plan.errors[i].incomplete = true;
            }
        }
    }
}

/// Ordnet die geprüften Fehlerseiten nach dem jetzigen Stand der Datei ein.
pub fn outcome(conn: &Connection, checked: &[ErrorPage]) -> Result<RecheckOutcome, StoreError> {
    let ids: Vec<String> = checked.iter().map(|e| e.id.0.to_string()).collect();
    let mut linked = HashSet::new();
    {
        let mut stmt = conn.prepare(&format!(
            "SELECT DISTINCT l.target_id FROM links l {} CROSS JOIN urls s ON s.id = l.source_id \
              WHERE l.target_id IN (SELECT value FROM json_each(?1)) AND {}",
            access(conn)?,
            direct_link!()
        ))?;
        let mut rows = stmt.query([format!("[{}]", ids.join(","))])?;
        while let Some(row) = rows.next()? {
            linked.insert(UrlId(row.get(0)?));
        }
    }
    let mut stmt =
        conn.prepare("SELECT status_code BETWEEN 200 AND 399 FROM urls WHERE id = ?1")?;
    let mut out = RecheckOutcome::default();
    for page in checked {
        let fixed = stmt
            .query_row([page.id.0], |r| r.get::<_, Option<bool>>(0))
            .optional()?;
        if fixed.flatten() == Some(true) {
            out.fixed += 1;
        } else if fixed.is_some() && page.linked && !linked.contains(&page.id) {
            out.unlinked += 1;
        } else {
            out.failing += 1;
        }
    }
    Ok(out)
}

//! Crawl-Diagnose (AGENT-022): die wichtigsten Ursachen dafür, dass ein Crawl unvollständig oder fehlerhaft ist.
//!
//! Gelesen wird nur die Crawl-Datei. Ein Lauf über `urls` zählt je Host alle Ursachen; wo es einen passenden Filter
//! gibt, ist die Bedingung der Ursache aus dem Prädikat dieses Filters gebaut, damit Diagnose, Tabs und Exporte dieselben
//! Zahlen nennen. Alles läuft in einer kurzen Lesetransaktion (WAL): ein laufender Crawl schreibt ungestört weiter, und
//! alle Zahlen einer Antwort stammen aus demselben Stand.
//!
//! **Filter, die mehr enthalten als die Ursache:** Für einige Ursachen (z. B. Zeitüberschreitungen) gibt es nur einen
//! weiteren Filter („No Response“). Der Befund nennt dann die genaue Zahl der Ursache, die Gesamtzahl des Filters
//! ([`QueryRef::total`]) und eine Abfrage für genau diese URLs ([`Finding::sql`]).
//!
//! **Schwellen:** Prozentwerte gelten für die internen URLs, absolute Schwellen für alle URLs des Crawls; mit
//! [`Options::host`] gelten beide für die URLs dieses Hosts.

pub mod texts;

use std::collections::BTreeMap;

use os_model::{CrawlConfig, CrawlMode, CrawlState, EndReason, Timestamp};
use os_store::restrictions::{self, Restrictions};
use os_store::CrawlFile;
use rusqlite::{Connection, OptionalExtension};

use crate::defs::TabDef;
use crate::error::ViewError;
use crate::views::{self, ColumnSelection, SearchSpec, ViewQuery};

/// Höchstzahl der Beispiel-URLs und der genannten Hosts je Befund.
pub const MAX_EXAMPLES: usize = 3;
/// Standard für [`Options::max_findings`].
pub const DEFAULT_FINDINGS: usize = 8;
/// Höchstzahl der Befunde je Aufruf.
pub const MAX_FINDINGS: usize = 20;
/// Höchstzahl der Hosts in [`DiagnoseError::UnknownHost`].
pub const MAX_KNOWN_HOSTS: usize = 20;

const TAB: &str = "Response Codes";
/// Grundmenge des Tabs „Response Codes“.
const ANSWERED: &str = "u.in_tables = 1 AND u.status_code IS NOT NULL";
const RENDER_FAILED: &str =
    "u.id IN (SELECT url_id FROM render_pages WHERE status IN ('timeout','crashed','failed'))";
/// Wie im Report „Queued URLs“.
const QUEUED: &str = "u.is_internal = 1 AND u.state <> 'done' AND u.robots_blocked = 0 \
     AND (u.not_crawled_reason IS NULL OR u.not_crawled_reason IN ('url_limit','stopped')) \
     AND u.id IN (SELECT url_id FROM queue)";
/// Fragment-URLs sind dieselbe Adresse wie ihre Basis (wie in `os_store::restrictions`).
const NOT_FRAGMENT: &str = "NOT EXISTS (SELECT 1 FROM url_ext_data d WHERE d.url_id = u.id \
     AND d.key_id = (SELECT id FROM ext_keys WHERE key = 'crawl.fragment_base'))";
/// Filter aus CRAWL-150. Er enthält nur Seiten mit Status `ok`, also nie eine mit gescheitertem Rendering.
const WAIT_LIMIT_FILTER: &str = "Render Wait Limit Reached";

macro_rules! codes {
    ($($variant:ident => $name:literal,)+) => {
        /// Befundkatalog.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[allow(missing_docs)]
        pub enum Code { $($variant,)+ }
        impl Code {
            /// Alle Codes in der Reihenfolge der Spec.
            pub const ALL: &'static [Code] = &[$(Code::$variant,)+];
            /// Kennung, z. B. `robots_blocked`.
            pub fn as_str(self) -> &'static str {
                match self { $(Code::$variant => $name,)+ }
            }
        }
    };
}
codes! {
    StartUrlFailed => "start_url_failed",
    RobotsBlocked => "robots_blocked",
    RobotsUnreachable => "robots_unreachable",
    ConnectionErrors => "connection_errors",
    Timeouts => "timeouts",
    HostErrorRate => "host_error_rate",
    Throttled => "throttled",
    AuthRequired => "auth_required",
    RedirectChains => "redirect_chains",
    RenderFailures => "render_failures",
    BlockedResources => "blocked_resources",
    LimitReached => "limit_reached",
    ScopeExcluded => "scope_excluded",
}

/// Schwere eines Befunds; die Reihenfolge ist die der Ausgabe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Betrifft die Start-URL oder mindestens 20 % der URLs.
    High,
    /// Ab 5 %.
    Medium,
    /// Darunter.
    Low,
}

impl Severity {
    /// `high`, `medium`, `low`.
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
        }
    }
}

/// Was diagnostiziert wird.
#[derive(Debug, Clone)]
pub struct Options {
    /// Nur dieser Host (ohne Schema, mit oder ohne Port).
    pub host: Option<String>,
    /// Höchstzahl der Befunde.
    pub max_findings: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            host: None,
            max_findings: DEFAULT_FINDINGS,
        }
    }
}

/// Fehler der Diagnose.
#[derive(Debug, thiserror::Error)]
pub enum DiagnoseError {
    /// Der Host kommt im Crawl nicht vor.
    #[error("unbekannter Host")]
    UnknownHost {
        /// Hosts des Crawls, die mit den meisten URLs zuerst (höchstens [`MAX_KNOWN_HOSTS`]).
        known: Vec<String>,
        /// Zahl aller Hosts.
        total: usize,
    },
    /// Fehler beim Lesen.
    #[error(transparent)]
    View(#[from] ViewError),
}

impl From<rusqlite::Error> for DiagnoseError {
    fn from(e: rusqlite::Error) -> Self {
        DiagnoseError::View(e.into())
    }
}

impl From<os_store::StoreError> for DiagnoseError {
    fn from(e: os_store::StoreError) -> Self {
        DiagnoseError::View(e.into())
    }
}

/// Ansicht, in der die URLs eines Befunds stehen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryRef {
    /// Tab.
    pub tab: &'static str,
    /// Filter.
    pub filter: &'static str,
    /// Zeilen dieser Ansicht (mit Host: zusammen mit [`Diagnosis::search`]).
    pub total: u64,
}

/// Betroffene URLs eines Hosts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostCount {
    /// Host (Inhalt aus dem Crawl).
    pub host: String,
    /// Betroffene URLs.
    pub urls: u64,
}

/// Ein Befund. Adressen und Hosts stammen aus dem Crawl und sind nicht vertrauenswürdig.
#[derive(Debug, Clone)]
pub struct Finding {
    /// Code.
    pub code: Code,
    /// Schwere.
    pub severity: Severity,
    /// Betroffene URLs.
    pub urls: u64,
    /// Anteil in Prozent, eine Nachkommastelle.
    pub share: f64,
    /// Zahl der betroffenen Hosts.
    pub host_count: u64,
    /// Weitere Zahlen je Code.
    pub details: Vec<(&'static str, u64)>,
    /// Statuscode bzw. Grund der Start-URL (nur `start_url_failed`).
    pub reason: Option<String>,
    /// Hosts mit den meisten betroffenen URLs (höchstens [`MAX_EXAMPLES`]).
    pub hosts: Vec<HostCount>,
    /// Beispiel-URLs (höchstens [`MAX_EXAMPLES`]).
    pub examples: Vec<String>,
    /// Ansichten mit den URLs.
    pub queries: Vec<QueryRef>,
    /// Report mit den URLs bzw. der Zahl, wenn kein Filter passt.
    pub report: Option<&'static str>,
    /// Abfrage für genau diese URLs, wenn die Ansicht mehr enthält. Kann Hosts enthalten.
    pub sql: Option<String>,
    cond: String,
}

/// Ergebnis der Diagnose.
#[derive(Debug, Clone)]
pub struct Diagnosis {
    /// Gecrawlte URLs wie im Report „Crawl Overview“.
    pub urls_crawled: u64,
    /// Davon ohne Antwort oder mit 4xx/5xx.
    pub urls_failed: u64,
    /// Dauer in Sekunden wie „Elapsed Time“; ohne Ende bis zum letzten Lebenszeichen.
    pub duration_s: Option<f64>,
    /// Grund des Endes.
    pub end_reason: Option<EndReason>,
    /// Lücken des Crawls (CRAWL-154), immer für den ganzen Crawl.
    pub restrictions: Restrictions,
    /// Suchtext für `query_urls`, wenn auf einen Host beschränkt.
    pub search: Option<String>,
    /// Befunde, nach Schwere und Zahl der URLs sortiert.
    pub findings: Vec<Finding>,
    /// Weitere Befunde jenseits von [`Options::max_findings`].
    pub omitted: usize,
}

impl Diagnosis {
    /// `true`, wenn es für die Auswahl noch keine Antworten gibt.
    pub fn no_data(&self) -> bool {
        self.urls_crawled == 0 && self.findings.is_empty()
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    all: u64,
    internal: u64,
    start: bool,
}

/// Zahlen eines Hosts; `tallies` in der Reihenfolge der Bedingungen.
#[derive(Debug, Clone, Default)]
struct Host {
    origins: Vec<String>,
    tallies: Vec<Tally>,
}

/// Benannte Bedingungen über `urls u`.
struct Conditions(Vec<(&'static str, String)>);

impl Conditions {
    fn index(&self, key: &str) -> usize {
        self.0
            .iter()
            .position(|(k, _)| *k == key)
            .unwrap_or_else(|| panic!("unbekannte Bedingung {key}"))
    }

    fn sql(&self, key: &str) -> &str {
        &self.0[self.index(key)].1
    }
}

/// Bedingung eines Filters samt Grundmenge seines Tabs; `None`, wenn es ihn nicht gibt.
fn filter_condition(tabs: &[TabDef], tab: &str, filter: &str) -> Option<String> {
    let tab = tabs.iter().find(|t| t.id == tab)?;
    let filter = tab.filters.iter().find(|f| f.id == filter)?;
    Some(format!("({}) AND ({})", tab.population, filter.predicate))
}

fn conditions(tabs: &[TabDef]) -> Conditions {
    let of = |tab: &str, filter: &str| filter_condition(tabs, tab, filter).unwrap_or("0".into());
    let reason = |values: &str| {
        format!("{ANSWERED} AND u.status_code = 0 AND u.no_response_reason IN ({values})")
    };
    let status = |values: &str| format!("{ANSWERED} AND u.status_code IN ({values})");
    let blocked = of(TAB, "Blocked by Robots.txt");
    let chains = of(TAB, "Internal Redirect Chain");
    let loops = of(TAB, "Internal Redirect Loop");
    // Jede URL, die in eine Schleife führt, steht im Filter der Ketten; nur die Selbst-Weiterleitung nicht (ONPAGE-060). So
    // bleibt die Bedingung ohne rekursives WITH, das `sql_query` ablehnt (AGENT-014).
    let self_loop = format!(
        "{ANSWERED} AND u.is_internal = 1 AND u.redirect_target_id = u.id AND EXISTS \
         (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'redirect_loop')"
    );
    let render = |values: &str| {
        format!("u.in_tables = 1 AND u.id IN (SELECT url_id FROM render_pages WHERE status = '{values}')")
    };
    let skipped = |values: &str| {
        format!("u.state = 'discovered' AND u.not_crawled_reason IN ({values}) AND {NOT_FRAGMENT}")
    };
    let depth = format!(
        "u.is_internal = 1 AND u.state = 'discovered' AND (u.not_crawled_reason = 'depth_limit' \
         OR (u.not_crawled_reason = 'list_mode_depth' AND u.crawl_depth >= 2)) AND {NOT_FRAGMENT}"
    );
    let wait_limit = of("JavaScript", WAIT_LIMIT_FILTER);
    let failed = format!("((u.in_tables = 1 AND {RENDER_FAILED}) OR ({wait_limit}))");
    Conditions(vec![
        ("answered", ANSWERED.into()),
        (
            "crawled",
            "u.in_tables = 1 AND u.state = 'done' AND u.robots_blocked = 0".into(),
        ),
        ("found", "u.discovered_via <> 'robots_txt'".into()),
        (
            "fetched",
            format!("{ANSWERED} AND (u.status_code <> 0 OR u.robots_blocked = 0)"),
        ),
        (
            "errors",
            format!(
                "{ANSWERED} AND (u.status_code BETWEEN 400 AND 599 \
                 OR (u.status_code = 0 AND u.robots_blocked = 0))"
            ),
        ),
        (
            "client_errors",
            format!("{ANSWERED} AND u.status_code BETWEEN 400 AND 499"),
        ),
        (
            "server_errors",
            format!("{ANSWERED} AND u.status_code BETWEEN 500 AND 599"),
        ),
        (
            "no_response",
            format!("{ANSWERED} AND u.status_code = 0 AND u.robots_blocked = 0"),
        ),
        (
            "robots",
            format!("{blocked} AND u.no_response_reason = 'blocked_by_robots'"),
        ),
        (
            "robots_unreachable",
            format!("{blocked} AND u.no_response_reason = 'blocked_by_robots_unreachable'"),
        ),
        (
            "connection",
            reason("'connection_refused','connection_error','dns_lookup_failed'"),
        ),
        ("connection_refused", reason("'connection_refused'")),
        ("connection_error", reason("'connection_error'")),
        ("dns_lookup_failed", reason("'dns_lookup_failed'")),
        (
            "timeouts",
            reason("'connection_timeout','response_timeout'"),
        ),
        ("connection_timeout", reason("'connection_timeout'")),
        ("response_timeout", reason("'response_timeout'")),
        ("throttled", status("429, 503")),
        ("status_429", status("429")),
        ("status_503", status("503")),
        ("auth", status("401, 403")),
        ("status_401", status("401")),
        ("status_403", status("403")),
        ("redirects", format!("(({chains}) OR ({self_loop}))")),
        ("chains", chains),
        ("loops", loops),
        (
            "rendered",
            "u.in_tables = 1 AND u.id IN (SELECT url_id FROM render_pages)".into(),
        ),
        ("render_failures", failed),
        ("render_timeout", render("timeout")),
        ("render_crashed", render("crashed")),
        ("render_failed", render("failed")),
        ("wait_limit", wait_limit),
        (
            "blocked_resources",
            of("JavaScript", "Pages With Blocked Resources"),
        ),
        ("queued", QUEUED.into()),
        ("depth_limit", depth),
        (
            "scope",
            skipped("'excluded','not_included','outside_scope','position_rule'"),
        ),
        ("excluded", skipped("'excluded'")),
        ("not_included", skipped("'not_included'")),
        ("outside_scope", skipped("'outside_scope'")),
        ("position_rule", skipped("'position_rule'")),
    ])
}

/// Host samt Port aus einem Origin (`https://site.test:8443` → `site.test:8443`).
fn host_of(origin: &str) -> &str {
    origin.split_once("://").map_or(origin, |(_, host)| host)
}

fn without_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    }
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn count(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<u64> {
    Ok(u64::try_from(row.get::<_, Option<i64>>(column)?.unwrap_or(0)).unwrap_or(0))
}

/// Ein Lauf über `urls`: jede Bedingung je Host.
fn scan(
    conn: &Connection,
    conditions: &Conditions,
    start: Option<i64>,
) -> Result<BTreeMap<String, Host>, DiagnoseError> {
    // Je Zeile eine Bitmaske: So wird jede Bedingung nur einmal geprüft, und die Gruppen bleiben wenige.
    debug_assert!(conditions.0.len() < 63);
    let mask: Vec<String> = conditions
        .0
        .iter()
        .enumerate()
        .map(|(bit, (_, cond))| format!("(CASE WHEN {cond} THEN {} ELSE 0 END)", 1_i64 << bit))
        .collect();
    let mut stmt = conn.prepare(&format!(
        "SELECT u.origin, u.is_internal, {} AS mask, COUNT(*), MAX(u.id = {}) \
           FROM urls u GROUP BY 1, 2, 3",
        mask.join(" + "),
        start.unwrap_or(-1)
    ))?;
    let mut rows = stmt.query([])?;
    let mut hosts: BTreeMap<String, Host> = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let origin: String = row.get(0)?;
        let (internal, mask): (bool, i64) = (row.get(1)?, row.get(2)?);
        let (n, start) = (count(row, 3)?, row.get::<_, bool>(4)?);
        let host = hosts
            .entry(host_of(&origin).to_ascii_lowercase())
            .or_default();
        if !host.origins.contains(&origin) {
            host.origins.push(origin);
        }
        host.tallies.resize(conditions.0.len(), Tally::default());
        for (bit, tally) in host.tallies.iter_mut().enumerate() {
            if mask & (1 << bit) != 0 {
                tally.all += n;
                tally.internal += if internal { n } else { 0 };
                tally.start |= start;
            }
        }
    }
    Ok(hosts)
}

/// Zeile der Start-URL.
struct StartRow {
    id: i64,
    status: Option<i64>,
    reason: Option<String>,
    blocked: bool,
}

/// Zeile der Start-URL im Spider-Modus.
fn start_row(
    conn: &Connection,
    mode: CrawlMode,
    start_url: Option<&str>,
) -> Result<Option<StartRow>, DiagnoseError> {
    let (CrawlMode::Spider, Some(url)) = (mode, start_url) else {
        return Ok(None);
    };
    Ok(conn
        .query_row(
            "SELECT id, status_code, no_response_reason, robots_blocked FROM urls WHERE crawl_depth = 0 \
              ORDER BY (url = ?1 OR address = ?1) DESC, id LIMIT 1",
            [url],
            |r| {
                Ok(StartRow {
                    id: r.get(0)?,
                    status: r.get(1)?,
                    reason: r.get(2)?,
                    blocked: r.get(3)?,
                })
            },
        )
        .optional()?)
}

struct Run<'a> {
    conditions: &'a Conditions,
    hosts: &'a BTreeMap<String, Host>,
    /// Auf einen Host beschränkt: Prozentwerte gelten für alle seine URLs, auch wenn er extern ist.
    one_host: bool,
}

impl Run<'_> {
    fn sum(&self, key: &str) -> Tally {
        let i = self.conditions.index(key);
        self.sum_of(self.hosts.values(), i)
    }

    fn sum_of<'h>(&self, hosts: impl Iterator<Item = &'h Host>, i: usize) -> Tally {
        hosts.fold(Tally::default(), |sum, h| Tally {
            all: sum.all + h.tallies[i].all,
            internal: sum.internal + h.tallies[i].internal,
            start: sum.start || h.tallies[i].start,
        })
    }

    fn base(&self, tally: Tally) -> u64 {
        if self.one_host {
            tally.all
        } else {
            tally.internal
        }
    }

    /// Prozent der internen URLs (mit Host: der URLs des Hosts).
    fn share(&self, tally: Tally) -> f64 {
        percent(self.base(tally), self.base(self.sum("answered")))
    }

    fn all(&self, keys: &[&'static str]) -> Vec<(&'static str, u64)> {
        keys.iter().map(|k| (*k, self.sum(k).all)).collect()
    }

    /// Befund zu einer Bedingung; `hosts` schränkt auf diese Hosts ein.
    fn finding(&self, code: Code, key: &str, share: f64, only: Option<&[&String]>) -> Finding {
        let i = self.conditions.index(key);
        let mut hosts: Vec<HostCount> = self
            .hosts
            .iter()
            .filter(|(name, _)| only.is_none_or(|o| o.contains(name)))
            .filter(|(_, h)| h.tallies[i].all > 0)
            .map(|(name, h)| HostCount {
                host: name.clone(),
                urls: h.tallies[i].all,
            })
            .collect();
        hosts.sort_by(|a, b| b.urls.cmp(&a.urls).then_with(|| a.host.cmp(&b.host)));
        let host_count = hosts.len() as u64;
        let tally = self.sum_of(
            self.hosts
                .iter()
                .filter(|(name, _)| only.is_none_or(|o| o.contains(name)))
                .map(|(_, h)| h),
            i,
        );
        let mut cond = format!("({})", self.conditions.sql(key));
        if self.one_host || only.is_some() {
            let origins: Vec<String> = self
                .hosts
                .iter()
                .filter(|(name, _)| only.is_none_or(|o| o.contains(name)))
                .flat_map(|(_, h)| h.origins.iter().map(|o| quote(o)))
                .collect();
            cond = format!("u.origin IN ({}) AND {cond}", origins.join(","));
        }
        hosts.truncate(MAX_EXAMPLES);
        Finding {
            code,
            severity: if tally.start || share >= 20.0 {
                Severity::High
            } else if share >= 5.0 {
                Severity::Medium
            } else {
                Severity::Low
            },
            urls: tally.all,
            share: (share * 10.0).round() / 10.0,
            host_count,
            details: Vec::new(),
            reason: None,
            hosts,
            examples: Vec::new(),
            queries: Vec::new(),
            report: None,
            sql: None,
            cond,
        }
    }
}

fn percent(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        part as f64 * 100.0 / total as f64
    }
}

const fn view(tab: &'static str, filter: &'static str) -> QueryRef {
    QueryRef {
        tab,
        filter,
        total: 0,
    }
}

/// Diagnostiziert den Crawl. `tabs` sind die Tabs, die auch `query_urls` verwendet.
///
/// # Errors
/// [`DiagnoseError::UnknownHost`], wenn der Host im Crawl nicht vorkommt; sonst Lesefehler.
pub fn run(
    tabs: &[TabDef],
    file: &CrawlFile,
    cfg: &CrawlConfig,
    options: &Options,
) -> Result<Diagnosis, DiagnoseError> {
    let conn = file.conn();
    let _tx = conn
        .is_autocommit()
        .then(|| conn.unchecked_transaction())
        .transpose()?;
    let meta = file.meta()?;
    let start = start_row(conn, meta.mode, meta.start_url.as_deref())?;
    let conditions = conditions(tabs);
    let mut hosts = scan(conn, &conditions, start.as_ref().map(|s| s.id))?;
    let mut search = None;
    if let Some(wanted) = &options.host {
        let wanted = wanted.trim().to_ascii_lowercase();
        let found = conditions.index("found");
        let matches: Vec<String> = hosts
            .keys()
            .filter(|h| **h == wanted || without_port(h) == wanted)
            .cloned()
            .collect();
        if matches.is_empty() {
            let mut known: Vec<(String, u64)> = hosts
                .into_iter()
                .map(|(name, h)| (name, h.tallies[found].all))
                .collect();
            known.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let total = known.len();
            known.truncate(MAX_KNOWN_HOSTS);
            return Err(DiagnoseError::UnknownHost {
                known: known.into_iter().map(|(name, _)| name).collect(),
                total,
            });
        }
        // Ein Port gehört zur Adresse: Gibt es nur eine Schreibweise, sucht `query_urls` nach genau ihr.
        search = Some(match matches.as_slice() {
            [one] => format!("//{one}/"),
            _ => format!("//{wanted}"),
        });
        hosts.retain(|name, _| matches.contains(name));
    }
    let run = Run {
        conditions: &conditions,
        hosts: &hosts,
        one_host: options.host.is_some(),
    };
    let mut findings = findings(&run, conn, &meta, start.as_ref(), options.host.is_some())?;
    findings.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| b.urls.cmp(&a.urls))
            .then_with(|| a.code.cmp(&b.code))
    });
    let omitted = findings.len().saturating_sub(options.max_findings);
    findings.truncate(options.max_findings);
    for finding in &mut findings {
        complete(tabs, file, cfg, search.as_deref(), finding)?;
    }
    // Nach dem Fortsetzen kann die Zeit der letzten Pause noch in der Datei stehen: Läuft der Crawl, zählt nur das
    // letzte Lebenszeichen.
    let ended = if meta.state == CrawlState::Running {
        meta.heartbeat_at
    } else {
        let paused = file.get_meta("paused_at")?;
        let paused = paused.and_then(|t| Timestamp::from_db(&t).ok());
        meta.ended_at.or(paused).or(meta.heartbeat_at)
    };
    let duration_s = meta.started_at.zip(ended).and_then(|(a, b)| {
        let ms = b.unix_millis() - a.unix_millis();
        (ms >= 0).then_some(ms as f64 / 1000.0)
    });
    Ok(Diagnosis {
        urls_crawled: run.sum("crawled").all,
        urls_failed: run.sum("errors").all,
        duration_s,
        end_reason: meta.end_reason,
        restrictions: restrictions::compute(conn)?,
        search,
        findings,
        omitted,
    })
}

fn findings(
    run: &Run<'_>,
    conn: &Connection,
    meta: &os_store::CrawlMeta,
    start: Option<&StartRow>,
    one_host: bool,
) -> Result<Vec<Finding>, DiagnoseError> {
    let mut out = Vec::new();

    if let Some(StartRow {
        id,
        status,
        reason,
        blocked,
    }) = start
    {
        let failed = match status {
            Some(0) => true,
            Some(code) => (400..600).contains(code),
            None => false,
        };
        // Mit `host` nur, wenn die Start-URL zu diesem Host gehört.
        let origin: String =
            conn.query_row("SELECT origin FROM urls WHERE id = ?1", [id], |r| r.get(0))?;
        let host = host_of(&origin).to_ascii_lowercase();
        if failed && run.hosts.contains_key(&host) {
            let mut f = run.finding(Code::StartUrlFailed, "answered", 0.0, Some(&[&host]));
            f.severity = Severity::High;
            f.urls = 1;
            f.share = (run.share(Tally {
                all: 1,
                internal: 1,
                start: true,
            }) * 10.0)
                .round()
                / 10.0;
            f.hosts = vec![HostCount { host, urls: 1 }];
            f.host_count = 1;
            f.cond = format!("u.id = {id}");
            f.reason = Some(match (status, reason) {
                (Some(0), Some(reason)) => reason.clone(),
                (Some(0), None) => "no_response".into(),
                (code, _) => code.unwrap_or(0).to_string(),
            });
            f.queries = vec![view(
                TAB,
                match status {
                    Some(0) if *blocked => "Blocked by Robots.txt",
                    Some(0) => "No Response",
                    Some(400..=499) => "Client Error (4XX)",
                    _ => "Server Error (5XX)",
                },
            )];
            out.push(f);
        }
    }

    // (Code, Bedingung, Prozent, absolute Schwelle, Einzelzahlen, Filter)
    type Rule = (
        Code,
        &'static str,
        f64,
        u64,
        &'static [&'static str],
        &'static [&'static str],
    );
    let rules: [Rule; 5] = [
        (
            Code::RobotsBlocked,
            "robots",
            5.0,
            20,
            &[],
            &["Blocked by Robots.txt"],
        ),
        (
            Code::RobotsUnreachable,
            "robots_unreachable",
            0.0,
            1,
            &[],
            &["Blocked by Robots.txt"],
        ),
        (
            Code::ConnectionErrors,
            "connection",
            2.0,
            10,
            &[
                "connection_refused",
                "connection_error",
                "dns_lookup_failed",
            ],
            &["No Response"],
        ),
        (
            Code::Timeouts,
            "timeouts",
            2.0,
            10,
            &["connection_timeout", "response_timeout"],
            &["No Response"],
        ),
        (
            Code::AuthRequired,
            "auth",
            5.0,
            10,
            &["status_401", "status_403"],
            &["Client Error (4XX)"],
        ),
    ];
    for (code, key, min_share, min_urls, details, filters) in rules {
        let tally = run.sum(key);
        let share = run.share(tally);
        if tally.all >= min_urls || (run.base(tally) > 0 && share >= min_share) {
            let mut f = run.finding(code, key, share, None);
            f.details = run.all(details);
            f.queries = filters.iter().map(|name| view(TAB, name)).collect();
            out.push(f);
        }
    }

    let (fetched, errors) = (
        run.conditions.index("fetched"),
        run.conditions.index("errors"),
    );
    let bad: Vec<&String> = run
        .hosts
        .iter()
        .filter(|(_, h)| {
            let fetched = h.tallies[fetched].all;
            fetched >= 20 && percent(h.tallies[errors].all, fetched) >= 10.0
        })
        .map(|(name, _)| name)
        .collect();
    if !bad.is_empty() {
        let of = |key: &str| {
            run.sum_of(
                bad.iter().filter_map(|name| run.hosts.get(*name)),
                run.conditions.index(key),
            )
        };
        let mut f = run.finding(
            Code::HostErrorRate,
            "errors",
            run.share(of("errors")),
            Some(&bad),
        );
        f.details = ["fetched", "client_errors", "server_errors", "no_response"]
            .into_iter()
            .map(|k| (k, of(k).all))
            .collect();
        f.queries = [
            ("client_errors", "Client Error (4XX)"),
            ("server_errors", "Server Error (5XX)"),
            ("no_response", "No Response"),
        ]
        .into_iter()
        .filter(|(key, _)| of(key).all > 0)
        .map(|(_, name)| view(TAB, name))
        .collect();
        out.push(f);
    }

    // Host-Pausen (CRAWL-149) stehen nur als Ereignisse des ganzen Crawls in der Datei.
    let pauses = if one_host {
        0
    } else {
        conn.query_row(
            "SELECT COUNT(*) FROM crawl_events WHERE code = 'host_paused'",
            [],
            |r| count(r, 0),
        )?
    };
    let throttled = run.sum("throttled");
    if throttled.all > 0 || pauses > 0 {
        let mut f = run.finding(Code::Throttled, "throttled", run.share(throttled), None);
        f.details = run.all(&["status_429", "status_503"]);
        f.details.push(("host_pauses", pauses));
        if run.sum("status_429").all > 0 {
            f.queries.push(view(TAB, "Client Error (4XX)"));
        }
        if run.sum("status_503").all > 0 {
            f.queries.push(view(TAB, "Server Error (5XX)"));
        }
        if f.queries.is_empty() {
            f.queries.push(view(TAB, "No Response"));
        }
        out.push(f);
    }

    let (chains, loops) = (run.sum("chains").all, run.sum("loops").all);
    if loops > 0 || chains >= 10 {
        let tally = run.sum("redirects");
        let mut f = run.finding(Code::RedirectChains, "redirects", run.share(tally), None);
        f.details = vec![("chains", chains), ("loops", loops)];
        if chains > 0 {
            f.queries.push(view(TAB, "Internal Redirect Chain"));
        }
        if loops > 0 {
            f.queries.push(view(TAB, "Internal Redirect Loop"));
        }
        out.push(f);
    }

    let failed = run.sum("render_failures");
    if failed.all >= 5 || run.share(failed) >= 1.0 {
        let mut f = run.finding(
            Code::RenderFailures,
            "render_failures",
            run.share(failed),
            None,
        );
        f.details = run.all(&[
            "rendered",
            "render_timeout",
            "render_crashed",
            "render_failed",
            "wait_limit",
        ]);
        // Für gescheitertes Rendering gibt es keinen Filter; liegen alle Seiten nur an der Wartegrenze, passt deren Filter.
        f.queries.push(if run.sum("wait_limit").all == failed.all {
            view("JavaScript", WAIT_LIMIT_FILTER)
        } else {
            view("Internal", "HTML")
        });
        out.push(f);
    }

    let blocked = run.sum("blocked_resources");
    if blocked.all > 0 {
        let mut f = run.finding(
            Code::BlockedResources,
            "blocked_resources",
            run.share(blocked),
            None,
        );
        f.queries
            .push(view("JavaScript", "Pages With Blocked Resources"));
        out.push(f);
    }

    let (queued, depth) = (run.sum("queued"), run.sum("depth_limit"));
    let by_url_limit = meta.end_reason == Some(EndReason::LimitReached);
    if (by_url_limit && queued.all > 0) || depth.all > 0 {
        // Eine Zahl, eine Liste: Beendete das URL-Limit den Crawl, zählt die Restwarteschlange, sonst das Tiefenlimit.
        let (key, tally, report) = if by_url_limit && queued.all > 0 {
            ("queued", queued, "Queued URLs")
        } else {
            ("depth_limit", depth, "Crawl Overview")
        };
        let share = percent(tally.all, tally.all + run.base(run.sum("answered")));
        let mut f = run.finding(Code::LimitReached, key, share, None);
        f.details = vec![
            ("queue_remaining", queued.all),
            ("discarded_depth_limit", depth.all),
            ("ended_by_url_limit", u64::from(by_url_limit)),
        ];
        f.report = Some(report);
        out.push(f);
    }

    let scope = run.sum("scope");
    let share = percent(scope.all, run.sum("found").all);
    if scope.all > 0 && share >= 20.0 {
        let mut f = run.finding(Code::ScopeExcluded, "scope", share, None);
        f.details = run.all(&[
            "found",
            "excluded",
            "not_included",
            "outside_scope",
            "position_rule",
        ]);
        f.report = Some("Crawl Overview");
        out.push(f);
    }
    Ok(out)
}

/// Ergänzt Beispiele, Gesamtzahlen der Ansichten und die genaue Abfrage.
fn complete(
    tabs: &[TabDef],
    file: &CrawlFile,
    cfg: &CrawlConfig,
    search: Option<&str>,
    finding: &mut Finding,
) -> Result<(), DiagnoseError> {
    let conn = file.conn();
    let mut stmt = conn.prepare(&format!(
        "SELECT u.address FROM urls u WHERE {} ORDER BY u.id LIMIT {MAX_EXAMPLES}",
        finding.cond
    ))?;
    finding.examples = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for q in &mut finding.queries {
        let mut query = ViewQuery::new(q.tab, q.filter);
        query.columns = ColumnSelection::Named(vec!["Address".into()]);
        query.search = search.map(|s| SearchSpec::Simple(s.to_string()));
        query.limit = 1;
        let page = views::query_view_in(tabs, file, cfg, &query)?;
        q.total = page.total;
    }
    // `query` nennt den größten Filter, `query.more` die übrigen.
    finding.queries.sort_by_key(|q| std::cmp::Reverse(q.total));
    // Die Ursache ist eine Teilmenge jeder genannten Ansicht: gleiche Zahl heißt gleiche URLs.
    let exact = match finding.report {
        Some(report) => report == "Queued URLs" && search.is_none(),
        // Eine Schleife aus mehreren URLs steht auch im Filter der Ketten (ONPAGE-060): Dann ist die Summe größer.
        None => finding.queries.iter().map(|q| q.total).sum::<u64>() == finding.urls,
    };
    if !exact && finding.urls > 0 {
        finding.sql = Some(format!(
            "SELECT u.address FROM urls u WHERE {} ORDER BY u.id",
            finding.cond
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AGENT-022
    #[test]
    fn hosts_come_from_the_origin_and_ports_are_optional() {
        assert_eq!(host_of("https://b.diag.test:8443"), "b.diag.test:8443");
        assert_eq!(without_port("b.diag.test:8443"), "b.diag.test");
        assert_eq!(without_port("b.diag.test"), "b.diag.test");
        assert_eq!(without_port("[::1]"), "[::1]");
        assert_eq!(without_port("[::1]:80"), "[::1]");
        assert_eq!(quote("a'b"), "'a''b'");
    }

    // spec: AGENT-022
    // Die Bedingungen hängen an Filternamen der Tabs; fehlt einer, zählte die Diagnose still 0.
    #[test]
    fn every_filter_named_by_the_diagnosis_exists() {
        let tabs = crate::tabs::all();
        for (tab, filter) in [
            (TAB, "Blocked by Robots.txt"),
            (TAB, "No Response"),
            (TAB, "Client Error (4XX)"),
            (TAB, "Server Error (5XX)"),
            (TAB, "Internal Redirect Chain"),
            (TAB, "Internal Redirect Loop"),
            ("Internal", "HTML"),
            ("JavaScript", "Pages With Blocked Resources"),
            ("JavaScript", WAIT_LIMIT_FILTER),
        ] {
            assert!(
                filter_condition(&tabs, tab, filter).is_some(),
                "{tab}: {filter}"
            );
        }
    }
}

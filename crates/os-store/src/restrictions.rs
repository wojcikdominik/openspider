//! Abweisungszähler und Einschränkungen im Manifest (01 CRAWL-154, Schema v9), dazu die Zähler der externen
//! Prüfungen und der Ressourcengrenzen (01 CRAWL-156/157, Schema v11).
//!
//! Die Zähler sagen, wie viele **verschiedene interne URLs** aus welchem Grund nicht abgerufen wurden, und daraus, ob
//! ein Crawl eingeschränkt ist (`restricted`). Sie entstehen aus der Crawl-Datei, nicht aus einem eigenen Gedächtnis:
//!
//! * Eine abgewiesene URL steht mit ihrem Grund (`urls.not_crawled_reason`, Zustand `discovered`) in der Datei; gezählt
//!   wird sie unter diesem Grund, solange sie nicht abgerufen ist. Wird sie später über einen anderen Weg doch eingereiht,
//!   verliert sie den Grund. Welche der drei URL-Grenzen hinter `url_limit` steht, hält das Flag
//!   [`os_model::ext::FLAG_URL_LIMIT`] fest (ab Schema 9; ältere Zeilen siehe [`legacy_url_limit_kind`]).
//! * Gesperrte URLs (robots.txt, nicht erreichbare robots.txt, Zielschutz) sind bearbeitete Zeilen ohne Antwort
//!   (`status_code = 0`) mit ihrem `no_response_reason`.
//! * Abgeschnittene Seiten und gekappte Links stehen als URL-Flags ([`os_model::ext::FLAG_BODY_TRUNCATED`],
//!   [`os_model::ext::FLAG_LINKS_CAPPED`]), die der Writer aus den Zusatzfakten pflegt.
//! * Die Warteschlange ist die Tabelle `queue` (auch zurückgestellte Einträge stehen dort).
//!
//! Gebildet werden die Werte, wenn der Zustand auf `Paused`, `Completed` oder `Failed` wechselt ([`on_state`], aus dem
//! Writer und aus [`crate::meta::set_meta`] in derselben Transaktion), und in `crawl_meta` abgelegt; der Wechsel auf
//! `Running` entfernt sie. `q_manifest` liest sie nur außerhalb von `Running`.
//!
//! Musterdeckel und Fallenwächter (CRAWL-152/153): Die Gründe `pattern_cap` und `trap_guard` speisen
//! `discarded_pattern_cap` und `discarded_trap_guard`; `trap_patterns` zählt die verschiedenen Muster der Tabelle
//! `trap_evidence` mit einem Signal, das bremst.
//!
//! **Eigene Liste [`SKIP_KEYS`]:** Ein erschöpftes Budget oder eine Ressourcengrenze ist keine Lücke der eigenen Website und
//! setzt `restricted` nicht (CRAWL-156, CRAWL-157). Diese Zähler stehen deshalb in [`Skips`], nicht in [`Restrictions`];
//! gebildet, abgelegt und entfernt werden sie mit denselben Zustandswechseln. Sie beschreiben immer den heutigen Stand der
//! Datei: „Neu crawlen“ und das Entfernen von URLs frischen sie auf ([`refresh_skips`]).

use os_model::ResourceKind;
use rusqlite::{params, Connection, OptionalExtension};

use crate::error::StoreError;

/// `crawl_events.code`: Der Crawl hat einen nicht antwortenden Host aufgegeben (CRAWL-149). Die Meldung beginnt mit
/// `Host <host>: `.
pub const HOST_ABANDONED: &str = "host_abandoned";

/// Die Manifest-Schlüssel aus CRAWL-154 in der Reihenfolge der Spec-Tabelle.
pub const KEYS: &[&str] = &[
    "queue_remaining",
    "discarded_depth_limit",
    "discarded_folder_depth",
    "discarded_query_params",
    "discarded_url_length",
    "discarded_redirect_limit",
    "discarded_pattern_cap",
    "discarded_trap_guard",
    "discarded_session_guard",
    "blocked_robots_unreachable",
    "pages_truncated",
    "pages_links_capped",
    "hosts_given_up",
    "blocked_robots",
    "blocked_private_target",
    "trap_patterns",
    "restricted",
];

/// Gründe (`urls.not_crawled_reason`), die einen `discarded_*`-Zähler speisen: Grund → Schlüssel. `url_limit` verteilt
/// sich über das Flag auf drei Schlüssel; `list_mode_depth` zählt nur jenseits einer eingestellten Tiefe > 0 (siehe
/// [`compute`]).
pub const DISCARD_REASONS: &[(&str, &str)] = &[
    ("depth_limit", "discarded_depth_limit"),
    ("redirect_limit", "discarded_redirect_limit"),
    ("session_guard", "discarded_session_guard"),
    ("pattern_cap", "discarded_pattern_cap"),
    ("trap_guard", "discarded_trap_guard"),
];

/// Die Manifest-Schlüssel aus CRAWL-156 und CRAWL-157: externe Prüfungen und Ressourcengrenzen, ohne Einfluss auf
/// `restricted`.
pub const SKIP_KEYS: &[&str] = &[
    "external_urls_checked",
    "external_urls_skipped",
    "skipped_images",
    "skipped_css",
    "skipped_javascript",
    "skipped_media",
];

/// Die Werte eines Crawls zu einem Zeitpunkt (Ende oder Pause).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Restrictions {
    /// Interne URLs, die noch auf ihren Abruf warten (Seiten und Ressourcen, auch zurückgestellte).
    pub queue_remaining: u64,
    /// Wegen der Crawl-Tiefe nicht abgerufen (CRAWL-067); die Tiefe 0 des Listenmodus zählt nicht.
    pub discarded_depth_limit: u64,
    /// Wegen der Ordnertiefe (CRAWL-069).
    pub discarded_folder_depth: u64,
    /// Wegen der Zahl der Query-Parameter (CRAWL-070).
    pub discarded_query_params: u64,
    /// Wegen der URL-Länge (CRAWL-073).
    pub discarded_url_length: u64,
    /// Weil die Höchstzahl der Weiterleitungen erreicht war (CRAWL-072).
    pub discarded_redirect_limit: u64,
    /// Wegen des Musterdeckels (CRAWL-152).
    pub discarded_pattern_cap: u64,
    /// Wegen einer Bremse des Fallenwächters (CRAWL-153).
    pub discarded_trap_guard: u64,
    /// Wegen des Session-Schutzes bei Formular-Anmeldung.
    pub discarded_session_guard: u64,
    /// Gesperrt, weil die robots.txt des Hosts nicht erreichbar war (CRAWL-100).
    pub blocked_robots_unreachable: u64,
    /// Abgerufene interne HTML-Seiten mit abgeschnittenem Body (CRAWL-075).
    pub pages_truncated: u64,
    /// Abgerufene interne Seiten, bei denen „Max. Links pro URL“ Links verworfen hat (CRAWL-074).
    pub pages_links_capped: u64,
    /// Nach CRAWL-149 aufgegebene interne Hosts, von denen noch URLs ohne Antwort in der Datei stehen; `None` nur ohne
    /// berechneten Stand.
    pub hosts_given_up: Option<u64>,
    /// Von einer Regel der robots.txt gesperrte interne URLs (geprüft bis zum Ende).
    pub blocked_robots: u64,
    /// Vom Zielschutz abgelehnte interne URLs (OUT-275).
    pub blocked_private_target: u64,
    /// Verschiedene gebremste Muster (CRAWL-153).
    pub trap_patterns: u64,
}

impl Restrictions {
    /// `true`, wenn einer der Werte, die eine Lücke im Linkgraphen bedeuten, größer als 0 ist.
    pub fn restricted(&self) -> bool {
        [
            self.queue_remaining,
            self.discarded_depth_limit,
            self.discarded_folder_depth,
            self.discarded_query_params,
            self.discarded_url_length,
            self.discarded_redirect_limit,
            self.discarded_pattern_cap,
            self.discarded_trap_guard,
            self.discarded_session_guard,
            self.blocked_robots_unreachable,
            self.pages_truncated,
            self.pages_links_capped,
            self.hosts_given_up.unwrap_or(0),
        ]
        .into_iter()
        .any(|v| v > 0)
    }

    /// Schlüssel und Wert in der Reihenfolge von [`KEYS`] (`None` = NULL).
    pub fn entries(&self) -> Vec<(&'static str, Option<String>)> {
        let n = |v: u64| Some(v.to_string());
        vec![
            ("queue_remaining", n(self.queue_remaining)),
            ("discarded_depth_limit", n(self.discarded_depth_limit)),
            ("discarded_folder_depth", n(self.discarded_folder_depth)),
            ("discarded_query_params", n(self.discarded_query_params)),
            ("discarded_url_length", n(self.discarded_url_length)),
            ("discarded_redirect_limit", n(self.discarded_redirect_limit)),
            ("discarded_pattern_cap", n(self.discarded_pattern_cap)),
            ("discarded_trap_guard", n(self.discarded_trap_guard)),
            ("discarded_session_guard", n(self.discarded_session_guard)),
            (
                "blocked_robots_unreachable",
                n(self.blocked_robots_unreachable),
            ),
            ("pages_truncated", n(self.pages_truncated)),
            ("pages_links_capped", n(self.pages_links_capped)),
            ("hosts_given_up", self.hosts_given_up.map(|v| v.to_string())),
            ("blocked_robots", n(self.blocked_robots)),
            ("blocked_private_target", n(self.blocked_private_target)),
            ("trap_patterns", n(self.trap_patterns)),
            ("restricted", Some(u8::from(self.restricted()).to_string())),
        ]
    }
}

/// Externe Prüfungen und übersprungene Ressourcen (CRAWL-156/157) zu einem Zeitpunkt (Ende oder Pause).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Skips {
    /// Externe URLs mit versuchtem Abruf; per robots.txt gesperrte und vom Zielschutz
    /// abgelehnte zählen nicht, Abrufe von robots.txt und Sitemaps nie.
    pub external_urls_checked: u64,
    /// Wegen eines Budgets nicht geprüft (Grund `external_budget`).
    pub external_urls_skipped: u64,
    /// Wegen `limits.max_image_urls` nicht abgerufen.
    pub skipped_images: u64,
    /// Wegen `limits.max_css_urls` nicht abgerufen.
    pub skipped_css: u64,
    /// Wegen `limits.max_javascript_urls` nicht abgerufen.
    pub skipped_javascript: u64,
    /// Wegen `limits.max_media_urls` nicht abgerufen.
    pub skipped_media: u64,
}

impl Skips {
    /// Schlüssel und Wert in der Reihenfolge von [`SKIP_KEYS`].
    pub fn entries(&self) -> [(&'static str, u64); 6] {
        [
            ("external_urls_checked", self.external_urls_checked),
            ("external_urls_skipped", self.external_urls_skipped),
            ("skipped_images", self.skipped_images),
            ("skipped_css", self.skipped_css),
            ("skipped_javascript", self.skipped_javascript),
            ("skipped_media", self.skipped_media),
        ]
    }
}

fn count(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

/// Bildet die Werte aus dem aktuellen Stand der Crawl-Datei.
pub fn compute(conn: &Connection) -> Result<Restrictions, StoreError> {
    let mut r = Restrictions::default();

    // Abgewiesene interne URLs, die nicht abgerufen sind (der Grund steht nur an Zeilen im Zustand `discovered`). Eine
    // Fragment-URL ohne eigenen Abruf (Zusatzfakt `crawl.fragment_base`) ist dieselbe Adresse wie ihre Basis und zählt
    // nicht ein zweites Mal.
    let mut discards = conn.prepare_cached(
        "SELECT u.not_crawled_reason, MAX(u.crawl_depth), f.value, COUNT(*) \
           FROM urls u LEFT JOIN url_flags f ON f.url_id = u.id AND f.flag = ?1 \
          WHERE u.state = 'discovered' AND u.is_internal = 1 \
            AND u.not_crawled_reason IN ('depth_limit', 'list_mode_depth', 'redirect_limit', 'session_guard', 'url_limit', \
                                         'pattern_cap', 'trap_guard') \
            AND NOT EXISTS (SELECT 1 FROM url_ext_data d \
                             WHERE d.url_id = u.id \
                               AND d.key_id = (SELECT id FROM ext_keys WHERE key = 'crawl.fragment_base')) \
          GROUP BY u.not_crawled_reason, u.crawl_depth >= 2, f.value",
    )?;
    let rows = discards.query_map([os_model::ext::FLAG_URL_LIMIT], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<i64>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, i64>(3)?,
        ))
    })?;
    let mut legacy = false;
    for row in rows {
        let (reason, depth, kind, n) = row?;
        let n = count(n);
        match reason.as_str() {
            "depth_limit" => r.discarded_depth_limit += n,
            // Listenmodus (CRAWL-028): Tiefe 0 ist die Vorgabe und keine Lücke; jenseits einer eingestellten Tiefe > 0
            // (die abgewiesene URL liegt dann mindestens auf Tiefe 2) zählt sie wie im Spider-Modus.
            "list_mode_depth" if depth.is_some_and(|d| d >= 2) => r.discarded_depth_limit += n,
            "list_mode_depth" => {}
            "redirect_limit" => r.discarded_redirect_limit += n,
            "session_guard" => r.discarded_session_guard += n,
            "pattern_cap" => r.discarded_pattern_cap += n,
            "trap_guard" => r.discarded_trap_guard += n,
            "url_limit" => match kind.as_deref() {
                Some(os_model::ext::URL_LIMIT_FOLDER_DEPTH) => r.discarded_folder_depth += n,
                Some(os_model::ext::URL_LIMIT_QUERY_PARAMS) => r.discarded_query_params += n,
                Some(os_model::ext::URL_LIMIT_URL_LENGTH) => r.discarded_url_length += n,
                _ => legacy = true,
            },
            // `external_budget` und `resource_limit` zählen in [`compute_skips`]; die Abfrage nennt keine weiteren Gründe.
            _ => {}
        }
    }
    if legacy {
        count_legacy_url_limits(conn, &mut r)?;
    }

    r.queue_remaining = count(conn.query_row(
        "SELECT COUNT(*) FROM queue q JOIN urls u ON u.id = q.url_id WHERE u.is_internal = 1",
        [],
        |row| row.get(0),
    )?);

    // Gesperrte interne URLs: bearbeitet, ohne Antwort. Im Modus „Ignorieren, aber melden“ (CRAWL-099) sind sie
    // abgerufen und tragen keinen dieser Gründe.
    let (robots, unreachable, private): (i64, i64, i64) = conn.query_row(
        "SELECT COALESCE(SUM(no_response_reason = 'blocked_by_robots'), 0), \
                COALESCE(SUM(no_response_reason = 'blocked_by_robots_unreachable'), 0), \
                COALESCE(SUM(no_response_reason = 'blocked_private_target'), 0) \
           FROM urls WHERE status_code = 0 AND is_internal = 1 AND state = 'done'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    r.blocked_robots = count(robots);
    r.blocked_robots_unreachable = count(unreachable);
    r.blocked_private_target = count(private);

    let flagged = |flag: &str, html_only: bool| -> Result<u64, StoreError> {
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM url_flags f JOIN urls u ON u.id = f.url_id \
              WHERE f.flag = ?1 AND u.is_internal = 1 AND u.state = 'done' \
                AND (?2 = 0 OR (u.content_class = 'HTML' \
                                AND NOT EXISTS (SELECT 1 FROM url_flags x \
                                                 WHERE x.url_id = u.id AND x.flag = ?3)))",
            params![flag, html_only, os_model::ext::FLAG_EXTERNAL_CHECK],
            |row| row.get(0),
        )?;
        Ok(count(n))
    };
    // Eine externe Prüfung auf dem eigenen Host endet an ihrer eigenen Body-Grenze; ihre Links werden ohnehin nicht gelesen.
    r.pages_truncated = flagged(os_model::ext::FLAG_BODY_TRUNCATED, true)?;
    r.pages_links_capped = flagged(os_model::ext::FLAG_LINKS_CAPPED, false)?;

    // Dieselbe Zahl wie `SELECT count(DISTINCT pattern) FROM q_trap_evidence WHERE braked = 1`.
    r.trap_patterns = count(conn.query_row(
        "SELECT COUNT(DISTINCT pattern) FROM trap_evidence WHERE signal <> 'level'",
        [],
        |row| row.get(0),
    )?);

    r.hosts_given_up = Some(hosts_given_up(conn)?);
    Ok(r)
}

/// Aufgegebene interne Hosts (CRAWL-149). Ein Host, dessen URLs später doch geantwortet haben, zählt nicht mehr.
fn hosts_given_up(conn: &Connection) -> Result<u64, StoreError> {
    let mut stmt = conn.prepare_cached("SELECT message FROM crawl_events WHERE code = ?1")?;
    let hosts = stmt
        .query_map([HOST_ABANDONED], |row| row.get::<_, String>(0))?
        .filter_map(|message| match message {
            Ok(m) => {
                let host = m.strip_prefix("Host ")?.split_once(": ")?.0;
                Some(Ok(host.to_string()))
            }
            Err(e) => Some(Err(e)),
        })
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    let mut open = conn.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM urls WHERE is_internal = 1 AND state = 'done' AND status_code = 0 \
                         AND discovered_via <> 'robots_txt' \
                         AND origin IN ('http://' || ?1, 'https://' || ?1))",
    )?;
    let mut n = 0;
    for host in hosts {
        n += u64::from(open.query_row([&host], |row| row.get::<_, bool>(0))?);
    }
    Ok(n)
}

/// Externe Prüfungen mit versuchtem Abruf. Das `+` vor `state` hält SQLite davon ab, über `urls_state` jede abgerufene
/// Zeile aus der breiten Tabelle zu lesen (bei 1 Mio. Seiten rund 10 s im letzten Schreibaufruf des Crawls, PERF-003);
/// gelesen werden so nur die externen Zeilen (`urls_class`) und die mit der Flagge.
const EXTERNAL_CHECKED_SQL: &str = "SELECT COUNT(*) FROM urls \
      WHERE +state = 'done' \
        AND (is_internal = 0 OR id IN (SELECT url_id FROM url_flags WHERE flag = ?1 AND value IS NULL)) \
        AND COALESCE(no_response_reason, '') \
            NOT IN ('blocked_by_robots', 'blocked_by_robots_unreachable', 'blocked_private_target') \
        AND discovered_via <> 'robots_txt' \
        AND NOT (discovered_via = 'sitemap' \
                 AND id IN (SELECT url_id FROM sitemaps WHERE url_id IS NOT NULL))";

/// Bildet die Zähler aus CRAWL-156 und CRAWL-157 aus dem aktuellen Stand der Crawl-Datei.
///
/// Eine URL des eigenen Hosts außerhalb des Startordners ist intern gespeichert, aber eine externe Prüfung (Klärung 1 zu
/// S4/S5); die Flagge [`os_model::ext::FLAG_EXTERNAL_CHECK`] kennzeichnet sie (mit Wert: Ziel einer weitergeleiteten
/// Ressource, das nicht als externe Prüfung zählt). Von robots.txt oder vom Zielschutz verhinderte
/// Abrufe zählen nicht als geprüft (Klärung 3). `external_urls_skipped` geht allein nach dem Grund.
pub fn compute_skips(conn: &Connection) -> Result<Skips, StoreError> {
    let mut s = Skips {
        external_urls_checked: count(conn.query_row(
            EXTERNAL_CHECKED_SQL,
            [os_model::ext::FLAG_EXTERNAL_CHECK],
            |row| row.get(0),
        )?),
        ..Skips::default()
    };
    // Wie in [`compute`]: Eine Fragment-URL ohne eigenen Abruf zählt nicht neben ihrer Basis.
    let mut stmt = conn.prepare_cached(
        "SELECT u.not_crawled_reason, f.value, COUNT(*) \
           FROM urls u LEFT JOIN url_flags f ON f.url_id = u.id AND f.flag = ?1 \
          WHERE u.state = 'discovered' AND u.not_crawled_reason IN ('external_budget', 'resource_limit') \
            AND NOT EXISTS (SELECT 1 FROM url_ext_data d \
                             WHERE d.url_id = u.id \
                               AND d.key_id = (SELECT id FROM ext_keys WHERE key = 'crawl.fragment_base')) \
          GROUP BY u.not_crawled_reason, f.value",
    )?;
    let rows = stmt.query_map([os_model::ext::FLAG_RESOURCE_LIMIT], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (reason, kind, n) = row?;
        let n = count(n);
        if reason == "external_budget" {
            s.external_urls_skipped += n;
            continue;
        }
        match kind.and_then(|k| k.parse::<ResourceKind>().ok()) {
            Some(ResourceKind::Images) => s.skipped_images += n,
            Some(ResourceKind::Css) => s.skipped_css += n,
            Some(ResourceKind::JavaScript) => s.skipped_javascript += n,
            Some(ResourceKind::Media) => s.skipped_media += n,
            None => {}
        }
    }
    Ok(s)
}

/// Zeilen mit Grund `url_limit` ohne Flag stammen aus einer Datei, die vor Schema 9 begonnen und danach fortgesetzt wurde.
/// Welche Grenze es war, ergibt sich dann aus der gespeicherten URL und den Grenzen der eingebetteten Konfiguration in der
/// Reihenfolge der Prüfung (Ordnertiefe, Parameterzahl, URL-Länge). Passt keine Grenze mehr (in der Pause gelockert),
/// zählt die Zeile nicht.
fn count_legacy_url_limits(conn: &Connection, r: &mut Restrictions) -> Result<(), StoreError> {
    let text: Option<String> = conn
        .query_row(
            "SELECT osconfig FROM crawl_config WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let Some(limits) = text
        .and_then(|t| os_model::CrawlConfig::from_toml_str(&t).ok())
        .map(|c| c.limits)
    else {
        return Ok(());
    };
    let mut stmt = conn.prepare(
        "SELECT u.url, u.folder_depth FROM urls u \
          WHERE u.state = 'discovered' AND u.is_internal = 1 AND u.not_crawled_reason = 'url_limit' \
            AND NOT EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = ?1) \
            AND NOT EXISTS (SELECT 1 FROM url_ext_data d \
                             WHERE d.url_id = u.id \
                               AND d.key_id = (SELECT id FROM ext_keys WHERE key = 'crawl.fragment_base'))",
    )?;
    let rows = stmt.query_map([os_model::ext::FLAG_URL_LIMIT], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (url, folder_depth) = row?;
        match legacy_url_limit_kind(&limits, &url, folder_depth) {
            Some(os_model::ext::URL_LIMIT_FOLDER_DEPTH) => r.discarded_folder_depth += 1,
            Some(os_model::ext::URL_LIMIT_QUERY_PARAMS) => r.discarded_query_params += 1,
            Some(_) => r.discarded_url_length += 1,
            None => {}
        }
    }
    Ok(())
}

/// Grenze einer `url_limit`-Zeile ohne Flag, wie die Prüfung der Engine sie anwendet: Ordnertiefe (gespeichert),
/// durch `&` getrennte nicht leere Paare der Query, Länge der kodierten URL.
pub fn legacy_url_limit_kind(
    limits: &os_model::LimitsConfig,
    url: &str,
    folder_depth: i64,
) -> Option<&'static str> {
    let without_fragment = url.split('#').next().unwrap_or(url);
    let query_count = without_fragment
        .split_once('?')
        .map_or(0, |(_, q)| q.split('&').filter(|p| !p.is_empty()).count());
    if limits
        .max_folder_depth
        .is_some_and(|max| max != 0 && folder_depth > i64::from(max))
    {
        Some(os_model::ext::URL_LIMIT_FOLDER_DEPTH)
    } else if limits
        .max_query_params
        .is_some_and(|max| query_count > max as usize)
    {
        Some(os_model::ext::URL_LIMIT_QUERY_PARAMS)
    } else if limits.max_url_length != 0 && url.len() > limits.max_url_length as usize {
        Some(os_model::ext::URL_LIMIT_URL_LENGTH)
    } else {
        None
    }
}

/// Schreibt die Werte in `crawl_meta` (Upsert).
pub fn stamp(conn: &Connection) -> Result<Restrictions, StoreError> {
    let r = compute(conn)?;
    let mut put = conn.prepare_cached(
        "INSERT INTO crawl_meta (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )?;
    let mut remove = conn.prepare_cached("DELETE FROM crawl_meta WHERE key = ?1")?;
    for (key, value) in r.entries() {
        match value {
            Some(v) => put.execute(params![key, v])?,
            None => remove.execute([key])?,
        };
    }
    for (key, value) in compute_skips(conn)?.entries() {
        put.execute(params![key, value.to_string()])?;
    }
    Ok(r)
}

/// Bildet die Zähler aus [`SKIP_KEYS`] neu, wenn sich die Datei ohne Zustandswechsel geändert hat (CRAWL-156, Nachtrag
/// Punkt 6). Fehlende Werte (laufender Crawl, Datei einer älteren Version) bleiben `NULL`.
pub fn refresh_skips(conn: &Connection) -> Result<(), StoreError> {
    let mut set = conn.prepare_cached("UPDATE crawl_meta SET value = ?2 WHERE key = ?1")?;
    for (key, value) in compute_skips(conn)?.entries() {
        set.execute(params![key, value.to_string()])?;
    }
    Ok(())
}

/// Entfernt die Werte (Beginn eines Laufs: während `Running` gibt es keine).
pub fn clear(conn: &Connection) -> Result<(), StoreError> {
    let mut remove = conn.prepare_cached("DELETE FROM crawl_meta WHERE key = ?1")?;
    for key in KEYS.iter().chain(SKIP_KEYS) {
        remove.execute([key])?;
    }
    Ok(())
}

/// Folge eines Zustandswechsels (`crawl_meta.state`): `Running` entfernt die Werte, `Paused`, `Completed` und `Failed`
/// bilden sie neu; andere Zustände (`Incomplete`) lassen sie unverändert.
pub fn on_state(conn: &Connection, state: &str) -> Result<(), StoreError> {
    use os_model::CrawlState;
    // Eine Verbindung auf einem älteren Schema (Werkzeuge und Tests vor der Migration) kennt Schlüssel und Tabellen nicht.
    if crate::schema::user_version(conn)? < 11 {
        return Ok(());
    }
    match state.parse::<CrawlState>() {
        Ok(CrawlState::Running) => clear(conn),
        Ok(CrawlState::Paused | CrawlState::Completed | CrawlState::Failed) => {
            stamp(conn).map(|_| ())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::time::IdSource as _;

    // spec: PERF-003, CRAWL-156
    #[test]
    fn counting_the_external_checks_does_not_read_every_fetched_row() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plan.ospider");
        let at = os_model::Timestamp::from_db("2026-01-01T00:00:00.000Z").unwrap();
        let init = crate::CrawlInit {
            crawl_id: os_model::SeededIds::new(1).new_crawl_id(at),
            mode: os_model::CrawlMode::Spider,
            start_url: Some("https://site.test/".into()),
            list_source: None,
            project: "Projekt".into(),
            name: "Plan".into(),
            config: os_model::CrawlConfig::default(),
            created_at: at,
        };
        let file = crate::CrawlFile::create(&path, &init, crate::StorageProfile::Balanced).unwrap();
        let mut stmt = file
            .conn()
            .prepare(&format!("EXPLAIN QUERY PLAN {EXTERNAL_CHECKED_SQL}"))
            .unwrap();
        let plan: Vec<String> = stmt
            .query_map([os_model::ext::FLAG_EXTERNAL_CHECK], |r| r.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let plan = plan.join(" | ");
        assert!(plan.contains("urls_class (is_internal=?)"), "{plan}");
        assert!(!plan.contains("urls_state"), "{plan}");
        assert!(!plan.contains("SCAN urls"), "{plan}");
    }
}

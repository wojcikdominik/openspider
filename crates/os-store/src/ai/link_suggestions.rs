//! Interne Linkvorschläge (08 AI-090 bis AI-093), Tabelle `ai_link_suggestions`: je Paar (Quelle, Ziel) eine Zeile.
//!
//! Die Tabelle hat keine Spalten für Passung, Rang und Review. Diese Angaben stehen mit dem Satz als JSON-Objekt in
//! `context` ([`Details`]); `anchor` und `similarity` haben eigene Spalten. `status` ist [`STATUS_VALID`],
//! [`STATUS_NO_VALID`], [`STATUS_NONE`] oder ein Status aus AI-020.
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::params;
use serde_json::{json, Value};

use super::cache::{self, CacheRow};
use super::requests::{insert_with_details, RequestDetails, RequestRecord};
use super::suggestions::ReviewStatus;
use crate::StoreError;

/// Verbindungstyp, damit Aufrufer ohne eigene `rusqlite`-Abhängigkeit ihn benennen können.
pub type Connection = rusqlite::Connection;

pub const TABLE: &str = "ai_link_suggestions";

/// Geprüfter Vorschlag.
pub const STATUS_VALID: &str = "Valid";
/// Keine Antwort bestand die lokale Prüfung.
pub const STATUS_NO_VALID: &str = "No valid suggestion";
/// Das Modell fand keine passende Stelle.
pub const STATUS_NONE: &str = "No suggestion";
/// Noch nicht bearbeitet (AI-020).
pub const STATUS_PENDING: &str = "Pending";

/// Schlüssel in `crawl_meta`: Einstellungen des letzten Laufs (JSON, Felder aus `os_ai::tasks::links::LinkSettings`).
pub const SETTINGS_KEY: &str = "ai.links.settings";

/// Grenzen der Ansicht (AI-091, AI-093); sie wirken ohne neuen Lauf.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// Mindestpassung der Standardansicht.
    pub min_fit: f64,
    pub per_target: usize,
    pub per_source: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            min_fit: 0.6,
            per_target: 5,
            per_source: 3,
        }
    }
}

impl Limits {
    /// Liest die Grenzen aus den gespeicherten Einstellungen; Fehlendes hat den Standardwert.
    pub fn from_settings(json: Option<&str>) -> Self {
        let value: Value = json
            .and_then(|j| serde_json::from_str(j).ok())
            .unwrap_or_default();
        let default = Self::default();
        let count = |key: &str, default: usize| {
            value[key]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(default)
        };
        Self {
            min_fit: value["minFit"].as_f64().unwrap_or(default.min_fit),
            per_target: count("maxPerTarget", default.per_target),
            per_source: count("maxPerSource", default.per_source),
        }
    }
}

/// Gespeicherte Einstellungen des letzten Laufs (JSON).
pub fn settings(conn: &Connection) -> Result<Option<String>, StoreError> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row(
            "SELECT value FROM crawl_meta WHERE key = ?1",
            [SETTINGS_KEY],
            |r| r.get(0),
        )
        .optional()?)
}

/// Speichert die Einstellungen als JSON.
pub fn set_settings(conn: &Connection, json: &str) -> Result<(), StoreError> {
    crate::meta::set_meta(conn, SETTINGS_KEY, json)
}

/// Seite, die Quelle oder Ziel sein kann: internes HTML mit Status 200, indexierbar.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinkPage {
    pub url_id: i64,
    pub address: String,
    pub title: Option<String>,
    pub h1: Option<String>,
    pub description: Option<String>,
    /// 1–100; `None` ohne Crawl-Analyse.
    pub link_score: Option<i64>,
    pub unique_inlinks: i64,
    /// Aus Sitemaps oder APIs bekannt, ohne internen Verweis.
    pub orphan: bool,
}

const LINK_SCORE: &str = "(SELECT d.v_int FROM url_ext_data d JOIN ext_keys k ON k.id = d.key_id \
     WHERE d.url_id = u.id AND k.key = 'linkscore.score')";

/// Seiten für Quellen und Ziele, nach Kennung. Orphans: Kennzeichen der Sitemap-Analyse oder Daten aus der Search Console bzw.
/// Analytics ohne internen Verweis (wie die Filter „Orphan URLs“).
pub fn pages(conn: &Connection) -> Result<Vec<LinkPage>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT u.id, u.address, u.title_1, u.h1_1, u.meta_desc_1, {LINK_SCORE}, COALESCE(c.unique_inlinks, 0), \
           EXISTS (SELECT 1 FROM url_flags f WHERE f.url_id = u.id AND f.flag = 'orphan') \
           OR (u.discovered_via NOT IN ('start', 'list_input', 'redirect') \
               AND COALESCE(c.inlinks_all, 0) - COALESCE(c.self_inlinks, 0) <= 0 \
               AND EXISTS (SELECT 1 FROM api_values a WHERE a.url_id = u.id AND a.source IN ('gsc', 'ga4'))) \
         FROM urls u LEFT JOIN url_counters c ON c.url_id = u.id \
         WHERE u.is_internal = 1 AND u.in_tables = 1 AND u.content_class = 'HTML' AND u.status_code = 200 \
           AND u.indexability = 'Indexable' ORDER BY u.id"
    ))?;
    let rows = stmt.query_map([], |r| {
        Ok(LinkPage {
            url_id: r.get(0)?,
            address: r.get(1)?,
            title: r.get(2)?,
            h1: r.get(3)?,
            description: r.get(4)?,
            link_score: r.get(5)?,
            unique_inlinks: r.get(6)?,
            orphan: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Weiterleitungen und Canonicals aller URLs, für die Auflösung eines Links bis zur Zielseite.
#[derive(Debug, Default)]
pub struct Routes(HashMap<i64, i64>);

impl Routes {
    pub fn load(conn: &Connection) -> Result<Self, StoreError> {
        let mut stmt = conn.prepare(
            "SELECT id, CASE WHEN redirect_type IS NOT NULL OR status_code BETWEEN 300 AND 399 \
               THEN redirect_target_id ELSE canonical_target_id END FROM urls \
             WHERE redirect_target_id IS NOT NULL OR canonical_target_id IS NOT NULL",
        )?;
        let mut rows = stmt.query([])?;
        let mut next = HashMap::new();
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            if let Some(to) = r.get::<_, Option<i64>>(1)?.filter(|to| *to != id) {
                next.insert(id, to);
            }
        }
        Ok(Self(next))
    }

    /// Alle Adressen auf dem Weg ab `id` (mit `id`), höchstens zehn Schritte wie beim Link Score (TECH-145).
    pub fn path(&self, id: i64) -> Vec<i64> {
        let mut path = vec![id];
        while let Some(&next) = self.0.get(&path[path.len() - 1]) {
            if path.len() > 10 || path.contains(&next) {
                break;
            }
            path.push(next);
        }
        path
    }
}

/// Interne Verweise `Quelle → Ziele`, auch über Weiterleitung und Canonical aufgelöst.
pub fn linked_targets(
    conn: &Connection,
    routes: &Routes,
    targets: &BTreeSet<i64>,
) -> Result<BTreeSet<(i64, i64)>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT source_id, target_id FROM links \
         WHERE link_type = 'Hyperlink' AND target_id IS NOT NULL",
    )?;
    let mut rows = stmt.query([])?;
    let mut resolved: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut out = BTreeSet::new();
    while let Some(r) = rows.next()? {
        let (source, target): (i64, i64) = (r.get(0)?, r.get(1)?);
        let hits = resolved.entry(target).or_insert_with(|| {
            let mut path = routes.path(target);
            path.retain(|id| targets.contains(id));
            path
        });
        out.extend(hits.iter().map(|t| (source, *t)));
    }
    Ok(out)
}

/// Seiten mit mindestens `threshold` internen folgbaren Links (Schwelle und Zählweise wie TECH-138).
pub fn high_outlink_pages(conn: &Connection, threshold: u32) -> Result<BTreeSet<i64>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT l.source_id FROM links l JOIN urls t ON t.id = l.target_id \
         WHERE l.link_type = 'Hyperlink' AND l.crawlable = 1 AND l.follow = 1 AND t.is_internal = 1 \
           AND l.source_id <> l.target_id GROUP BY l.source_id HAVING COUNT(*) >= ?1",
    )?;
    let rows = stmt.query_map([threshold], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Ankertexte der Links einer Seite. Navigation, Kopf- und Fußbereich zählen nicht: Sie stehen nicht im Text des Inhaltsbereichs.
pub fn anchors(conn: &Connection, source: i64) -> Result<BTreeSet<String>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT anchor FROM links WHERE source_id = ?1 AND link_type = 'Hyperlink' AND anchor IS NOT NULL \
           AND COALESCE(link_position, '') NOT IN ('Navigation', 'Header', 'Footer', 'Head')",
    )?;
    let rows = stmt.query_map([source], |r| r.get::<_, String>(0))?;
    let mut out = BTreeSet::new();
    for row in rows {
        let text = crate::queries::anchors::normalize(&row?);
        if !text.is_empty() {
            out.insert(text);
        }
    }
    Ok(out)
}

/// Angaben eines Vorschlags neben den eigenen Spalten.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Details {
    /// Satz wie im Seitentext, nur Leerraum zusammengefasst.
    pub sentence: Option<String>,
    /// Selbsteinschätzung des Modells (`Fit Source = self-reported`).
    pub fit: Option<f64>,
    /// Rang des Paars nach AI-090.
    pub rank: f64,
    pub review: ReviewStatus,
    /// Verstöße der letzten Antwort.
    pub violations: Vec<String>,
    pub model: Option<String>,
}

impl Details {
    fn to_json(&self) -> String {
        json!({
            "sentence": self.sentence,
            "fit": self.fit,
            "rank": self.rank,
            "review": self.review.as_str(),
            "violations": self.violations,
            "model": self.model,
        })
        .to_string()
    }

    fn parse(text: Option<&str>) -> Self {
        let v: Value = text
            .and_then(|t| serde_json::from_str(t).ok())
            .unwrap_or_default();
        let string = |key: &str| v[key].as_str().map(str::to_string);
        Self {
            sentence: string("sentence"),
            fit: v["fit"].as_f64(),
            rank: v["rank"].as_f64().unwrap_or_default(),
            review: ReviewStatus::parse(v["review"].as_str().unwrap_or_default()),
            violations: v["violations"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            model: string("model"),
        }
    }
}

/// Eine Zeile.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Suggestion {
    /// 0 vor dem ersten Speichern.
    pub id: i64,
    pub source: i64,
    pub target: i64,
    pub anchor: Option<String>,
    pub similarity: f64,
    pub status: String,
    pub request_id: Option<i64>,
    pub details: Details,
}

impl Suggestion {
    /// Hat den geprüften Satz und Anker.
    pub fn is_valid(&self) -> bool {
        self.status == STATUS_VALID && self.anchor.is_some() && self.details.sentence.is_some()
    }
}

/// Alle Zeilen nach Kennung.
pub fn all(conn: &Connection) -> Result<Vec<Suggestion>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, source_url_id, target_url_id, anchor, COALESCE(similarity, 0), status, request_id, context \
         FROM ai_link_suggestions ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Suggestion {
            id: r.get(0)?,
            source: r.get(1)?,
            target: r.get(2)?,
            anchor: r.get(3)?,
            similarity: r.get(4)?,
            status: r.get(5)?,
            request_id: r.get(6)?,
            details: Details::parse(r.get::<_, Option<String>>(7)?.as_deref()),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn savepoint<T>(
    conn: &Connection,
    work: impl FnOnce() -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    conn.execute_batch("SAVEPOINT ai_link_suggestions")?;
    let result = work();
    conn.execute_batch(if result.is_ok() {
        "RELEASE ai_link_suggestions"
    } else {
        "ROLLBACK TO ai_link_suggestions; RELEASE ai_link_suggestions"
    })?;
    result
}

fn write(conn: &Connection, s: &Suggestion) -> Result<(), StoreError> {
    conn.prepare_cached(
        "UPDATE ai_link_suggestions SET anchor = ?2, context = ?3, similarity = ?4, status = ?5, request_id = ?6 \
         WHERE id = ?1",
    )?
    .execute(params![
        s.id,
        s.anchor,
        s.details.to_json(),
        s.similarity,
        s.status,
        s.request_id
    ])?;
    Ok(())
}

/// Ein Kandidatenpaar aus AI-090.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pair {
    pub source: i64,
    pub target: i64,
    pub similarity: f64,
    pub rank: f64,
}

/// Ist die Zeile vom Nutzer entschieden (übernommen oder abgelehnt)? Ein Lauf lässt sie unverändert.
fn decided(s: &Suggestion) -> bool {
    s.details.review != ReviewStatus::Open
}

/// Paare, die der Nutzer schon entschieden hat; für sie geht nichts mehr hinaus.
pub fn decided_pairs(conn: &Connection) -> Result<BTreeSet<(i64, i64)>, StoreError> {
    Ok(all(conn)?
        .into_iter()
        .filter(decided)
        .map(|s| (s.source, s.target))
        .collect())
}

/// Vom Nutzer abgelehnte Paare; sie sind keine Kandidaten mehr (AI-093).
pub fn rejected_pairs(conn: &Connection) -> Result<BTreeSet<(i64, i64)>, StoreError> {
    Ok(all(conn)?
        .into_iter()
        .filter(|s| s.details.review == ReviewStatus::Rejected)
        .map(|s| (s.source, s.target))
        .collect())
}

/// Beginnt einen Lauf über `pairs` und liefert die zu bearbeitenden Zeilen in derselben Reihenfolge. Offene Zeilen anderer Paare
/// entfallen, entschiedene bleiben; ein vorhandener Vorschlag bleibt sichtbar, bis seine neue Antwort da ist.
pub fn begin(
    conn: &Connection,
    pairs: &[Pair],
    settings_json: &str,
) -> Result<Vec<Suggestion>, StoreError> {
    savepoint(conn, || {
        set_settings(conn, settings_json)?;
        let wanted: BTreeSet<(i64, i64)> = pairs.iter().map(|p| (p.source, p.target)).collect();
        let mut known: BTreeMap<(i64, i64), Suggestion> = BTreeMap::new();
        for s in all(conn)? {
            let key = (s.source, s.target);
            let keep = decided(&s) || wanted.contains(&key);
            if keep && !known.contains_key(&key) {
                known.insert(key, s);
            } else {
                conn.prepare_cached("DELETE FROM ai_link_suggestions WHERE id = ?1")?
                    .execute([s.id])?;
            }
        }
        let mut out = Vec::with_capacity(pairs.len());
        for p in pairs {
            let row = match known.get(&(p.source, p.target)) {
                Some(s) if decided(s) => continue,
                Some(s) => {
                    let mut s = s.clone();
                    s.similarity = p.similarity;
                    s.details.rank = p.rank;
                    write(conn, &s)?;
                    s
                }
                None => {
                    let mut s = Suggestion {
                        source: p.source,
                        target: p.target,
                        similarity: p.similarity,
                        status: STATUS_PENDING.into(),
                        details: Details {
                            rank: p.rank,
                            ..Details::default()
                        },
                        ..Suggestion::default()
                    };
                    conn.prepare_cached(
                        "INSERT INTO ai_link_suggestions(source_url_id, target_url_id, similarity, status, context) \
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                    )?
                    .execute(params![
                        s.source,
                        s.target,
                        s.similarity,
                        s.status,
                        s.details.to_json()
                    ])?;
                    s.id = conn.last_insert_rowid();
                    s
                }
            };
            out.push(row);
        }
        Ok(out)
    })
}

/// Setzt den Status von Zeilen ohne Ergebnis (wartet auf Bestätigung).
pub fn set_status(conn: &Connection, ids: &[i64], status: &str) -> Result<(), StoreError> {
    savepoint(conn, || {
        let mut stmt =
            conn.prepare_cached("UPDATE ai_link_suggestions SET status = ?2 WHERE id = ?1")?;
        for id in ids {
            stmt.execute(params![id, status])?;
        }
        Ok(())
    })
}

/// Was ein bearbeitetes Paar schreibt.
#[derive(Debug, Clone, Default)]
pub struct LinkCommit {
    pub requests: Vec<(RequestRecord, RequestDetails)>,
    pub cache: Vec<CacheRow>,
    /// `None`, wenn das Paar offen bleibt (Pause, Stopp).
    pub row: Option<Suggestion>,
}

/// Schreibt Protokoll, Cache und Zeile in einem Zug (AI-020). Eine Entscheidung des Nutzers während des Laufs bleibt.
pub fn commit(conn: &Connection, c: &LinkCommit) -> Result<(), StoreError> {
    savepoint(conn, || {
        let mut last = None;
        for (record, details) in &c.requests {
            last = Some(insert_with_details(conn, record, details)?);
        }
        for row in &c.cache {
            cache::put(conn, row)?;
        }
        if let Some(row) = &c.row {
            let current: Option<String> = conn
                .prepare_cached("SELECT context FROM ai_link_suggestions WHERE id = ?1")?
                .query_row([row.id], |r| r.get(0))?;
            if Details::parse(current.as_deref()).review == ReviewStatus::Open {
                let mut row = row.clone();
                row.request_id = last.or(row.request_id);
                write(conn, &row)?;
            }
        }
        Ok(())
    })
}

/// Zahl der Zeilen je Status.
pub fn status_counts(conn: &Connection) -> Result<BTreeMap<String, u64>, StoreError> {
    let mut out = BTreeMap::new();
    for s in all(conn)? {
        *out.entry(s.status).or_insert(0) += 1;
    }
    Ok(out)
}

/// Eine Zeile der Ansicht (AI-092).
#[derive(Debug, Clone, PartialEq)]
pub struct ViewRow {
    pub id: i64,
    pub source_address: String,
    pub target_address: String,
    pub anchor: String,
    pub sentence: String,
    pub similarity: f64,
    pub fit: f64,
    pub source_link_score: Option<i64>,
    pub target_link_score: Option<i64>,
    pub target_unique_inlinks: i64,
    pub review: ReviewStatus,
    /// Offen und unter der Mindestpassung: nur im Filter `Low Fit`.
    pub low_fit: bool,
    pub model: Option<String>,
}

/// Verteilt die Plätze je Ziel und je Quelle (AI-093): zuerst die übernommenen Vorschläge, dann die offenen nach `Fit × Rang`.
/// Offene Vorschläge ohne Platz entfallen; abgelehnte und solche unter der Mindestpassung belegen keinen. Bei Gleichstand
/// entscheidet die Adresse der Quelle, dann die des Ziels (AI-092, Klarstellung 27.12.2026).
pub fn select(
    rows: Vec<Suggestion>,
    limits: Limits,
    address: &dyn Fn(i64) -> String,
) -> Vec<(Suggestion, bool)> {
    let score = |s: &Suggestion| s.details.fit.unwrap_or_default() * s.details.rank;
    let mut rows: Vec<Suggestion> = rows.into_iter().filter(Suggestion::is_valid).collect();
    rows.sort_by_cached_key(|s| (address(s.source), address(s.target)));
    // Ab hier nur stabile Sortierungen: Gleichstände behalten die Reihenfolge nach Adressen.
    rows.sort_by(|a, b| {
        let first = |s: &Suggestion| s.details.review != ReviewStatus::Accepted;
        first(a).cmp(&first(b)).then(score(b).total_cmp(&score(a)))
    });
    let (mut by_target, mut by_source) = (HashMap::new(), HashMap::new());
    let mut out = Vec::new();
    for s in rows {
        let low = s.details.review == ReviewStatus::Open
            && s.details.fit.unwrap_or_default() < limits.min_fit;
        if !low && s.details.review != ReviewStatus::Rejected {
            let target: &mut usize = by_target.entry(s.target).or_default();
            let source: &mut usize = by_source.entry(s.source).or_default();
            let full = *target >= limits.per_target || *source >= limits.per_source;
            if full && s.details.review == ReviewStatus::Open {
                continue;
            }
            *target += 1;
            *source += 1;
        }
        out.push((s, low));
    }
    out.sort_by(|(a, _), (b, _)| score(b).total_cmp(&score(a)));
    out
}

/// Geprüfte Vorschläge der Datei, absteigend nach `Fit × Rang`.
pub fn view(conn: &Connection) -> Result<Vec<ViewRow>, StoreError> {
    let limits = Limits::from_settings(settings(conn)?.as_deref());
    let mut page = conn.prepare(&format!(
        "SELECT u.address, {LINK_SCORE}, COALESCE((SELECT c.unique_inlinks FROM url_counters c WHERE c.url_id = u.id), 0) \
         FROM urls u WHERE u.id = ?1"
    ))?;
    let rows = all(conn)?;
    let mut pages: HashMap<i64, (String, Option<i64>, i64)> = HashMap::new();
    for id in rows.iter().flat_map(|s| [s.source, s.target]) {
        if let Entry::Vacant(free) = pages.entry(id) {
            free.insert(page.query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?);
        }
    }
    let mut out = Vec::new();
    for (s, low_fit) in select(rows, limits, &|id| pages[&id].0.clone()) {
        let (source_address, source_link_score, _) = pages[&s.source].clone();
        let (target_address, target_link_score, target_unique_inlinks) = pages[&s.target].clone();
        out.push(ViewRow {
            id: s.id,
            source_address,
            target_address,
            anchor: s.anchor.unwrap_or_default(),
            sentence: s.details.sentence.unwrap_or_default(),
            similarity: s.similarity,
            fit: s.details.fit.unwrap_or_default(),
            source_link_score,
            target_link_score,
            target_unique_inlinks,
            review: s.details.review,
            low_fit,
            model: s.details.model,
        });
    }
    Ok(out)
}

/// Ergebnis einer Prüfentscheidung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Reviewed {
    pub changed: usize,
    /// Nicht übernommen, weil Ziel oder Quelle schon die Höchstzahl hat (AI-093).
    pub over_limit: usize,
}

/// Setzt `Review Status` geprüfter Vorschläge; `Open` = Zurücksetzen. Übernehmen achtet auf die Höchstzahl je Ziel und Quelle.
pub fn review(conn: &Connection, ids: &[i64], to: ReviewStatus) -> Result<Reviewed, StoreError> {
    if to == ReviewStatus::Edited {
        return Err(StoreError::InvalidInput(
            "ai_link_suggestions: Vorschläge werden nicht bearbeitet".into(),
        ));
    }
    let limits = Limits::from_settings(settings(conn)?.as_deref());
    savepoint(conn, || {
        let mut rows = all(conn)?;
        let mut result = Reviewed::default();
        for id in ids {
            let Some(i) = rows.iter().position(|s| s.id == *id && s.is_valid()) else {
                continue;
            };
            if rows[i].details.review == to {
                continue;
            }
            let accepted = |same: &dyn Fn(&Suggestion) -> bool| {
                rows.iter()
                    .filter(|s| s.details.review == ReviewStatus::Accepted && same(s))
                    .count()
            };
            let (source, target) = (rows[i].source, rows[i].target);
            if to == ReviewStatus::Accepted
                && (accepted(&|s| s.target == target) >= limits.per_target
                    || accepted(&|s| s.source == source) >= limits.per_source)
            {
                result.over_limit += 1;
                continue;
            }
            rows[i].details.review = to;
            write(conn, &rows[i])?;
            result.changed += 1;
        }
        Ok(result)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::schema::migrate(&mut conn, 0, crate::schema::MIGRATIONS).unwrap();
        for id in 1..=9 {
            conn.execute(
                "INSERT INTO urls(id,url,address,origin,is_internal,state,discovered_via,folder_depth,url_length,content_class,status_code,indexability) \
                 VALUES (?1,?2,?2,'https://example.com',1,'done','link',1,20,'HTML',200,'Indexable')",
                params![id, format!("https://example.com/{id}")],
            )
            .unwrap();
        }
        conn
    }

    fn pair(source: i64, target: i64, rank: f64) -> Pair {
        Pair {
            source,
            target,
            similarity: rank,
            rank,
        }
    }

    fn fill(conn: &Connection, rows: Vec<Suggestion>, fit: f64) {
        for mut s in rows {
            s.status = STATUS_VALID.into();
            s.anchor = Some("Zelte".into());
            s.details.sentence = Some("Zelte sind da.".into());
            s.details.fit = Some(fit);
            commit(
                conn,
                &LinkCommit {
                    row: Some(s),
                    ..LinkCommit::default()
                },
            )
            .unwrap();
        }
    }

    // spec: AI-092, AI-093
    #[test]
    fn places_are_limited_per_target_and_source_and_follow_fit_times_rank() {
        let conn = db();
        let settings = r#"{"maxPerTarget":2,"maxPerSource":1}"#;
        let pairs = [
            pair(1, 8, 0.9),
            pair(2, 8, 0.8),
            pair(3, 8, 0.7),
            pair(1, 9, 0.95),
        ];
        fill(&conn, begin(&conn, &pairs, settings).unwrap(), 0.9);
        let shown = |conn: &Connection| -> Vec<(String, String)> {
            view(conn)
                .unwrap()
                .into_iter()
                .filter(|r| !r.low_fit)
                .map(|r| (r.source_address, r.target_address))
                .map(|(s, t)| (s[20..].to_string(), t[20..].to_string()))
                .collect()
        };
        let p = |s: &str, t: &str| (s.to_string(), t.to_string());
        assert_eq!(shown(&conn), [p("1", "9"), p("2", "8"), p("3", "8")]);
        // Abgelehnt gibt den Platz frei; die Zeile bleibt im Filter.
        let first = view(&conn).unwrap()[0].id;
        review(&conn, &[first], ReviewStatus::Rejected).unwrap();
        assert_eq!(shown(&conn), [p("1", "9"), p("1", "8"), p("2", "8")]);
    }

    // spec: AI-092
    // Gleichstand: Adresse der Quelle, dann des Ziels, gleich in welcher Reihenfolge die Seiten in der Datei stehen; auch die
    // Plätze gehen in dieser Reihenfolge weg.
    #[test]
    fn a_tie_is_ordered_by_source_then_target_address() {
        let conn = db();
        for (id, name) in [(1, "z"), (2, "a"), (8, "y"), (9, "b")] {
            conn.execute(
                "UPDATE urls SET address = 'https://example.com/' || ?2 WHERE id = ?1",
                params![id, name],
            )
            .unwrap();
        }
        let pairs = [
            pair(1, 8, 0.9),
            pair(1, 9, 0.9),
            pair(2, 8, 0.9),
            pair(2, 9, 0.9),
        ];
        let shown = |settings: &str| -> Vec<String> {
            fill(&conn, begin(&conn, &pairs, settings).unwrap(), 0.9);
            view(&conn)
                .unwrap()
                .iter()
                .map(|r| format!("{}{}", &r.source_address[20..], &r.target_address[20..]))
                .collect()
        };
        assert_eq!(shown("{}"), ["ab", "ay", "zb", "zy"]);
        assert_eq!(shown(r#"{"maxPerTarget":1}"#), ["ab", "ay"]);
    }

    // spec: AI-092
    #[test]
    fn a_new_run_keeps_decisions_and_drops_open_pairs_that_are_gone() {
        let conn = db();
        let pairs = [pair(1, 8, 0.9), pair(2, 8, 0.8), pair(3, 8, 0.7)];
        fill(&conn, begin(&conn, &pairs, "{}").unwrap(), 0.9);
        let ids: Vec<i64> = all(&conn).unwrap().iter().map(|s| s.id).collect();
        review(&conn, &ids[..1], ReviewStatus::Accepted).unwrap();
        review(&conn, &ids[1..2], ReviewStatus::Rejected).unwrap();
        let open = begin(&conn, &[pair(1, 8, 0.9), pair(4, 8, 0.6)], "{}").unwrap();
        assert_eq!(open.iter().map(|s| s.source).collect::<Vec<_>>(), [4]);
        let left: Vec<_> = all(&conn)
            .unwrap()
            .iter()
            .map(|s| (s.source, s.details.review))
            .collect();
        assert_eq!(
            left,
            [
                (1, ReviewStatus::Accepted),
                (2, ReviewStatus::Rejected),
                (4, ReviewStatus::Open)
            ]
        );
        assert_eq!(decided_pairs(&conn).unwrap(), [(1, 8), (2, 8)].into());
    }

    // spec: AI-093
    #[test]
    fn no_more_than_the_limit_can_be_accepted_even_from_low_fit() {
        let conn = db();
        let pairs = [pair(1, 8, 0.9), pair(1, 9, 0.8)];
        fill(
            &conn,
            begin(&conn, &pairs, r#"{"maxPerSource":1}"#).unwrap(),
            0.3,
        );
        let rows = view(&conn).unwrap();
        assert!(rows.len() == 2 && rows.iter().all(|r| r.low_fit));
        let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
        let done = review(&conn, &ids, ReviewStatus::Accepted).unwrap();
        assert_eq!((done.changed, done.over_limit), (1, 1));
    }

    // spec: AI-090, AI-093
    // Abgelehnte Vorschläge zählen nicht auf die Höchstzahlen und kommen in einem neuen Lauf nicht wieder.
    #[test]
    fn rejected_pairs_free_their_place_and_are_not_asked_again() {
        let conn = db();
        let pairs = [pair(1, 8, 0.9), pair(1, 9, 0.8)];
        let settings = r#"{"maxPerSource":1}"#;
        fill(&conn, begin(&conn, &pairs, settings).unwrap(), 0.9);
        let ids: Vec<i64> = all(&conn).unwrap().iter().map(|s| s.id).collect();
        review(&conn, &ids[..1], ReviewStatus::Rejected).unwrap();
        let done = review(&conn, &ids[1..], ReviewStatus::Accepted).unwrap();
        assert_eq!((done.changed, done.over_limit), (1, 0));
        assert_eq!(rejected_pairs(&conn).unwrap(), [(1, 8)].into());
        assert!(begin(&conn, &pairs, settings).unwrap().is_empty());
        assert_eq!(all(&conn).unwrap().len(), 2);
    }

    // spec: AI-090
    #[test]
    fn only_reachable_indexable_pages_can_be_sources_or_targets() {
        let conn = db();
        conn.execute_batch(
            "UPDATE urls SET in_tables = 1;
             UPDATE urls SET status_code = 404, indexability = 'Non-Indexable' WHERE id = 1;
             UPDATE urls SET indexability = 'Non-Indexable', indexability_status = 'Canonicalised' WHERE id = 2;
             UPDATE urls SET indexability = 'Non-Indexable', indexability_status = 'noindex' WHERE id = 3;
             UPDATE urls SET is_internal = 0 WHERE id = 4;",
        )
        .unwrap();
        let ids: Vec<i64> = pages(&conn).unwrap().iter().map(|p| p.url_id).collect();
        assert_eq!(ids, [5, 6, 7, 8, 9]);
    }

    // spec: AI-090
    // Der Link von Seite 2 ist nofollow und zählt trotzdem.
    #[test]
    fn a_link_over_redirect_and_canonical_counts_for_the_target() {
        let conn = db();
        conn.execute_batch(
            "UPDATE urls SET status_code = 301, redirect_type = 'HTTP Redirect', redirect_target_id = 6 WHERE id = 5;
             UPDATE urls SET canonical_target_id = 7 WHERE id = 6;
             UPDATE urls SET canonical_target_id = 7 WHERE id = 7;
             INSERT INTO links(source_id,target_id,target_raw,link_type,position,follow,crawlable) VALUES
               (1,5,'/5','Hyperlink',1,1,1),(2,6,'/6','Hyperlink',1,0,1),(3,8,'/8','Hyperlink',1,1,1);",
        )
        .unwrap();
        let routes = Routes::load(&conn).unwrap();
        assert_eq!(routes.path(5), [5, 6, 7]);
        assert_eq!(
            linked_targets(&conn, &routes, &[7].into()).unwrap(),
            [(1, 7), (2, 7)].into()
        );
    }
}

//! Erhebung für den Maßnahmenplan (08 AI-106): Issues mit Zahlen, Kennzahlen der Crawl Overview und Segmentaggregate. Hier
//! entsteht auch die Reihenfolge des Plans; das Modell hat darauf keinen Einfluss.
use std::collections::{BTreeMap, HashMap, HashSet};

use os_analyze::issues::{self, Lang};
use os_analyze::segments::{self, statistics_with_tabs, SegmentFilter};
use os_analyze::views::{filter_counts_in, query_view_in, PageStart, ViewQuery};
use os_analyze::TabDef;
use os_model::ai::audit::{
    AuditFacts, AuditInput, AuditIssue, AuditLanguage, AuditOptions, IssueFact, OverviewFact,
    SegmentFact, MAX_EXAMPLES,
};
use os_model::{CancelToken, CrawlConfig, IssuePriority};
use os_store::CrawlFile;

use crate::catalog::bulk_issues::text_params;
use crate::error::ExportError;
use crate::reports::common::db;
use crate::reports::overview::{self, Cell};

/// Abschnitte der Crawl Overview, die immer den ganzen Crawl zählen: bei gewähltem Segment entfallen sie.
const WHOLE_CRAWL: [&str; 6] = [
    "Summary",
    "Crawl Data \u{2013} Internal",
    "Crawl Data \u{2013} External",
    "Response Codes \u{2013} Internal",
    "Response Codes \u{2013} External",
    "Crawl Depth",
];

/// Adresse ohne Zugangsdaten und Fragment; `None` ohne gültige http(s)-Adresse.
fn public_url(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    url.set_fragment(None);
    Some(url.to_string())
}

fn rank(priority: IssuePriority) -> u8 {
    match priority {
        IssuePriority::High => 0,
        IssuePriority::Medium => 1,
        IssuePriority::Low => 2,
    }
}

/// Zeilen, die ein Filter trifft.
fn filter_ids(
    tabs: &[TabDef],
    file: &CrawlFile,
    cfg: &CrawlConfig,
    tab: &str,
    filter: &str,
    cancel: &CancelToken,
) -> Result<HashSet<i64>, ExportError> {
    let mut query = ViewQuery::new(tab, filter);
    query.limit = 500;
    let mut ids = HashSet::new();
    loop {
        if cancel.is_cancelled() {
            return Err(ExportError::Write("abgebrochen".into()));
        }
        let page = query_view_in(tabs, file, cfg, &query)?;
        ids.extend(page.row_keys.iter().map(|id| id.0));
        match page.next_cursor {
            Some(cursor) => query.start = PageStart::Cursor(cursor),
            None => return Ok(ids),
        }
    }
}

/// Segmente ohne belastbare Zahlen (CRAWL-134): solche mit ausstehenden Bedingungen (Crawl-Analyse, API-Abruf) und alle
/// danach, denn das erste passende Segment gewinnt.
pub fn pending_segments(file: &CrawlFile, cfg: &CrawlConfig) -> Result<Vec<String>, ExportError> {
    let paths = segments::pending_conditions(file, cfg).map_err(segment_error)?;
    let first = paths
        .iter()
        .filter_map(|p| {
            p.strip_prefix("segments.")?
                .split('.')
                .next()?
                .parse::<usize>()
                .ok()
        })
        .min()
        .unwrap_or(usize::MAX);
    let list = cfg.segments.list.iter().skip(first);
    Ok(list.map(|s| s.name.clone()).collect())
}

fn segment_error(e: segments::SegmentError) -> ExportError {
    ExportError::Write(e.to_string())
}

/// Erhebt die Eingabe des Plans. Die Segmentzuordnung muss zu den Regeln der Datei passen
/// (`os_analyze::segments::refresh_current` vorher), sonst endet die Erhebung mit einem Fehler statt mit falschen Nullen.
/// Dasselbe gilt für ein gewähltes Segment aus [`pending_segments`]; ohne Auswahl fehlen diese in den Aggregaten. `visible` bildet aus den Tabs der Datei die sichtbaren (App: ohne KI-Tabs, solange die KI
/// aus ist).
pub fn collect(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    options: &AuditOptions,
    visible: &dyn Fn(Vec<TabDef>) -> Vec<TabDef>,
    cancel: &CancelToken,
) -> Result<AuditInput, ExportError> {
    let segment = options.segment.as_deref();
    if segments::rules_changed(file).map_err(segment_error)? {
        return Err(ExportError::Write("Segmentzuordnung ist veraltet".into()));
    }
    let pending = pending_segments(file, cfg)?;
    if let Some(name) = segment {
        if pending.iter().any(|p| p == name) {
            return Err(ExportError::Write(format!("Segment ausstehend: {name}")));
        }
        if !cfg.segments.list.iter().any(|s| s.name == name) {
            return Err(ExportError::Write(format!("Segment unbekannt: {name}")));
        }
    }
    let tabs = visible(match segment {
        Some(name) => crate::pipeline::scoped_tabs(file, cfg, &SegmentFilter::new(name)),
        None => os_analyze::tabs::configured_for_file(cfg, file),
    });
    let indexable: HashSet<i64> = {
        let mut stmt = db(file
            .conn()
            .prepare("SELECT id FROM urls WHERE is_internal = 1 AND indexability = 'Indexable'"))?;
        let rows = db(stmt.query_map([], |r| r.get(0)))?;
        db(rows.collect::<Result<_, _>>())?
    };
    // Klicks der Search Console je URL; ohne Import `None`.
    let clicks: Option<HashMap<i64, u64>> = {
        let mut stmt = db(file.conn().prepare(
            "SELECT url_id, v_real FROM api_values WHERE source = 'gsc' AND metric = 'clicks' \
             AND level = 'url' AND v_real IS NOT NULL",
        ))?;
        let rows = db(stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get::<_, f64>(1)?.round().max(0.0) as u64))
        }))?;
        let map: HashMap<i64, u64> = db(rows.collect::<Result<_, _>>())?;
        (!map.is_empty()).then_some(map)
    };
    let counts = filter_counts_in(&tabs, file, cfg)?;
    let cfg_json = serde_json::to_value(cfg).unwrap_or_default();
    let lang = match options.language {
        AuditLanguage::De => Lang::De,
        AuditLanguage::En => Lang::En,
    };
    let mut facts = AuditFacts::default();
    // (Priorität, Wirkungswert, Issue)
    let mut ranked: Vec<(u8, u64, AuditIssue)> = Vec::new();
    // Issues aus KI-Antworten gehen nicht in den Plan; Einstufung und Abschalten wie überall (UI-151).
    let catalog = issues::Issues::bundled(cfg);
    for row in catalog.from_counts(&counts) {
        let entry = catalog.by_id(&row.id);
        let tab = tabs.iter().find(|t| t.id == row.tab);
        let (Some(entry), Some(tab)) = (entry, tab) else {
            continue;
        };
        let ids = filter_ids(&tabs, file, cfg, &row.tab, &row.filter, cancel)?;
        let clicks_of = |id: &i64| {
            clicks
                .as_ref()
                .and_then(|c| c.get(id))
                .copied()
                .unwrap_or(0)
        };
        let affected: Vec<&i64> = ids.iter().filter(|id| indexable.contains(id)).collect();
        let total_clicks: u64 = ids.iter().map(clicks_of).sum();
        // Wirkungswert: je betroffene indexierbare URL 1 plus ihre Klicks.
        let impact: u64 = affected.iter().map(|id| 1 + clicks_of(id)).sum();
        facts.issues.insert(
            row.id.clone(),
            IssueFact {
                count: row.count,
                pct: row.pct,
                indexable_count: affected.len() as u64,
                clicks: clicks.as_ref().map(|_| total_clicks),
            },
        );
        let mut order: Vec<i64> = ids.iter().copied().collect();
        order.sort_by_key(|id| {
            (
                !indexable.contains(id),
                std::cmp::Reverse(clicks_of(id)),
                *id,
            )
        });
        let mut examples = Vec::new();
        for id in order.into_iter().take(MAX_EXAMPLES) {
            let url: String =
                db(file
                    .conn()
                    .query_row("SELECT address FROM urls WHERE id = ?1", [id], |r| r.get(0)))?;
            examples.extend(public_url(&url));
        }
        let label = counts
            .iter()
            .find(|c| c.tab == row.tab && c.filter == row.filter)
            .map_or_else(|| row.filter.clone(), |c| c.label.clone());
        let params = text_params(entry, tab, cfg, &cfg_json);
        let params: Vec<_> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        let (description, how_to_fix) = issues::texts(&entry.doc_key, lang, &params)
            .map_or_else(Default::default, |t| (t.what, t.fix));
        ranked.push((
            rank(row.priority),
            impact,
            AuditIssue {
                id: row.id.clone(),
                name: format!("{}: {label}", row.tab),
                issue_type: row.issue_type.as_str().into(),
                priority: row.priority.as_str().into(),
                description,
                how_to_fix,
                examples,
            },
        ));
    }
    // AI-106: Priorität, dann Wirkungswert, dann Issue-ID.
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.1.cmp(&a.1))
            .then_with(|| a.2.id.cmp(&b.2.id))
    });
    let total_issues = ranked.len();
    let issues = ranked
        .into_iter()
        .take(options.scope.limit())
        .map(|(_, _, issue)| issue)
        .collect();
    facts.overview = overview::build(file, cfg, &tabs)?
        .rows
        .into_iter()
        .filter(|row| segment.is_none() || !WHOLE_CRAWL.contains(&row.section.as_str()))
        .filter_map(|row| match row.urls {
            Cell::Int(n) => Some(OverviewFact {
                section: row.section,
                item: row.item,
                urls: Some(n),
                pct: row.pct,
            }),
            _ => None,
        })
        .collect();
    facts.segments = segment_facts(file, cfg, segment, visible, cancel)?;
    facts.segments.retain(|s| !pending.contains(&s.name));
    let meta = file.meta()?;
    let site = meta.start_url.as_deref().and_then(public_url);
    Ok(AuditInput {
        options: options.clone(),
        site: site.unwrap_or(meta.name),
        crawl_date: meta
            .started_at
            .or(meta.ended_at)
            .map(|t| t.to_db().chars().take(10).collect())
            .unwrap_or_default(),
        total_issues,
        facts,
        issues,
    })
}

fn segment_facts(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    only: Option<&str>,
    visible: &dyn Fn(Vec<TabDef>) -> Vec<TabDef>,
    cancel: &CancelToken,
) -> Result<Vec<SegmentFact>, ExportError> {
    let stats = statistics_with_tabs(file, cfg, visible, cancel).map_err(segment_error)?;
    Ok(stats
        .into_iter()
        .filter_map(|s| {
            let name = s.name?;
            if only.is_some_and(|o| o != name) {
                return None;
            }
            let of: BTreeMap<String, u64> = s.issues;
            Some(SegmentFact {
                name,
                urls: s.urls,
                indexable: s.indexable,
                issues: of.get("Issue").copied().unwrap_or(0),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: AI-106
    #[test]
    fn addresses_lose_credentials_and_foreign_schemes() {
        assert_eq!(
            public_url("https://user:secret@www.example.com/a?b=1#c").as_deref(),
            Some("https://www.example.com/a?b=1")
        );
        assert_eq!(public_url("javascript:alert(1)"), None);
        assert_eq!(public_url("Shop"), None);
    }
}

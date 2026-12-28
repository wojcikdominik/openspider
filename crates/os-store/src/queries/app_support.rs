//! Additive read helpers for the app's paged link tables and overview (K2-61).
use super::*;
use crate::position_rules::{self, RULE_SQL};
use os_model::Value;

/// Restrictions applied before counting and paging. Empty URL selections match no links.
#[derive(Debug, Clone, Default)]
pub struct LinkSelection {
    pub url_ids: Vec<UrlId>,
    /// Optional explicit link row IDs, intersected with every view predicate before paging.
    pub row_ids: Option<Vec<i64>>,
    pub incoming: bool,
    pub resources: bool,
    pub exclude_resources: bool,
    pub link_type: Option<String>,
    pub exclude_self: bool,
    pub exclude_nofollow: bool,
    pub internal: Option<bool>,
    pub uncrawlable_only: bool,
    pub include_uncrawlable: bool,
    pub anchor: Option<String>,
    pub search: Option<String>,
    /// UI-036: type filter of the Resources list (`JavaScript`, `CSS`, `Images`, `Fonts`, `Iframes`, `Media`, `Other`,
    /// `Blocked`); only evaluated together with `resources`.
    pub resource_filter: Option<String>,
    /// TECH-147: nur leere Link-Elemente (`<a href>` ohne Ankertext und ohne Bild mit Alt-Text, kein `<area>`).
    pub empty_anchor: bool,
    /// INTEG-085: nur Links, die eine Positionsregel nicht verfolgt.
    pub position_rule: bool,
}

/// TECH-147: ein leeres Link-Element; `<area>` und PDF-Links sind keine `<a>`-Elemente.
const EMPTY_ANCHOR: &str =
    "(l.link_type='Hyperlink' AND l.pdf_page IS NULL AND TRIM(COALESCE(l.anchor,''))=''
    AND TRIM(COALESCE(l.alt_text,''))='' AND COALESCE(l.link_path,'') NOT LIKE '%/area[%')";

/// UI-036: the Resources list holds the resource link types plus fonts and other fetches (`Other`);
/// `?14` is the optional type filter. Outlinks keep excluding only the five classic resource types.
const RESOURCE_LIST: &str = "(l.link_type IN ('Image','CSS','JavaScript','Iframe','Media','Other') AND (?14 IS NULL
    OR (?14='JavaScript' AND l.link_type='JavaScript') OR (?14='CSS' AND l.link_type='CSS')
    OR (?14='Images' AND l.link_type='Image') OR (?14='Iframes' AND l.link_type='Iframe')
    OR (?14='Media' AND l.link_type='Media')
    OR (?14='Fonts' AND l.link_type='Other' AND (COALESCE(t.content_type,'') LIKE 'font/%' OR COALESCE(t.content_type,'') LIKE 'application/%font%'
        OR lower(COALESCE(l.target_raw,'')) LIKE '%.woff' OR lower(COALESCE(l.target_raw,'')) LIKE '%.woff2' OR lower(COALESCE(l.target_raw,'')) LIKE '%.ttf'
        OR lower(COALESCE(l.target_raw,'')) LIKE '%.otf' OR lower(COALESCE(l.target_raw,'')) LIKE '%.eot'))
    OR (?14='Other' AND l.link_type='Other' AND NOT (COALESCE(t.content_type,'') LIKE 'font/%' OR COALESCE(t.content_type,'') LIKE 'application/%font%'
        OR lower(COALESCE(l.target_raw,'')) LIKE '%.woff' OR lower(COALESCE(l.target_raw,'')) LIKE '%.woff2' OR lower(COALESCE(l.target_raw,'')) LIKE '%.ttf'
        OR lower(COALESCE(l.target_raw,'')) LIKE '%.otf' OR lower(COALESCE(l.target_raw,'')) LIKE '%.eot'))
    OR (?14='Blocked' AND (t.robots_blocked=1 OR t.no_response_reason IS NOT NULL))))";

/// One page, including stable link IDs and the complete standard link format.
pub struct LinkTablePage {
    pub keys: Vec<i64>,
    pub rows: Vec<Vec<Value>>,
    pub total: u64,
}

/// All predicates precede both COUNT and LIMIT; duplicate selected URLs never duplicate links.
pub fn selected_links(
    conn: &Connection,
    selection: &LinkSelection,
    page: &PageReq,
) -> Result<LinkTablePage, StoreError> {
    let ids = serde_json::to_string(&selection.url_ids.iter().map(|id| id.0).collect::<Vec<_>>())
        .expect("integer IDs");
    let row_ids = selection
        .row_ids
        .as_ref()
        .map(|ids| serde_json::to_string(ids).expect("integer IDs"));
    let direction = if selection.incoming {
        Direction::In
    } else {
        Direction::Out
    };
    let (order, _) = order_by(direction, &page.sort)?;
    let side = if selection.incoming {
        "l.target_id"
    } else {
        "l.source_id"
    };
    let resource = "l.link_type IN ('Image','CSS','JavaScript','Iframe','Media')";
    let base = format!("FROM links l JOIN urls s ON s.id=l.source_id LEFT JOIN urls t ON t.id=l.target_id
        WHERE {side} IN (SELECT value FROM json_each(?1))
        AND (?2 IS NULL OR l.link_position=?2)
        AND (?3 IS NULL OR l.link_type=?3)
        AND (?4=0 OR l.source_id IS NOT l.target_id)
        AND (?5=0 OR l.follow=1)
        AND (?6 IS NULL OR t.is_internal=?6)
        AND (?7=0 OR l.crawlable=0)
        AND (?8=1 OR l.crawlable=1)
        AND (?9 IS NULL OR COALESCE(l.anchor,l.alt_text,'')=?9)
        AND (?10 IS NULL OR instr(lower(s.address || ' ' || COALESCE(t.address,l.target_raw) || ' ' || COALESCE(l.anchor,'') || ' ' || COALESCE(l.alt_text,'')),lower(?10))>0)
        AND (?11=0 OR {RESOURCE_LIST}) AND (?12=0 OR NOT ({resource}))
        AND (?13 IS NULL OR l.id IN (SELECT value FROM json_each(?13)))
        AND (?15=0 OR {EMPTY_ANCHOR})
        AND (?16=0 OR ({RULE_SQL}) IS NOT NULL)");
    let params = params![
        ids,
        page.position,
        selection.link_type,
        selection.exclude_self,
        selection.exclude_nofollow,
        selection.internal,
        selection.uncrawlable_only,
        selection.include_uncrawlable && !selection.incoming,
        selection.anchor,
        selection.search,
        selection.resources,
        selection.exclude_resources,
        row_ids,
        selection.resource_filter,
        selection.empty_anchor,
        selection.position_rule
    ];
    let total = conn.query_row(&format!("SELECT COUNT(*) {base}"), params, |r| r.get(0))?;
    let mut stmt = conn.prepare(&format!(
        "SELECT l.id {base} ORDER BY {order} LIMIT {} OFFSET {}",
        page.limit.clamp(1, 500),
        page.offset.min(i64::MAX as u64)
    ))?;
    let keys = stmt
        .query_map(params, |r| r.get(0))?
        .collect::<Result<Vec<i64>, _>>()?;
    let views = link_views_by_ids(conn, &keys)?;
    // Batch the extra columns once for the page instead of executing one query per link.
    let key_json = serde_json::to_string(&keys).expect("integer IDs");
    let mut extras = conn.prepare("SELECT l.id,t.size_bytes,l.rel,l.path_type,l.link_origin FROM links l LEFT JOIN urls t ON t.id=l.target_id WHERE l.id IN (SELECT value FROM json_each(?1))")?;
    let mut extras = extras
        .query_map([key_json], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                (
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, String>(4)?,
                ),
            ))
        })?
        .collect::<Result<std::collections::HashMap<_, _>, _>>()?;
    let mut rows = Vec::with_capacity(keys.len());
    for (id, link) in keys.iter().zip(views) {
        let (size, rel, path, origin) = extras
            .remove(id)
            .ok_or_else(|| StoreError::InvalidInput("Missing selected link".into()))?;
        let crawlability = if selection.include_uncrawlable {
            Value::from(if link.crawlable {
                "Crawlable"
            } else {
                "Uncrawlable"
            })
        } else {
            Value::Null
        };
        rows.push(vec![
            Value::from(link.link_type.as_str()),
            Value::from(link.source_address),
            Value::from(link.target_address),
            size.into(),
            link.alt_text.into(),
            link.anchor.into(),
            if link.crawlable {
                link.status_code.map(i64::from).into()
            } else {
                Value::Null
            },
            if link.crawlable {
                link.status.into()
            } else {
                Value::from("Uncrawlable")
            },
            link.follow.into(),
            link.target_attr.into(),
            rel.into(),
            path.into(),
            link.link_path.into(),
            link.link_position.into(),
            origin.into(),
            crawlability,
            link.uncrawlable_reason.into(),
            link.original_url.into(),
            link.pdf_page.map(i64::from).into(),
        ]);
    }
    Ok(LinkTablePage { keys, rows, total })
}

/// The nine stable UI-061 summary counters, including hidden encountered URLs.
/// `Total URLs Encountered` is [`crate::counters::encountered`] (UI-061, M2-N28): auxiliary fetches
/// (robots.txt rows, K-54; sitemap files) are neither encountered nor crawled URLs (CRAWL-130).
pub fn overview_summary(conn: &Connection) -> Result<Vec<(String, u64)>, StoreError> {
    let encountered = crate::counters::encountered(conn)?;
    let crawled = format!(
        "state='done' AND robots_blocked=0 AND id NOT IN ({})",
        crate::counters::HIDDEN_AUXILIARY_IDS
    );
    let definitions = [
        ("Total URLs Crawled", crawled.as_str()),
        ("Total Internal Blocked by robots.txt", "is_internal=1 AND robots_blocked=1"),
        ("Total External Blocked by robots.txt", "is_internal=0 AND robots_blocked=1"),
        ("Total URLs Displayed", "in_tables=1"),
        ("Total Internal URLs", "is_internal=1 AND in_tables=1"),
        ("Total External URLs", "is_internal=0 AND in_tables=1"),
        ("Total Internal Indexable URLs", "is_internal=1 AND content_class='HTML' AND status_code>0 AND indexability='Indexable'"),
        ("Total Internal Non-Indexable URLs", "is_internal=1 AND content_class='HTML' AND status_code>0 AND indexability='Non-Indexable'"),
    ];
    let expressions = definitions
        .iter()
        .map(|(_, p)| format!("COALESCE(SUM(CASE WHEN {p} THEN 1 ELSE 0 END),0)"))
        .collect::<Vec<_>>()
        .join(",");
    let mut rows: Vec<(String, u64)> =
        conn.query_row(&format!("SELECT {expressions} FROM urls"), [], |r| {
            definitions
                .iter()
                .enumerate()
                .map(|(i, (name, _))| Ok((name.to_string(), r.get(i)?)))
                .collect()
        })?;
    rows.insert(0, ("Total URLs Encountered".to_string(), encountered));
    // INTEG-085: nur bei Crawls mit Positionsregeln; die neun Zähler davor bleiben unverändert.
    if position_rules::relevant_in(conn)? {
        rows.push((
            position_rules::COUNTER.to_string(),
            position_rules::total(conn)?,
        ));
    }
    Ok(rows)
}

/// HTTP version of this response, including redirects. No request is performed.
pub fn http_status_line(conn: &Connection, id: UrlId) -> Result<String, StoreError> {
    Ok(conn.query_row("SELECT COALESCE(http_version,'') || CASE WHEN status_code IS NULL THEN '' ELSE ' ' || status_code END FROM urls WHERE id=?1", [id.0], |r| r.get(0)).optional()?.unwrap_or_default())
}

/// Resolve the system timezone at a particular instant, including historical DST.
/// Call on a read-pool worker. No process-start offset or timezone mutation is used.
pub fn local_offset_seconds(conn: &Connection, at: os_model::Timestamp) -> Result<i32, StoreError> {
    conn.query_row(
        "SELECT CAST(strftime('%s', ?1, 'localtime') AS INTEGER) - CAST(strftime('%s', ?1) AS INTEGER)",
        [at.to_db()],
        |row| row.get(0),
    )
    .map_err(StoreError::from)
}

/// Additiv (K2-61, M2-K05): alle Link-IDs einer Auswahl in der Reihenfolge von [`selected_links`], für
/// materialisierte Detail-Views (K-1g, 1 Mio. Inlinks). Die Fenster liest die App danach über `row_ids`, ohne
/// erneutes Zählen und ohne `OFFSET`. Prädikate und Sortierung müssen mit `selected_links` übereinstimmen.
pub fn selected_link_ids(
    conn: &Connection,
    selection: &LinkSelection,
    page: &PageReq,
) -> Result<Vec<i64>, StoreError> {
    let ids = serde_json::to_string(&selection.url_ids.iter().map(|id| id.0).collect::<Vec<_>>())
        .expect("integer IDs");
    let row_ids = selection
        .row_ids
        .as_ref()
        .map(|ids| serde_json::to_string(ids).expect("integer IDs"));
    let direction = if selection.incoming {
        Direction::In
    } else {
        Direction::Out
    };
    let (order, _) = order_by(direction, &page.sort)?;
    let side = if selection.incoming {
        "l.target_id"
    } else {
        "l.source_id"
    };
    let resource = "l.link_type IN ('Image','CSS','JavaScript','Iframe','Media')";
    let mut stmt = conn.prepare(&format!("SELECT l.id FROM links l JOIN urls s ON s.id=l.source_id LEFT JOIN urls t ON t.id=l.target_id
        WHERE {side} IN (SELECT value FROM json_each(?1))
        AND (?2 IS NULL OR l.link_position=?2)
        AND (?3 IS NULL OR l.link_type=?3)
        AND (?4=0 OR l.source_id IS NOT l.target_id)
        AND (?5=0 OR l.follow=1)
        AND (?6 IS NULL OR t.is_internal=?6)
        AND (?7=0 OR l.crawlable=0)
        AND (?8=1 OR l.crawlable=1)
        AND (?9 IS NULL OR COALESCE(l.anchor,l.alt_text,'')=?9)
        AND (?10 IS NULL OR instr(lower(s.address || ' ' || COALESCE(t.address,l.target_raw) || ' ' || COALESCE(l.anchor,'') || ' ' || COALESCE(l.alt_text,'')),lower(?10))>0)
        AND (?11=0 OR {RESOURCE_LIST}) AND (?12=0 OR NOT ({resource}))
        AND (?13 IS NULL OR l.id IN (SELECT value FROM json_each(?13)))
        AND (?15=0 OR {EMPTY_ANCHOR})
        AND (?16=0 OR ({RULE_SQL}) IS NOT NULL)
        ORDER BY {order}"))?;
    let keys = stmt
        .query_map(
            params![
                ids,
                page.position,
                selection.link_type,
                selection.exclude_self,
                selection.exclude_nofollow,
                selection.internal,
                selection.uncrawlable_only,
                selection.include_uncrawlable && !selection.incoming,
                selection.anchor,
                selection.search,
                selection.resources,
                selection.exclude_resources,
                row_ids,
                selection.resource_filter,
                selection.empty_anchor,
                selection.position_rule
            ],
            |r| r.get(0),
        )?
        .collect::<Result<Vec<i64>, _>>()?;
    Ok(keys)
}

/// Additiv (K2-61, M2-K05): Zeilen bekannter Link-IDs in der übergebenen Reihenfolge, im Format von
/// [`selected_links`] (Primärschlüsselzugriff, kein `COUNT`, kein `OFFSET`). Für Fenster materialisierter
/// Detail-Views aus [`selected_link_ids`]; `total` ist die Anzahl der gelieferten Zeilen. Gelöschte Links fehlen.
pub fn selected_links_by_ids(
    conn: &Connection,
    selection: &LinkSelection,
    ids: &[i64],
) -> Result<LinkTablePage, StoreError> {
    let present = serde_json::to_string(ids).expect("integer IDs");
    let mut stmt =
        conn.prepare("SELECT l.id FROM links l WHERE l.id IN (SELECT value FROM json_each(?1))")?;
    let found = stmt
        .query_map([present], |r| r.get::<_, i64>(0))?
        .collect::<Result<std::collections::HashSet<_>, _>>()?;
    let keys = ids
        .iter()
        .copied()
        .filter(|id| found.contains(id))
        .collect::<Vec<_>>();
    let total = keys.len() as u64;
    let views = link_views_by_ids(conn, &keys)?;
    // Batch the extra columns once for the page instead of executing one query per link.
    let key_json = serde_json::to_string(&keys).expect("integer IDs");
    let mut extras = conn.prepare("SELECT l.id,t.size_bytes,l.rel,l.path_type,l.link_origin FROM links l LEFT JOIN urls t ON t.id=l.target_id WHERE l.id IN (SELECT value FROM json_each(?1))")?;
    let mut extras = extras
        .query_map([key_json], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                (
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, String>(4)?,
                ),
            ))
        })?
        .collect::<Result<std::collections::HashMap<_, _>, _>>()?;
    let mut rows = Vec::with_capacity(keys.len());
    for (id, link) in keys.iter().zip(views) {
        let (size, rel, path, origin) = extras
            .remove(id)
            .ok_or_else(|| StoreError::InvalidInput("Missing selected link".into()))?;
        let crawlability = if selection.include_uncrawlable {
            Value::from(if link.crawlable {
                "Crawlable"
            } else {
                "Uncrawlable"
            })
        } else {
            Value::Null
        };
        rows.push(vec![
            Value::from(link.link_type.as_str()),
            Value::from(link.source_address),
            Value::from(link.target_address),
            size.into(),
            link.alt_text.into(),
            link.anchor.into(),
            if link.crawlable {
                link.status_code.map(i64::from).into()
            } else {
                Value::Null
            },
            if link.crawlable {
                link.status.into()
            } else {
                Value::from("Uncrawlable")
            },
            link.follow.into(),
            link.target_attr.into(),
            rel.into(),
            path.into(),
            link.link_path.into(),
            link.link_position.into(),
            origin.into(),
            crawlability,
            link.uncrawlable_reason.into(),
            link.original_url.into(),
            link.pdf_page.map(i64::from).into(),
        ]);
    }
    Ok(LinkTablePage { keys, rows, total })
}

/// UI-036: `Content Type`, `Size` and `Blocked By` (robots.txt, Timeout, Private target, Error) of the targets of the given link IDs,
/// in the order of `keys` (additive, K2-61).
pub fn resource_extras(conn: &Connection, keys: &[i64]) -> Result<Vec<[Value; 3]>, StoreError> {
    let ids = serde_json::to_string(keys).expect("integer IDs");
    let mut stmt = conn.prepare(
        "SELECT l.id, t.content_type, t.size_bytes, t.robots_blocked, t.no_response_reason \
         FROM links l LEFT JOIN urls t ON t.id = l.target_id WHERE l.id IN (SELECT value FROM json_each(?1))",
    )?;
    let mut extra = stmt
        .query_map([ids], |r| {
            let blocked: Option<bool> = r.get(3)?;
            let reason: Option<String> = r.get(4)?;
            let blocked_by = if blocked == Some(true) {
                Value::from("robots.txt")
            } else {
                match reason.as_deref() {
                    Some("connection_timeout" | "response_timeout") => Value::from("Timeout"),
                    // OUT-275: refused by the target protection (also requests of the browser).
                    Some("blocked_private_target") => Value::from("Private target"),
                    Some(_) => Value::from("Error"),
                    None => Value::Null,
                }
            };
            Ok((
                r.get::<_, i64>(0)?,
                [
                    r.get::<_, Option<String>>(1)?
                        .map_or(Value::Null, Value::from),
                    r.get::<_, Option<i64>>(2)?.map_or(Value::Null, Value::from),
                    blocked_by,
                ],
            ))
        })?
        .collect::<Result<std::collections::HashMap<_, _>, _>>()?;
    Ok(keys
        .iter()
        .map(|key| {
            extra
                .remove(key)
                .unwrap_or([Value::Null, Value::Null, Value::Null])
        })
        .collect())
}

//! Externe Prüfungen auf dem eigenen Host (01 CRAWL-009, CRAWL-010, Klärung 1 zu S4/S5).
//!
//! Im Unterordner-Modus ist eine URL des eigenen Hosts außerhalb des Startordners eine externe Prüfung
//! ([`Purpose::External`](crate::frontier::Purpose)), steht aber als intern in der Datei (`urls.is_internal = 1`, Tab
//! „Intern“). Dass sie nur geprüft wird, hält die URL-Flagge [`FLAG_EXTERNAL_CHECK`] fest: Sie entsteht mit dem Einreihen und
//! gilt bis zum Ende des Crawls, auch über Pausen hinweg.
//!
//! Dateien älterer Versionen kennen die Flagge nicht. [`load`] leitet die Prüfungen dann aus Startordner und erstem Fundweg
//! ab – nach derselben Regel wie `Core::discover` – und nennt sie als [`OwnHostChecks::backfill`], damit der fortgesetzte
//! Lauf die Flaggen nachträgt.

use os_model::ext::{EXTERNAL_CHECK_RESOURCE, FLAG_EXTERNAL_CHECK};
use os_model::{CrawlConfig, CrawlMode, LinkType, ResourceKind, UrlId, WriteBatch};
use os_store::{CrawlFile, StoreError};

use crate::error::EngineError;
use crate::queue::IdSet;

/// Startordner einer Start-URL: der Pfad bis einschließlich des letzten `/`.
pub(crate) fn start_folder(start: &str) -> Option<String> {
    let start = url::Url::parse(start).ok()?;
    let path = start.path();
    Some(path.rfind('/').map_or("/", |i| &path[..=i]).to_string())
}

/// Merkt die URL als externe Prüfung auf dem eigenen Host vor; `resource`: Sie ist das Ziel einer weitergeleiteten Ressource.
pub(crate) fn mark(batch: &mut WriteBatch, id: UrlId, resource: bool) {
    let value = resource.then(|| EXTERNAL_CHECK_RESOURCE.to_string());
    batch
        .url_flags
        .push((id, FLAG_EXTERNAL_CHECK.to_string(), value));
}

/// Die externen Prüfungen auf dem eigenen Host, die in einer Crawl-Datei stehen (wartend oder abgerufen).
#[derive(Default)]
pub(crate) struct OwnHostChecks {
    /// Ihre Kennungen.
    pub ids: IdSet,
    /// Davon ohne Flagge in der Datei (ältere Version).
    pub backfill: Vec<UrlId>,
    /// Startordner, wenn URLs außerhalb geprüft werden.
    pub folder: Option<String>,
}

/// Liest die externen Prüfungen auf dem eigenen Host aus der Datei.
pub(crate) fn load(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    mode: CrawlMode,
) -> Result<OwnHostChecks, EngineError> {
    let mut out = OwnHostChecks::default();
    if mode != CrawlMode::Spider
        || !cfg.scope.subfolder_only
        || !cfg.scope.crawl_outside_start_folder
    {
        return Ok(out);
    }
    let Some(folder) = file.meta()?.start_url.as_deref().and_then(start_folder) else {
        return Ok(out);
    };
    query(file, cfg, &folder, &mut out).map_err(EngineError::Store)?;
    out.folder = Some(folder);
    Ok(out)
}

fn query(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    folder: &str,
    out: &mut OwnHostChecks,
) -> Result<(), StoreError> {
    let conn = file.conn();
    let mut stmt = conn.prepare("SELECT url_id FROM url_flags WHERE flag = ?1")?;
    let mut rows = stmt.query([FLAG_EXTERNAL_CHECK])?;
    while let Some(row) = rows.next()? {
        out.ids.set(row.get(0)?);
    }
    if out.ids.len() > 0 {
        return Ok(());
    }

    // Datei einer älteren Version (oder noch keine Prüfung): nach Ordner und erstem Fundweg bestimmen.
    let mut first = conn.prepare(
        "SELECT link_type FROM discovery_edges WHERE target_id = ?1 ORDER BY seq LIMIT 1",
    )?;
    let mut resources: Option<IdSet> = None;
    let mut stmt = conn.prepare(
        "SELECT id, url FROM urls WHERE is_internal = 1 AND state IN ('queued', 'done') \
           AND discovered_via <> 'robots_txt' \
           AND NOT (discovered_via = 'sitemap' \
                    AND id IN (SELECT url_id FROM sitemaps WHERE url_id IS NOT NULL)) \
         ORDER BY id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let url: String = row.get(1)?;
        if !url::Url::parse(&url).is_ok_and(|u| !u.path().starts_with(folder)) {
            continue;
        }
        let found: Option<Option<String>> = match first.query([id])?.next()? {
            Some(row) => Some(row.get(0)?),
            None => None,
        };
        let elsewhere = match found {
            Some(link) => link
                .and_then(|l| l.parse::<LinkType>().ok())
                .is_some_and(|l| {
                    // Rahmen sind Seiten (CRAWL-156, Nachtrag Punkt 4).
                    ResourceKind::of_link(l).is_some()
                        || (cfg.advanced.always_follow_canonicals
                            && matches!(l, LinkType::Canonical | LinkType::HttpCanonical))
                }),
            // Vor Schema 4 gibt es keine Fundwege: Ressourcen nach den Linktypen wie beim Laden der Warteschlange.
            None => {
                if resources.is_none() {
                    resources = Some(crate::queue_disk::resource_targets(file, false)?);
                }
                resources.as_ref().is_some_and(|r| r.get(id))
            }
        };
        if !elsewhere {
            out.ids.set(id);
            out.backfill.push(UrlId(id));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec: CRAWL-009
    #[test]
    fn the_start_folder_ends_at_the_last_slash() {
        let of = |s| start_folder(s).unwrap();
        assert_eq!(of("https://site.test/blog/"), "/blog/");
        assert_eq!(of("https://site.test/blog/index.html?a=/b/"), "/blog/");
        assert_eq!(of("https://site.test/blog"), "/");
        assert_eq!(start_folder("kein-url"), None);
    }
}

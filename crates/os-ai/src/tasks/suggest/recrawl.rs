//! Umsetzungskontrolle nach einem Recrawl (AI-078, M4-V02): vergleicht die übernommenen Werte eines früheren Crawls mit den
//! Werten derselben Adressen im neuen Crawl. Liest nur; kein Request.
use std::collections::{BTreeMap, BTreeSet};

use os_model::CrawlConfig;
use os_store::ai::cache::Connection;
use os_store::ai::suggestions::{self, ELEMENT_H1, ELEMENT_META_DESCRIPTION};
use os_store::StoreError;

use super::element::Element;
use super::validate::collapse_whitespace;

/// `Implementation Status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Implementation {
    Implemented,
    NotImplemented,
    ChangedDifferently,
    UrlNotFound,
}

impl Implementation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Implemented => "Implemented",
            Self::NotImplemented => "Not Implemented",
            Self::ChangedDifferently => "Changed Differently",
            Self::UrlNotFound => "URL not found",
        }
    }
}

/// Eine Zeile: `Address`, `Element`, `Accepted Value`, `Current Value`, `Implementation Status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImplementationRow {
    pub address: String,
    pub element: Element,
    pub accepted: String,
    /// Wert im neuen Crawl; bei Bildern alle verschiedenen Alt-Texte, mit ` | ` verbunden.
    pub current: Option<String>,
    pub status: Implementation,
}

/// `current` sind die Werte im neuen Crawl (bei Bildern je Einbindung einer, `None` = fehlt). Solange eine Einbindung noch
/// den alten Wert trägt, gilt der Vorschlag nicht als umgesetzt.
pub fn status_of(
    accepted: &str,
    before: Option<&str>,
    current: &BTreeSet<Option<String>>,
) -> Implementation {
    status_among(
        accepted,
        &BTreeSet::from([before.map(str::to_string)]),
        current,
    )
}

/// Wie [`status_of`] mit mehreren früheren Werten: umgesetzt nur, wenn alle Werte dem übernommenen gleichen.
fn status_among(
    accepted: &str,
    before: &BTreeSet<Option<String>>,
    current: &BTreeSet<Option<String>>,
) -> Implementation {
    let accepted = Some(collapse_whitespace(accepted));
    let current = normalized(current);
    if current.iter().all(|c| *c == accepted) {
        Implementation::Implemented
    } else if normalized(before)
        .iter()
        .any(|b| *b != accepted && current.contains(b))
    {
        Implementation::NotImplemented
    } else {
        Implementation::ChangedDifferently
    }
}

fn normalized(values: &BTreeSet<Option<String>>) -> BTreeSet<Option<String>> {
    values
        .iter()
        .map(|v| v.as_deref().map(collapse_whitespace))
        .collect()
}

/// Alt-Texte eines Bildes je Seitenadresse, normalisiert.
type AltByPage = BTreeMap<String, BTreeSet<Option<String>>>;

fn alt_by_page(conn: &Connection, address: &str) -> Result<AltByPage, StoreError> {
    let mut out = AltByPage::new();
    let Some(id) = suggestions::url_id_of(conn, address)? else {
        return Ok(out);
    };
    let mut stmt = conn.prepare_cached(
        "SELECT p.address, CASE WHEN i.alt_present = 1 THEN COALESCE(i.alt, '') END \
         FROM image_instances i JOIN urls p ON p.id = i.page_id \
         WHERE i.image_id = ?1 AND i.source IN ('img', 'srcset')",
    )?;
    let mut rows = stmt.query([id])?;
    while let Some(r) = rows.next()? {
        let alt: Option<String> = r.get(1)?;
        out.entry(r.get(0)?)
            .or_default()
            .insert(alt.as_deref().map(collapse_whitespace));
    }
    Ok(out)
}

/// Frühere betroffene und heutige Alt-Texte derselben Einbindungen eines Bildes (AI-073: Einbindungen mit passendem
/// Alt-Text betrifft der Vorschlag nicht). Ist keine betroffene Seite mehr da, zählen alle heutigen Einbindungen.
#[allow(clippy::type_complexity)]
fn alt_values(
    before: &Connection,
    now: &Connection,
    address: &str,
) -> Result<Option<(BTreeSet<Option<String>>, BTreeSet<Option<String>>)>, StoreError> {
    let current = alt_by_page(now, address)?;
    if current.is_empty() {
        return Ok(None);
    }
    let config = stored_config(before)?;
    let question = Element::Alt.mismatch_question();
    let true_at = crate::decisions::results::true_at(&config, question);
    let id = suggestions::url_id_of(before, address)?;
    let unfit: BTreeSet<Option<String>> = suggestions::image_answers(before, question)?
        .into_iter()
        .filter(|(image, _, p)| Some(*image) == id && *p < true_at)
        .map(|(_, alt, _)| alt)
        .collect();
    let max = usize::try_from(config.image.alt_max_chars).unwrap_or(usize::MAX);
    let affected = |alt: &Option<String>| {
        alt.as_deref()
            .is_none_or(|a| a.is_empty() || a.chars().count() > max)
            || unfit.contains(alt)
    };
    let earlier = alt_by_page(before, address)?;
    let any = earlier.values().flatten().any(affected);
    let hit = |alt: &Option<String>| !any || affected(alt);
    let mut old = BTreeSet::new();
    let mut new = BTreeSet::new();
    for (page, alts) in &earlier {
        let here: Vec<_> = alts.iter().filter(|a| hit(a)).collect();
        if here.is_empty() {
            continue;
        }
        old.extend(here.into_iter().cloned());
        if let Some(texts) = current.get(page) {
            // Eine unveränderte passende Einbindung derselben Seite sagt nichts über die betroffene.
            let changed: Vec<_> = texts
                .iter()
                .filter(|t| hit(t) || !alts.contains(t))
                .cloned()
                .collect();
            if changed.is_empty() {
                new.extend(texts.iter().cloned());
            } else {
                new.extend(changed);
            }
        }
    }
    if new.is_empty() {
        new = current.into_values().flatten().collect();
    }
    Ok(Some((old, new)))
}

fn stored_config(conn: &Connection) -> Result<CrawlConfig, StoreError> {
    let text: String =
        conn.query_row("SELECT osconfig FROM crawl_config WHERE id = 1", [], |r| {
            r.get(0)
        })?;
    Ok(CrawlConfig::from_toml_str(&text).unwrap_or_default())
}

/// Werte eines Elements an der Adresse; `None`, wenn der Crawl die Adresse nicht hat.
fn values(
    conn: &Connection,
    address: &str,
    element: Element,
) -> Result<Option<BTreeSet<Option<String>>>, StoreError> {
    let Some(id) = suggestions::url_id_of(conn, address)? else {
        return Ok(None);
    };
    let sql = match element.id() {
        ELEMENT_META_DESCRIPTION => "SELECT meta_desc_1 FROM urls WHERE id = ?1",
        ELEMENT_H1 => "SELECT h1_1 FROM urls WHERE id = ?1",
        _ => "SELECT title_1 FROM urls WHERE id = ?1",
    };
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt
        .query_map([id], |r| r.get::<_, Option<String>>(0))?
        .collect::<Result<BTreeSet<_>, _>>()?;
    Ok((!rows.is_empty()).then_some(rows))
}

/// Alle übernommenen Werte aus `before` gegen den Crawl `now`, nach Adresse und Element.
pub fn compare(
    before: &Connection,
    now: &Connection,
) -> Result<Vec<ImplementationRow>, StoreError> {
    let mut out = Vec::new();
    for element in Element::EVERY {
        for entry in suggestions::export_records(before, element.id())? {
            let Some(accepted) = &entry.record.accepted else {
                continue;
            };
            let (old, current) = if element == Element::Alt {
                // Ein Bild ohne Einbindung mehr ist im neuen Crawl nicht zu prüfen.
                alt_values(before, now, &entry.address)?
                    .map_or((BTreeSet::new(), None), |(old, new)| (old, Some(new)))
            } else {
                (
                    BTreeSet::from([entry.current_value.clone()]),
                    values(now, &entry.address, element)?,
                )
            };
            out.push(ImplementationRow {
                status: current.as_ref().map_or(Implementation::UrlNotFound, |c| {
                    status_among(&accepted.value, &old, c)
                }),
                current: current.and_then(|c| {
                    let texts: Vec<String> = c.into_iter().flatten().collect();
                    (!texts.is_empty()).then(|| texts.join(" | "))
                }),
                address: entry.address,
                element,
                accepted: accepted.value.clone(),
            });
        }
    }
    out.sort_by(|a, b| (&a.address, a.element).cmp(&(&b.address, b.element)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(values: &[Option<&str>]) -> BTreeSet<Option<String>> {
        values.iter().map(|v| v.map(str::to_string)).collect()
    }

    // spec: AI-078
    // Exakt umgesetzt (Leerraum normalisiert), unverändert, anders geändert; Bilder: eine Einbindung mit dem alten Wert
    // genügt für „nicht umgesetzt“, `alt=""` unterscheidet sich vom fehlenden Attribut.
    #[test]
    fn implementation_status_compares_normalized_values() {
        use Implementation::*;
        let one = |v| set(&[Some(v)]);
        assert_eq!(
            status_of("Neuer  Title", Some("Alt"), &one(" Neuer Title ")),
            Implemented
        );
        assert_eq!(
            status_of("Neuer Title", Some("Alt"), &one("Alt")),
            NotImplemented
        );
        assert_eq!(
            status_of("Neuer Title", Some("Alt"), &one("neuer title")),
            ChangedDifferently
        );
        assert_eq!(
            status_of("Neuer Title", None, &set(&[None])),
            NotImplemented
        );
        assert_eq!(
            status_of("Zelt am See", None, &set(&[Some("Zelt am See"), None])),
            NotImplemented
        );
        assert_eq!(status_of("", None, &one("")), Implemented);
        assert_eq!(status_of("", None, &set(&[None])), NotImplemented);
    }
}

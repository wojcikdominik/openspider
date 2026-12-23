//! Umsetzungskontrolle nach einem Recrawl (AI-078, M4-V02): vergleicht die übernommenen Werte eines früheren Crawls mit den
//! Werten derselben Adressen im neuen Crawl. Liest nur; kein Request.
use std::collections::BTreeSet;

use os_store::ai::cache::Connection;
use os_store::ai::suggestions::{self, ELEMENT_ALT, ELEMENT_H1, ELEMENT_META_DESCRIPTION};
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
    let norm = |t: &str| collapse_whitespace(t);
    let accepted = Some(norm(accepted));
    let before = before.map(norm);
    let current: BTreeSet<Option<String>> =
        current.iter().map(|c| c.as_deref().map(norm)).collect();
    let old_left = before != accepted && current.contains(&before);
    if current.contains(&accepted) && !old_left {
        Implementation::Implemented
    } else if old_left {
        Implementation::NotImplemented
    } else {
        Implementation::ChangedDifferently
    }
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
        ELEMENT_ALT => {
            "SELECT DISTINCT CASE WHEN alt_present = 1 THEN COALESCE(alt, '') END FROM image_instances \
             WHERE image_id = ?1 AND source IN ('img', 'srcset')"
        }
        ELEMENT_META_DESCRIPTION => "SELECT meta_desc_1 FROM urls WHERE id = ?1",
        ELEMENT_H1 => "SELECT h1_1 FROM urls WHERE id = ?1",
        _ => "SELECT title_1 FROM urls WHERE id = ?1",
    };
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt
        .query_map([id], |r| r.get::<_, Option<String>>(0))?
        .collect::<Result<BTreeSet<_>, _>>()?;
    // Ein Bild ohne Einbindung mehr ist im neuen Crawl nicht zu prüfen.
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
            let old = match &entry.record.subject {
                Some(subject) => subject.alt.clone(),
                None => entry.current_value.clone(),
            };
            let current = values(now, &entry.address, element)?;
            out.push(ImplementationRow {
                status: current.as_ref().map_or(Implementation::UrlNotFound, |c| {
                    status_of(&accepted.value, old.as_deref(), c)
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

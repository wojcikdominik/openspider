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
    /// Im neuen Crawl vorhanden, aber nicht mit Status 200 (0 = keine Antwort).
    UrlNotAvailable(u16),
}

impl Implementation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Implemented => "Implemented",
            Self::NotImplemented => "Not Implemented",
            Self::ChangedDifferently => "Changed Differently",
            Self::UrlNotFound => "URL not found",
            Self::UrlNotAvailable(_) => "URL not available",
        }
    }

    /// Wert der Spalte `Implementation Status`, bei nicht verfügbaren URLs mit Statuscode.
    pub fn label(self) -> String {
        match self {
            Self::UrlNotAvailable(code) => format!("{} ({code})", self.as_str()),
            _ => self.as_str().to_string(),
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
    let accepted = Some(collapse_whitespace(accepted));
    let before = before.map(collapse_whitespace);
    let current = normalized(current);
    if before != accepted && current.contains(&before) {
        Implementation::NotImplemented
    } else if current.contains(&accepted) {
        Implementation::Implemented
    } else {
        Implementation::ChangedDifferently
    }
}

/// Status über die betroffenen Einbindungen allein ([`alt_values`]): umgesetzt nur, wenn alle dem übernommenen Wert gleichen.
/// [`status_of`] kennt die Einbindungen nicht und lässt fremde Werte deshalb gelten.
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
) -> Result<(BTreeSet<Option<String>>, BTreeSet<Option<String>>), StoreError> {
    let mut current = alt_by_page(now, address)?;
    if current.is_empty() {
        // Nicht mehr eingebunden: Das Element fehlt und zählt als leerer Wert.
        current.insert(String::new(), BTreeSet::from([Some(String::new())]));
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
    Ok((old, new))
}

fn stored_config(conn: &Connection) -> Result<CrawlConfig, StoreError> {
    let text: String =
        conn.query_row("SELECT osconfig FROM crawl_config WHERE id = 1", [], |r| {
            r.get(0)
        })?;
    Ok(CrawlConfig::from_toml_str(&text).unwrap_or_default())
}

/// Wert eines Seitenelements; ein fehlendes Element zählt als leerer Wert.
fn page_value(conn: &Connection, id: i64, element: Element) -> Result<String, StoreError> {
    let column = match element.id() {
        ELEMENT_META_DESCRIPTION => "meta_desc_1",
        ELEMENT_H1 => "h1_1",
        _ => "title_1",
    };
    let sql = format!("SELECT COALESCE({column}, '') FROM urls WHERE id = ?1");
    Ok(conn.query_row(&sql, [id], |r| r.get(0))?)
}

/// Warum die Adresse im neuen Crawl nicht zu prüfen ist.
fn unavailable(
    conn: &Connection,
    address: &str,
    element: Element,
) -> Result<Result<i64, Implementation>, StoreError> {
    let Some(id) = suggestions::url_id_of(conn, address)? else {
        return Ok(Err(Implementation::UrlNotFound));
    };
    let status: Option<u16> =
        conn.query_row("SELECT status_code FROM urls WHERE id = ?1", [id], |r| {
            r.get(0)
        })?;
    Ok(match status {
        Some(200) => Ok(id),
        // Ein Bild, das der Crawl nicht selbst abgerufen hat, lässt sich an seinen Einbindungen prüfen.
        None if element == Element::Alt => Ok(id),
        code => Err(Implementation::UrlNotAvailable(code.unwrap_or(0))),
    })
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
            let (status, current) = match unavailable(now, &entry.address, element)? {
                Err(status) => (status, BTreeSet::new()),
                Ok(id) => {
                    let (old, current) = if element == Element::Alt {
                        alt_values(before, now, &entry.address)?
                    } else {
                        let old = entry.current_value.clone().unwrap_or_default();
                        let new = page_value(now, id, element)?;
                        (BTreeSet::from([Some(old)]), BTreeSet::from([Some(new)]))
                    };
                    (status_among(&accepted.value, &old, &current), current)
                }
            };
            let texts: Vec<String> = current.into_iter().flatten().collect();
            out.push(ImplementationRow {
                status,
                current: texts
                    .iter()
                    .any(|t| !t.is_empty())
                    .then(|| texts.join(" | ")),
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

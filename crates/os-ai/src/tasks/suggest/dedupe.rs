//! Dublettenprüfung in zwei Stufen (AI-071, AI-075 Regel 3).
//!
//! * **Stufe 1** ([`SiteIndex::duplicate_of`]): je URL sofort gegen die bestehenden Werte aller **anderen
//!   indexierbaren** URLs des Crawls – unabhängig von der Verarbeitungsreihenfolge; löst Reparaturrunden aus.
//! * **Stufe 2** ([`post_pass_run`]): Nachlauf nach dem Ende eines Laufs ohne Request: die URLs des Laufs in
//!   aufsteigender Adressreihenfolge (Bytevergleich), der erste gültige Kandidat wird reserviert, ein identischer Kandidat
//!   einer späteren URL bzw. ein vorab reservierter Wert (frühere Ergebnisse außerhalb des Laufs, übernommene Werte;
//!   AI-071, Nachtrag K4-33) ergibt `duplicate_candidate:<Adresse>`, der nächste gültige rückt nach; bleibt keiner, gilt
//!   `No valid suggestion`. Das Ergebnis hängt nicht davon ab, welcher Worker zuerst fertig war. Nach einer Neuprüfung
//!   läuft er über alle Einträge der Datei ([`post_pass`], AI-075).
//!
//! Vergleich jeweils case-insensitiv nach Whitespace-Normalisierung ([`normalized`]).
use super::element::Element;
use super::validate::{collapse_whitespace, DUPLICATE_CANDIDATE};
use os_store::ai::suggestions::{
    ElementRecord, PageRow, ReviewStatus, STATUS_NO_VALID, STATUS_VALID,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Vergleichsform: Whitespace zusammengefasst, getrimmt, in Kleinbuchstaben.
pub fn normalized(text: &str) -> String {
    collapse_whitespace(text).to_lowercase()
}

/// Bestehende Werte und Adressen aller internen HTML-Seiten eines Crawls.
#[derive(Debug, Clone, Default)]
pub struct SiteIndex {
    addresses: BTreeMap<i64, String>,
    /// Normalisierter Wert → (Adresse, URL-ID) der indexierbaren URLs, aufsteigend nach Adresse (Bytes).
    values: HashMap<(Element, String), Vec<(String, i64)>>,
    /// Titles, denen die H1 einer URL nicht gleichen darf (AI-074, „H1 darf Title gleichen“ aus).
    titles: HashMap<i64, Vec<String>>,
}

impl SiteIndex {
    /// Aus den Seiten der Crawl-Datei ([`os_store::ai::suggestions::pages`]).
    pub fn from_pages(pages: &[PageRow]) -> Self {
        let mut index = Self::default();
        for p in pages {
            index.addresses.insert(p.url_id, p.address.clone());
            if !p.indexable {
                continue;
            }
            for (element, value) in [
                (Element::Title, p.title.as_deref()),
                (Element::MetaDescription, p.meta_description.as_deref()),
                (Element::H1, p.h1.as_deref()),
            ] {
                let Some(value) = value.map(normalized).filter(|v| !v.is_empty()) else {
                    continue;
                };
                index
                    .values
                    .entry((element, value))
                    .or_default()
                    .push((p.address.clone(), p.url_id));
            }
        }
        for list in index.values.values_mut() {
            list.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        }
        index
    }

    /// Ergänzt Adressen, z. B. die der Bilder (AI-073).
    pub fn add_addresses(&mut self, addresses: impl IntoIterator<Item = (i64, String)>) {
        self.addresses.extend(addresses);
    }

    /// „H1 darf Title gleichen“ ist aus (AI-074): `titles` sind der aktuelle und der übernommene Title der URL.
    pub fn forbid_titles(&mut self, url_id: i64, titles: Vec<String>) {
        self.titles.insert(url_id, titles);
    }

    /// Titles aus [`Self::forbid_titles`].
    pub fn forbidden_titles(&self, url_id: i64) -> &[String] {
        self.titles.get(&url_id).map_or(&[], Vec::as_slice)
    }

    /// Adresse einer URL.
    pub fn address(&self, url_id: i64) -> Option<&str> {
        self.addresses.get(&url_id).map(String::as_str)
    }

    /// Stufe 1: Adresse der (nach Bytes) ersten **anderen** indexierbaren URL mit demselben Wert.
    pub fn duplicate_of(&self, element: Element, url_id: i64, candidate: &str) -> Option<&str> {
        self.values
            .get(&(element, normalized(candidate)))?
            .iter()
            .find(|(_, id)| *id != url_id)
            .map(|(address, _)| address.as_str())
    }
}

/// Der sichtbare Kandidat ohne gültigen: der mit den wenigsten Verstößen, bei Gleichstand der erste (AI-075).
pub fn fewest_violations(record: &ElementRecord) -> Option<u32> {
    record
        .candidates
        .iter()
        .min_by_key(|c| (c.violations.len(), c.index))
        .map(|c| c.index)
}

/// Setzt Auswahl, Anzeigereihenfolge, Status und sichtbare Verstöße eines Eintrags aus der Gültigkeit seiner
/// Kandidaten (erster gültiger in Antwortreihenfolge, sonst der mit den wenigsten Verstößen).
pub fn select(record: &mut ElementRecord, finished: bool) {
    let selected = record
        .candidates
        .iter()
        .filter(|c| c.valid)
        .map(|c| c.index)
        .min();
    record.selected = selected;
    let visible = selected.or_else(|| fewest_violations(record));
    record.order = visible.into_iter().collect();
    record.violations = visible
        .and_then(|k| record.candidates.iter().find(|c| c.index == k))
        .map(|c| c.violations.clone())
        .unwrap_or_default();
    if selected.is_some() {
        record.status = STATUS_VALID.into();
    } else if finished {
        record.status = STATUS_NO_VALID.into();
    }
}

/// Übernommener Wert (`Review Status` `Accepted` oder `Edited`, AI-076): Die URL bleibt bei Läufen außen vor, ihr Eintrag
/// ändert sich im Nachlauf nie (AI-071, Nachtrag K4-33; AI-075, Nachtrag „Nachlauf nach einer Neuprüfung“).
pub fn taken_over(record: &ElementRecord) -> bool {
    matches!(record.review, ReviewStatus::Accepted | ReviewStatus::Edited)
}

/// Teilnahme am Nachlauf: Einträge mit Kandidaten und Status `Valid` bzw. `No valid suggestion` (AI-071, Nachtrag K4-32:
/// `Pending`, `Budget exceeded`, `Quota exceeded`, `Error: …` nehmen nicht teil).
fn has_result(record: &ElementRecord) -> bool {
    !record.candidates.is_empty()
        && (record.status == STATUS_VALID || record.status == STATUS_NO_VALID)
}

/// Kandidat 1 eines Eintrags, sofern gültig (der Wert, den der Nachlauf seines Laufs reserviert hat).
fn valid_first(record: &ElementRecord) -> Option<&str> {
    record
        .selected_candidate()
        .filter(|c| c.valid)
        .map(|c| c.value.as_str())
}

/// Reservierte Werte (normalisiert → Adresse der URL); bei gleichem Wert gilt die kleinere Adresse.
#[derive(Default)]
struct Reserved(HashMap<String, String>);

impl Reserved {
    fn add(&mut self, value: &str, address: &str) {
        let key = normalized(value);
        if !key.is_empty() {
            self.0.entry(key).or_insert_with(|| address.to_string());
        }
    }
}

/// Sortiert nach Adresse (Bytevergleich der normalisierten Adresse, AI-071).
fn by_address(records: &mut [ElementRecord], index: &SiteIndex) {
    let address = |r: &ElementRecord| index.address(r.url_id).unwrap_or("").to_string();
    records.sort_by(|a, b| address(a).as_bytes().cmp(address(b).as_bytes()));
}

/// Stufe 2 für die teilnehmenden Einträge in Adressreihenfolge gegen die vorab reservierten Werte.
fn stage_two(
    records: &mut [ElementRecord],
    index: &SiteIndex,
    duplicates: bool,
    mut reserved: Reserved,
    participates: impl Fn(&ElementRecord) -> bool,
) {
    for record in records.iter_mut() {
        if !participates(record) {
            continue;
        }
        let own = index.address(record.url_id).unwrap_or("").to_string();
        for c in &mut record.candidates {
            c.violations
                .retain(|v| !v.starts_with(&format!("{DUPLICATE_CANDIDATE}:")));
            c.valid = c.violations.is_empty();
        }
        if duplicates {
            let mut ordered: Vec<usize> = (0..record.candidates.len()).collect();
            ordered.sort_by_key(|i| record.candidates[*i].index);
            for i in ordered {
                let c = &mut record.candidates[i];
                if !c.valid {
                    continue;
                }
                let key = normalized(&c.value);
                match reserved.0.get(&key) {
                    Some(earlier) => {
                        c.violations
                            .push(format!("{DUPLICATE_CANDIDATE}:{earlier}"));
                        c.valid = false;
                    }
                    None => {
                        reserved.0.insert(key, own.clone());
                        break;
                    }
                }
            }
        }
        record.provisional = false;
        select(record, true);
    }
}

/// Stufe 2 über **alle** Einträge eines Elements in der Crawl-Datei (ohne Request), z. B. nach einer Neuprüfung (AI-075,
/// Nachtrag 28.11.2026 „Nachlauf nach einer Neuprüfung“): Übernommene Werte (`Accepted`/`Edited`) sind vorab reserviert,
/// ihre Einträge ändern sich nie; Kandidat 1 der übrigen Einträge darf sich ändern. Teil nehmen Einträge mit Kandidaten und
/// Status `Valid` bzw. `No valid suggestion`; Fehler-, Pending- und übersprungene Einträge bleiben unverändert (außer dem
/// Kennzeichen „vorläufig“, das danach bei keinem nicht übernommenen Eintrag mehr gesetzt ist). `duplicates = false`
/// (Regel 3 abgeschaltet) entfernt nur frühere Nachlauf-Verstöße. Rückgabe: Einträge in Adressreihenfolge.
pub fn post_pass(
    mut records: Vec<ElementRecord>,
    index: &SiteIndex,
    duplicates: bool,
) -> Vec<ElementRecord> {
    by_address(&mut records, index);
    let mut reserved = Reserved::default();
    for r in records.iter().filter(|r| taken_over(r)) {
        if let Some(a) = &r.accepted {
            reserved.add(&a.value, index.address(r.url_id).unwrap_or(""));
        }
    }
    stage_two(&mut records, index, duplicates, reserved, |r| {
        !taken_over(r) && has_result(r)
    });
    for r in records.iter_mut().filter(|r| !taken_over(r)) {
        r.provisional = false;
    }
    records
}

/// Stufe 2 nach dem Ende eines Laufs (AI-071, Nachträge 28.11.2026 K4-32 und K4-33), ohne Request: Teil nehmen nur die
/// Einträge des Laufs (`run`, URL-IDs) mit Ergebnis, in Adressreihenfolge. Vorab reserviert sind (i) der gültige
/// Kandidat 1 jeder URL außerhalb des Laufs mit nicht vorläufigem Ergebnis und (ii) der übernommene Wert jeder URL mit
/// `Accepted`/`Edited` (bei ihnen auch ihr gültiger Kandidat 1). Einträge außerhalb des Laufs und übernommene Einträge
/// ändern sich nie; vorläufige Einträge außerhalb des Laufs bleiben vorläufig und reservieren nichts. Danach ist kein
/// Eintrag des Laufs mehr vorläufig. Rückgabe: alle Einträge in Adressreihenfolge.
pub fn post_pass_run(
    mut records: Vec<ElementRecord>,
    run: &BTreeSet<i64>,
    index: &SiteIndex,
    duplicates: bool,
) -> Vec<ElementRecord> {
    by_address(&mut records, index);
    let in_run = |r: &ElementRecord| run.contains(&r.url_id) && !taken_over(r);
    let mut reserved = Reserved::default();
    for r in records.iter().filter(|r| !in_run(r)) {
        let address = index.address(r.url_id).unwrap_or("");
        if taken_over(r) {
            if let Some(a) = &r.accepted {
                reserved.add(&a.value, address);
            }
        }
        if taken_over(r) || (!r.provisional && has_result(r)) {
            if let Some(v) = valid_first(r) {
                reserved.add(v, address);
            }
        }
    }
    stage_two(&mut records, index, duplicates, reserved, |r| {
        in_run(r) && has_result(r)
    });
    for r in records.iter_mut().filter(|r| in_run(r)) {
        r.provisional = false;
    }
    records
}

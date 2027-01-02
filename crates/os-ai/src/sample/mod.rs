//! Stichprobenlauf (08 AI-023): wählt aus den Seiten eines Laufs eine reproduzierbare Zufallsstichprobe und rechnet ihre
//! Kosten auf den ganzen Lauf hoch. Reine Rechnung; der Aufrufer schränkt damit die Seiten des Auftrags ein, die Antworten
//! landen wie sonst im Cache (AI-015).
//!
//! Der Rang einer Seite hängt nur von Seed und Adresse ab. Die Auswahl ist deshalb unabhängig von der Reihenfolge der
//! Eingabe, von den Kennungen der Crawl-Datei und von der Plattform.
use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use os_model::budget::MicroUsd;

/// Größe ohne Angabe.
pub const DEFAULT_SIZE: u16 = 25;
/// Zulässige Größen.
pub const SIZES: RangeInclusive<u16> = 5..=500;

/// Einstellungen einer Stichprobe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleSpec {
    pub size: u16,
    pub seed: u64,
    /// Nach Segmenten schichten.
    pub stratified: bool,
}

impl Default for SampleSpec {
    fn default() -> Self {
        Self {
            size: DEFAULT_SIZE,
            seed: 0,
            stratified: false,
        }
    }
}

/// Eine Seite, die in die Stichprobe kommen kann.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub url_id: i64,
    pub url: String,
    /// Positionen der Segmente dieser Seite; leer = keinem zugeordnet.
    pub segments: Vec<i64>,
}

fn rank(seed: u64, url: &str) -> String {
    crate::cache::sha256_hex(format!("{seed}\n{url}").as_bytes())
}

/// Schicht einer Seite für die Anteile: ihr erstes Segment, sonst die gemeinsame Schicht ohne Segment.
fn stratum(c: &Candidate) -> Option<i64> {
    c.segments.iter().min().copied()
}

/// Wählt die Stichprobe: höchstens `spec.size` Kennungen, aufsteigend.
///
/// Geschichtet erhält zuerst jedes Segment mit mindestens einer Seite eine Seite, bis die Größe erschöpft ist; die übrigen
/// Plätze verteilen sich nach dem Anteil der Segmente an allen Seiten.
pub fn select(spec: &SampleSpec, candidates: &[Candidate]) -> Vec<i64> {
    let size = usize::from(spec.size);
    let mut ranked: Vec<(String, &Candidate)> = candidates
        .iter()
        .map(|c| (rank(spec.seed, &c.url), c))
        .collect();
    ranked.sort_by(|a, b| (&a.0, &a.1.url).cmp(&(&b.0, &b.1.url)));
    ranked.dedup_by(|a, b| a.1.url_id == b.1.url_id);
    let mut chosen: BTreeSet<i64> = BTreeSet::new();
    if spec.stratified {
        let segments: BTreeSet<i64> = candidates.iter().flat_map(|c| c.segments.clone()).collect();
        for segment in segments {
            if chosen.len() >= size {
                break;
            }
            let members = || ranked.iter().filter(|(_, c)| c.segments.contains(&segment));
            if members().any(|(_, c)| chosen.contains(&c.url_id)) {
                continue;
            }
            chosen.extend(members().next().map(|(_, c)| c.url_id));
        }
        // Freie Plätze: jeweils die Schicht, die am weitesten unter ihrem Anteil liegt.
        let strata: BTreeSet<Option<i64>> = candidates.iter().map(stratum).collect();
        let total = ranked.len();
        while chosen.len() < size.min(total) {
            let next = strata
                .iter()
                .filter_map(|s| {
                    let members = || ranked.iter().filter(|(_, c)| stratum(c) == *s);
                    let free = members().find(|(_, c)| !chosen.contains(&c.url_id))?;
                    let taken = members().filter(|(_, c)| chosen.contains(&c.url_id));
                    let due = members().count() * size.min(total);
                    let gap = due as i128 - (taken.count() * total) as i128;
                    Some((gap, std::cmp::Reverse(*s), free.1.url_id))
                })
                .max();
            let Some((_, _, id)) = next else { break };
            chosen.insert(id);
        }
    } else {
        chosen.extend(ranked.iter().take(size).map(|(_, c)| c.url_id));
    }
    chosen.into_iter().collect()
}

/// Rechnet die Kosten von `sampled` Einträgen auf `total` hoch; `None` ohne Einträge.
pub fn extrapolate(cost: MicroUsd, sampled: u64, total: u64) -> Option<MicroUsd> {
    let sum = u128::from(cost.0) * u128::from(total);
    let part = sum.checked_div(u128::from(sampled))?;
    Some(MicroUsd(u64::try_from(part).unwrap_or(u64::MAX)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 61 Seiten in ungleich großen Segmenten: 40 Produkte, 15 Magazin, 4 Service, 1 Impressum, 1 ohne Segment.
    fn shop() -> Vec<Candidate> {
        (0..61)
            .map(|i| {
                let (name, segments) = match i {
                    0..=39 => ("products", vec![0]),
                    40..=54 => ("magazine", vec![1]),
                    55..=58 => ("service", vec![2]),
                    59 => ("imprint", vec![3]),
                    _ => ("start", vec![]),
                };
                Candidate {
                    url_id: i64::from(i) + 1,
                    url: format!("http://shop.test/{name}/{i}"),
                    segments,
                }
            })
            .collect()
    }

    fn in_segment(pages: &[Candidate], ids: &[i64], segment: i64) -> usize {
        let hit = |c: &&Candidate| ids.contains(&c.url_id) && c.segments.contains(&segment);
        pages.iter().filter(hit).count()
    }

    // spec: AI-023 [M4]
    // Gleicher Seed → gleiche Stichprobe, auch bei anderer Reihenfolge der Seiten; ein anderer Seed wählt anders.
    #[test]
    fn the_same_seed_selects_the_same_pages() {
        let pages = shop();
        let mut reversed = pages.clone();
        reversed.reverse();
        for stratified in [false, true] {
            let spec = SampleSpec {
                size: 25,
                seed: 7,
                stratified,
            };
            let first = select(&spec, &pages);
            assert_eq!(first.len(), 25);
            assert_eq!(first, select(&spec, &pages));
            assert_eq!(first, select(&spec, &reversed));
            assert_ne!(first, select(&SampleSpec { seed: 8, ..spec }, &pages));
        }
    }

    // spec: AI-023 [M4]
    // Geschichtet: jedes Segment mit mindestens einer Seite ist vertreten, bis die Größe erschöpft ist; große Segmente
    // behalten den größeren Anteil.
    #[test]
    fn a_stratified_sample_covers_every_segment() {
        let pages = shop();
        for seed in 0..50 {
            let spec = SampleSpec {
                size: 5,
                seed,
                stratified: true,
            };
            let ids = select(&spec, &pages);
            assert_eq!(ids.len(), 5);
            for segment in 0..4 {
                assert!(in_segment(&pages, &ids, segment) >= 1, "{seed}: {segment}");
            }
            let ids = select(&SampleSpec { size: 25, ..spec }, &pages);
            assert_eq!(ids.len(), 25);
            assert!((14..=17).contains(&in_segment(&pages, &ids, 0)), "{seed}");
        }
        // Mehr Segmente als Plätze: die Größe bleibt.
        let many: Vec<Candidate> = (0..9)
            .map(|i| Candidate {
                url_id: i,
                url: format!("http://shop.test/{i}"),
                segments: vec![i],
            })
            .collect();
        let spec = SampleSpec {
            size: 5,
            seed: 1,
            stratified: true,
        };
        assert_eq!(select(&spec, &many).len(), 5);
    }

    // spec: AI-023 [M4]
    // Weniger Seiten als die Größe: alle; keine Seiten: leer.
    #[test]
    fn a_small_crawl_is_taken_whole() {
        let pages: Vec<Candidate> = shop().into_iter().take(3).collect();
        for stratified in [false, true] {
            let spec = SampleSpec {
                stratified,
                ..SampleSpec::default()
            };
            assert_eq!(select(&spec, &pages), vec![1, 2, 3]);
            assert!(select(&spec, &[]).is_empty());
        }
    }

    // spec: AI-023 [M4]
    #[test]
    fn costs_scale_with_the_number_of_entries() {
        let cost = MicroUsd(100_000);
        assert_eq!(extrapolate(cost, 25, 61), Some(MicroUsd(244_000)));
        assert_eq!(extrapolate(cost, 0, 61), None);
        let max = MicroUsd(u64::MAX);
        assert_eq!(extrapolate(max, 1, 2), Some(max));
    }
}

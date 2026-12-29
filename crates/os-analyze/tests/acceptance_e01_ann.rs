//! Unabhängige Abnahmetests E01: Übergang von der exakten Rechnung zur Näherung (INTEG-181, Leistungskriterium).
//!
//! Erwartungen ausschließlich aus `docs/spec/04-custom-integrations.md`; die Vergleichswerte rechnet dieser Test selbst über alle
//! Paare. Die großen Mengen sind ignorierte Benchmarks:
//! `cargo test --release -p os-analyze --test acceptance_e01_ann -- --ignored --nocapture --test-threads=1`.
// acceptance: independent

mod acceptance_e01_support;

use std::time::Instant;

use acceptance_e01_support::*;
use os_analyze::semantic::{SearchOptions, EXACT_LIMIT};
use os_model::CancelToken;

/// Näherung ab der ersten Seite, Aufwand je Seite wie im Produkt.
fn approximate() -> SearchOptions {
    SearchOptions {
        exact_limit: 0,
        ..SearchOptions::default()
    }
}

// spec: INTEG-181
// acceptance: independent
// Festlegung 23.12.2026: bis 100.000 Seiten exakt, darüber genähert mit einem Budget von 32.768. Die Grenze selbst gehört noch
// zur exakten Rechnung.
#[test]
fn the_switch_happens_above_the_limit() {
    assert_eq!(EXACT_LIMIT, 100_000);
    assert_eq!(SearchOptions::default().exact_limit, 100_000);
    assert_eq!(SearchOptions::default().candidate_budget, 32_768);
    let site = Site::new(&ten_pages());
    let cfg = config();
    for (exact_limit, approximate) in [(9, true), (10, false), (11, false)] {
        let options = SearchOptions {
            exact_limit,
            ..SearchOptions::default()
        };
        let analysis = site.load_with(&cfg, &source(12), options);
        assert_eq!(analysis.is_approximate(), approximate, "{exact_limit}");
    }
}

// spec: INTEG-181
// acceptance: independent
// Auf der 10-Seiten-Fixture sind Näherung und exakte Rechnung identisch, auch in der Detailansicht (INTEG-183).
#[test]
fn ten_pages_are_identical_in_both_modes() {
    let site = Site::new(&ten_pages());
    let mut cfg = config();
    for threshold in [0.95, 0.5, 0.98] {
        cfg.embeddings.similarity_threshold = threshold;
        let exact = site.load(&cfg, &source(12));
        let near = site.load_with(&cfg, &source(12), approximate());
        assert!(near.is_approximate() && !exact.is_approximate());
        let rows = run(&near, &cfg);
        assert_eq!(rows, run(&exact, &cfg));
        for row in &rows {
            assert_eq!(
                partners(&near, &cfg, &site.file, &row.path),
                partners(&exact, &cfg, &site.file, &row.path)
            );
        }
    }
}

// spec: INTEG-181
// acceptance: independent
// Trefferquote gegen die eigene Rechnung über alle Paare: nächster Partner ≥ 99 %, eingebettete Paare ≥ 99 % (990 von 1.000).
#[test]
fn the_approximation_reaches_the_recall_of_the_spec() {
    let data = clustered(2_500, 48, 250, 181);
    let site = Site::new(&data.pages);
    let cfg = config();
    let rows = run(&site.load_with(&cfg, &source(48), approximate()), &cfg);
    check_recall(&data, &rows, true);
}

// spec: INTEG-184
// acceptance: independent
// Regeln gelten auch in der Näherung: nie ein unzulässiger Partner, wenige zulässige Ziele werden trotzdem gefunden.
#[test]
fn rules_hold_in_the_approximation() {
    let mut data = clustered(1_200, 32, 100, 184).pages;
    for (i, (path, _)) in data.iter_mut().enumerate() {
        let area = match i % 40 {
            0 => "neu",
            1..=9 => "alt",
            _ => "blog",
        };
        *path = format!("/{area}{path}");
    }
    let site = Site::new(&data);
    let mut cfg = config();
    cfg.embeddings.similarity_threshold = 0.6;
    cfg.embeddings.pair_rules = vec![pair("/alt/", "/neu/")];
    let allowed = |a: &str, b: &str| a.starts_with("/alt/") && b.starts_with("/neu/");
    let wanted = expected(&data, &cfg, allowed);
    let rows = run(&site.load_with(&cfg, &source(32), approximate()), &cfg);
    let mut hits = 0;
    let mut sources = 0;
    for (row, wanted) in rows.iter().zip(&wanted) {
        assert_eq!(row.path, wanted.path);
        close(row.relevance.unwrap(), wanted.relevance.unwrap());
        if row.path.starts_with("/alt/") {
            sources += 1;
            let closest = row.closest.as_ref().map(|c| c.0.as_str());
            assert!(closest.is_none_or(|c| allowed(&row.path, c)));
            hits += usize::from(closest == wanted.closest.as_ref().map(|c| c.0.as_str()));
        } else {
            assert_eq!((&row.closest, row.similar), (&None, Some(0)));
        }
    }
    assert!(
        sources >= 200 && hits * 100 >= sources * 99,
        "{hits} von {sources}"
    );
}

// spec: INTEG-181
// acceptance: independent
// Was die Näherung meldet, stimmt immer: Der Wert gehört zum genannten Partner, die Anzahl übersteigt nie die wahre und passt zur
// Detailansicht; Wiederholung und Threadzahl ändern nichts. Auch mit sehr kleinem Aufwand je Seite.
#[test]
fn reported_values_are_true_and_repeatable_even_with_little_effort() {
    let data = clustered(1_500, 32, 100, 77);
    let site = Site::new(&data.pages);
    let mut cfg = config();
    cfg.embeddings.similarity_threshold = 0.7;
    let units: std::collections::BTreeMap<_, _> = data
        .pages
        .iter()
        .map(|(p, v)| (p.as_str(), unit(v)))
        .collect();
    let mut first = None;
    for threads in [1, 4, 4] {
        let options = SearchOptions {
            exact_limit: 0,
            candidate_budget: 64,
            threads,
        };
        let analysis = site.load_with(&cfg, &source(32), options);
        let rows = run(&analysis, &cfg);
        assert_eq!(run(&analysis, &cfg), rows);
        for row in &rows {
            let own = &units[row.path.as_str()];
            let others = units.iter().filter(|(p, _)| **p != row.path);
            let most = others.filter(|(_, u)| dot(own, u) >= 0.7 - EPS).count();
            assert!(row.similar.unwrap() as usize <= most, "{}", row.path);
            if let Some((partner, score)) = &row.closest {
                assert_ne!(partner, &row.path);
                close(*score, dot(own, &units[partner.as_str()]));
            }
            if threads == 1 {
                let list = partners(&analysis, &cfg, &site.file, &row.path);
                assert_eq!(list.len(), row.similar.unwrap() as usize, "{}", row.path);
            }
        }
        assert_eq!(first.get_or_insert_with(|| rows.clone()), &rows);
    }
}

/// Einheitsvektoren hintereinander, `f32`.
fn flat(pages: &[(String, Vec<f32>)]) -> Vec<f32> {
    pages.iter().flat_map(|(_, v)| f32s(&unit(v))).collect()
}

fn dot32(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0_f32; 16];
    let ((a, a_rest), (b, b_rest)) = (a.as_chunks::<16>(), b.as_chunks::<16>());
    let rest: f32 = a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum();
    for (x, y) in a.iter().zip(b) {
        for ((lane, x), y) in lanes.iter_mut().zip(x).zip(y) {
            *lane += x * y;
        }
    }
    lanes.iter().sum::<f32>() + rest
}

/// Nächster Partner jeder Seite über alle Paare, verteilt auf die Kerne.
fn reference_closest(pages: &[(String, Vec<f32>)]) -> Vec<usize> {
    let dimensions = pages[0].1.len();
    let data = flat(pages);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut closest = vec![0; pages.len()];
    let part = pages.len().div_ceil(threads);
    std::thread::scope(|scope| {
        for (t, out) in closest.chunks_mut(part).enumerate() {
            let data = &data;
            scope.spawn(move || {
                for (i, slot) in out.iter_mut().enumerate() {
                    let i = t * part + i;
                    let own = &data[i * dimensions..(i + 1) * dimensions];
                    let mut best = f32::NEG_INFINITY;
                    for (j, other) in data.chunks_exact(dimensions).enumerate() {
                        if i == j {
                            continue;
                        }
                        let score = dot32(own, other);
                        if score > best {
                            (best, *slot) = (score, j);
                        }
                    }
                }
            });
        }
    });
    closest
}

/// Mindestens 99 % der eingebetteten Paare (die einzigen ab der Schwelle), je Seite als nächster Partner. Mit `every_closest` auch
/// 99 % aller nächsten Partner; ohne darf er unterhalb der Schwelle abweichen (Festlegung 23.12.2026) und wird nur gemeldet.
fn check_recall(data: &Clustered, rows: &[Out], every_closest: bool) {
    assert_eq!(rows.len(), data.pages.len());
    let closest = reference_closest(&data.pages);
    let mut same = 0;
    for ((path, _), wanted) in data.pages.iter().zip(closest) {
        let row = &rows[rows
            .binary_search_by(|r| r.path.as_str().cmp(path))
            .unwrap()];
        let found = row.closest.as_ref().map(|c| c.0.as_str());
        same += usize::from(found == Some(data.pages[wanted].0.as_str()));
    }
    let find = |path: &String| &rows[rows.binary_search_by(|r| r.path.cmp(path)).unwrap()];
    let pairs = data
        .pairs
        .iter()
        .filter(|(a, b)| {
            is_similar(find(a))
                && is_similar(find(b))
                && find(a).closest.as_ref().map(|c| &c.0) == Some(b)
                && find(b).closest.as_ref().map(|c| &c.0) == Some(a)
        })
        .count();
    println!(
        "nächster Partner: {same} von {}, Paare: {pairs} von {}",
        rows.len(),
        data.pairs.len()
    );
    if every_closest {
        assert!(same * 100 >= rows.len() * 99, "{same} von {}", rows.len());
    }
    assert!(pairs * 100 >= data.pairs.len() * 99, "{pairs} Paare");
}

fn large(count: usize, options: SearchOptions, approximate: bool) {
    let data = clustered(count, 256, 1_000, 60);
    let site = Site::new(&data.pages);
    let cfg = config();
    let analysis = site.load_with(&cfg, &source(256), options);
    assert_eq!(analysis.is_approximate(), approximate);
    let start = Instant::now();
    let rows = run(&analysis, &cfg);
    println!(
        "{count} URLs, genähert {approximate}: {:?}",
        start.elapsed()
    );
    check_recall(&data, &rows, !approximate);
}

// spec: INTEG-181
// acceptance: independent
// Eigener Datensatz nach der Beschreibung von `embed-bench-60k`: 60.000 Vektoren mit 256 Dimensionen, Gruppen, 1.000 Paare
// ≥ 0,95, fester Seed. Im Produkt rechnet diese Menge seit der Festlegung vom 23.12.2026 exakt; die Näherung wird erzwungen.
#[test]
#[ignore = "Benchmark: 60.000 Vektoren, Vergleich über alle Paare, nur im Release-Profil sinnvoll"]
fn benchmark_60k_reaches_the_recall_of_the_spec() {
    large(60_000, SearchOptions::default(), false);
    large(60_000, approximate(), true);
}

// spec: INTEG-181
// acceptance: independent
// Dieselbe Quote der Paare über der Grenze von 100.000, wo das Produkt von selbst nähert.
#[test]
#[ignore = "Benchmark: 150.000 Vektoren, Vergleich über alle Paare, nur im Release-Profil sinnvoll"]
fn benchmark_150k_reaches_the_recall_of_the_spec() {
    large(150_000, SearchOptions::default(), true);
}

// spec: INTEG-181
// acceptance: independent
// 10.000 URLs mit 768 Dimensionen exakt in höchstens 60 s auf dem Mac mini mit acht Kernen.
#[test]
#[ignore = "Benchmark: Budget der Spec auf der Referenzmaschine, nur im Release-Profil"]
fn benchmark_10k_with_768_dimensions_stays_within_60_seconds() {
    let data = clustered(10_000, 768, 100, 10);
    let site = Site::new(&data.pages);
    let cfg = config();
    let start = Instant::now();
    let analysis = site.load(&cfg, &source(768));
    assert!(!analysis.is_approximate());
    let rows = analysis.run(&cfg.embeddings, &CancelToken::new()).unwrap();
    let elapsed = start.elapsed();
    assert_eq!(rows.len(), 10_000);
    println!("10.000 URLs exakt: {elapsed:?}");
    assert!(elapsed.as_secs_f64() <= 60.0, "{elapsed:?}");
}

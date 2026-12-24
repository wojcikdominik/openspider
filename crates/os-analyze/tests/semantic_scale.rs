//! Semantische Ähnlichkeit auf erzeugten Mengen: Näherung gegen exakte Rechnung, Gleichheit über Threadzahlen, Abbruch im Lauf
//! und die Größen aus INTEG-181 als Benchmark.
#[path = "framework_common.rs"]
mod common;

use std::time::Instant;

use os_analyze::semantic::{SearchOptions, SemanticAnalysis, SemanticError, SemanticRow};
use os_model::{CancelToken, CrawlConfig};
use os_store::ai::embeddings::{self, EmbeddingSource, NewEmbedding};
use os_store::CrawlFile;

/// SplitMix64; fester Startwert, keine Abhängigkeit von einer Crate-Version.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }
    /// Gleichverteilte Richtung (normalverteilte Komponenten nach Box-Muller).
    fn direction(&mut self, d: usize) -> Vec<f64> {
        let v: Vec<f64> = (0..d)
            .map(|_| {
                let radius = (-2.0 * (1.0 - self.next()).ln()).sqrt();
                radius * (std::f64::consts::TAU * self.next()).cos()
            })
            .collect();
        let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
        v.into_iter().map(|x| x / norm).collect()
    }
    /// Richtung mit genau diesem Kosinus zu `center`.
    fn near(&mut self, center: &[f64], cosine: f64) -> Vec<f64> {
        let noise = self.direction(center.len());
        let along: f64 = noise.iter().zip(center).map(|(x, c)| x * c).sum();
        let rest: Vec<f64> = noise
            .iter()
            .zip(center)
            .map(|(x, c)| x - along * c)
            .collect();
        let norm = rest.iter().map(|x| x * x).sum::<f64>().sqrt();
        let sine = (1.0 - cosine * cosine).sqrt();
        rest.iter()
            .zip(center)
            .map(|(x, c)| cosine * c + sine * x / norm)
            .collect()
    }
}

/// Aufbau wie `embed-bench-60k` (INTEG-181): Zufallsvektoren, Gruppen und eingebettete Paare mit Kosinus 0,97.
///
/// `pairs` Paare zuerst (Adressen `p…`), dann je zur Hälfte Gruppen von 50 Seiten (Kosinus 0,85 zur Mitte) und freie
/// Zufallsvektoren. `isolated = false` legt alle übrigen Seiten in Gruppen.
fn generate(n: usize, d: usize, pairs: usize, isolated: bool) -> Vec<(String, Vec<f32>)> {
    let mut random = Random(0xe01);
    let mut out = Vec::with_capacity(n);
    let single = |v: Vec<f64>| v.into_iter().map(|x| x as f32).collect::<Vec<_>>();
    for p in 0..pairs {
        let a = random.direction(d);
        let b = random.near(&a, 0.97);
        out.push((format!("p{p:05}a"), single(a)));
        out.push((format!("p{p:05}b"), single(b)));
    }
    let mut center = random.direction(d);
    for i in 0..n - 2 * pairs {
        let vector = if isolated && i % 2 == 0 {
            random.direction(d)
        } else {
            // Je Mitte 50 Seiten; bei `isolated` liegen sie auf den ungeraden Plätzen.
            if (isolated && i % 100 == 1) || (!isolated && i % 50 == 0) {
                center = random.direction(d);
            }
            random.near(&center, 0.85)
        };
        out.push((format!("s{:06}", (i * 7919) % 1_000_003), single(vector)));
    }
    out
}

fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.embeddings.similarity_enabled = true;
    cfg.embeddings.low_relevance_enabled = true;
    cfg
}

fn store(vectors: &[(String, Vec<f32>)]) -> (tempfile::TempDir, CrawlFile, EmbeddingSource) {
    let dir = tempfile::tempdir().unwrap();
    let (_, file) = common::create(dir.path(), "menge.ospider", 0xe01);
    let source = EmbeddingSource {
        prompt_id: "satz".into(),
        prompt_version: "1".into(),
        provider: "mock".into(),
        model: "modell".into(),
        dimensions: vectors[0].1.len() as u32,
    };
    file.conn().execute_batch("BEGIN").unwrap();
    for (id, (address, vector)) in (1_i64..).zip(vectors) {
        common::insert(&file, &[common::row(id, address)]);
        let new = NewEmbedding {
            url_id: id,
            input_hash: "hash",
            vector,
        };
        embeddings::put(file.conn(), &source, &[new]).unwrap();
    }
    file.conn().execute_batch("COMMIT").unwrap();
    (dir, file, source)
}

fn load(file: &CrawlFile, source: &EmbeddingSource, options: SearchOptions) -> SemanticAnalysis {
    SemanticAnalysis::load(file, &config(), source, None, options, &CancelToken::new()).unwrap()
}

fn run(analysis: &SemanticAnalysis) -> Vec<SemanticRow<'_>> {
    analysis
        .run(&config().embeddings, &CancelToken::new())
        .unwrap()
}

fn options(exact_limit: usize, candidate_budget: usize, threads: usize) -> SearchOptions {
    SearchOptions {
        exact_limit,
        candidate_budget,
        threads,
    }
}

/// Anteil gleicher nächster Partner und Zahl der gefundenen eingebetteten Paare.
fn agreement(exact: &[SemanticRow<'_>], other: &[SemanticRow<'_>]) -> (f64, usize) {
    assert_eq!(exact.len(), other.len());
    let same = exact
        .iter()
        .zip(other)
        .filter(|(a, b)| a.closest.map(|c| c.url_id) == b.closest.map(|c| c.url_id))
        .count();
    let pairs = other
        .iter()
        .filter(|r| {
            r.address.starts_with('p')
                && r.address.ends_with('a')
                && r.closest.is_some_and(|c| {
                    c.score >= 0.95 && c.address[..6] == r.address[..6] && r.similar > Some(0)
                })
        })
        .count();
    (same as f64 / exact.len() as f64, pairs)
}

// spec: INTEG-181
#[test]
fn approximation_agrees_with_the_exact_result() {
    let (_dir, file, source) = store(&generate(2_000, 24, 100, false));
    let exact = load(&file, &source, options(50_000, 1, 0));
    assert!(!exact.is_approximate());
    let expected = run(&exact);
    // Budget über alle Ziele: bitgleich, die Fenster verlieren nichts.
    let full = load(&file, &source, options(1_999, 2_000, 0));
    assert!(full.is_approximate());
    assert_eq!(run(&full), expected);
    // Rund ein Siebtel der Ziele je Quelle: Grenzen aus INTEG-181.
    let partial = load(&file, &source, options(1_999, 300, 0));
    let (closest, pairs) = agreement(&expected, &run(&partial));
    assert!(closest >= 0.99, "gleiche nächste Partner: {closest}");
    assert!(pairs >= 99, "gefundene Paare: {pairs}");
}

// spec: INTEG-181
#[test]
fn the_exact_limit_is_inclusive() {
    let (_dir, file, source) = store(&generate(20, 4, 0, false));
    assert!(!load(&file, &source, options(20, 5, 1)).is_approximate());
    assert!(load(&file, &source, options(19, 5, 1)).is_approximate());
    assert_eq!(SearchOptions::default().exact_limit, 100_000);
    assert_eq!(SearchOptions::default().candidate_budget, 32_768);
}

// spec: INTEG-181
// spec: INTEG-182
#[test]
fn thread_count_and_insertion_order_do_not_change_a_single_bit() {
    let mut vectors = generate(700, 16, 40, true);
    // Viele identische Seiten: jeder Partner steht gleichauf.
    let copy = vectors[0].1.clone();
    for (address, vector) in vectors.iter_mut().skip(100).take(150) {
        address.insert(0, 'k');
        vector.clone_from(&copy);
    }
    let (_dir, file, source) = store(&vectors);
    vectors.reverse();
    let (_dir2, reversed, _) = store(&vectors);
    let bits = |file: &CrawlFile, options| {
        let analysis = load(file, &source, options);
        run(&analysis)
            .iter()
            .map(|r| {
                (
                    r.address.to_owned(),
                    r.closest.map(|c| (c.address.to_owned(), c.score.to_bits())),
                    r.similar,
                    r.relevance.map(f64::to_bits),
                )
            })
            .collect::<Vec<_>>()
    };
    for (limit, budget) in [(50_000, 1), (0, 80)] {
        let expected = bits(&file, options(limit, budget, 1));
        assert!(expected.iter().any(|r| r.2 >= Some(80)));
        for threads in [2, 3, 8] {
            assert_eq!(bits(&file, options(limit, budget, threads)), expected);
        }
        assert_eq!(bits(&reversed, options(limit, budget, 4)), expected);
    }
}

// spec: INTEG-183
#[test]
fn approximate_partner_lists_match_the_counts_of_the_run() {
    let (_dir, file, source) = store(&generate(400, 8, 50, true));
    let analysis = load(&file, &source, options(0, 60, 0));
    let mut cfg = config().embeddings;
    cfg.similarity_threshold = 0.7;
    let rows = analysis.run(&cfg, &CancelToken::new()).unwrap();
    assert!(rows.iter().any(|r| r.similar > Some(2)));
    for row in &rows {
        let partners = analysis
            .partners(row.url_id, &cfg, &CancelToken::new())
            .unwrap();
        assert_eq!(Some(partners.len() as u32), row.similar);
        assert!(partners.windows(2).all(|p| p[0].score >= p[1].score));
    }
}

// spec: INTEG-181
#[test]
fn a_running_analysis_stops_when_cancelled() {
    let (_dir, file, source) = store(&generate(1_500, 32, 0, false));
    for limit in [50_000, 0] {
        let analysis = load(&file, &source, options(limit, 1_500, 1));
        let token = CancelToken::new();
        let cfg = config().embeddings;
        std::thread::scope(|scope| {
            scope.spawn(|| {
                // Der Fortschritt verlässt 0,1 erst, wenn die Suche selbst läuft.
                while token.progress() <= 0.1 {
                    std::thread::yield_now();
                }
                token.cancel();
            });
            assert!(matches!(
                analysis.run(&cfg, &token),
                Err(SemanticError::Cancelled(_))
            ));
        });
        assert!(token.progress() < 1.0);
    }
}

fn timed<'a>(label: &str, analysis: &'a SemanticAnalysis) -> Vec<SemanticRow<'a>> {
    let start = Instant::now();
    let rows = run(analysis);
    println!("E01 {label}: {:.2} s", start.elapsed().as_secs_f64());
    rows
}

// spec: INTEG-181
#[test]
#[ignore = "Benchmark: 10.000 URLs × 768 Dimensionen exakt, Release-Profil, Mac mini"]
fn bench_exact_10k() {
    let (_dir, file, source) = store(&generate(10_000, 768, 1_000, true));
    let start = Instant::now();
    let analysis = load(&file, &source, SearchOptions::default());
    println!("E01 10k laden: {:.2} s", start.elapsed().as_secs_f64());
    timed("10k exakt", &analysis);
    assert!(start.elapsed().as_secs() <= 60);
}

// spec: INTEG-181
#[test]
#[ignore = "Benchmark: 50.000 URLs × 768 Dimensionen exakt, Release-Profil, Mac mini"]
fn bench_exact_50k() {
    let (_dir, file, source) = store(&generate(50_000, 768, 1_000, true));
    let analysis = load(&file, &source, SearchOptions::default());
    timed("50k exakt", &analysis);
}

// spec: INTEG-181
#[test]
#[ignore = "Benchmark: 110.000 URLs × 256 Dimensionen, Näherung gegen exakte Rechnung, Release-Profil, Mac mini"]
fn bench_approximate_110k() {
    let (_dir, file, source) = store(&generate(110_000, 256, 1_000, true));
    let exact = load(&file, &source, options(usize::MAX, 1, 0));
    let expected = timed("110k exakt", &exact);
    let analysis = load(&file, &source, SearchOptions::default());
    assert!(analysis.is_approximate());
    let (closest, pairs) = agreement(&expected, &timed("110k Näherung", &analysis));
    println!("E01 110k Näherung: gleiche Partner {closest:.4}, Paare {pairs}/1000");
    // Festlegung 23.12.2026: Gemessen werden die Paare über der Schwelle; darunter kann der nächste Partner abweichen.
    assert!(pairs >= 990);
}

// spec: INTEG-181
#[test]
#[ignore = "Benchmark: 60.000 URLs in Themengruppen mit einem Zehntel des Budgets, Release-Profil, Mac mini"]
fn bench_reduced_budget_60k() {
    let (_dir, file, source) = store(&generate(60_000, 768, 1_000, false));
    let exact = load(&file, &source, options(usize::MAX, 1, 0));
    let expected = timed("60k Gruppen exakt", &exact);
    let analysis = load(&file, &source, options(50_000, 6_000, 0));
    let (closest, pairs) = agreement(&expected, &timed("60k Gruppen Budget 6000", &analysis));
    println!("E01 60k Gruppen Budget 6000: gleiche Partner {closest:.4}, Paare {pairs}/1000");
    assert!(closest >= 0.99 && pairs >= 990);
}

// spec: INTEG-181
#[test]
#[ignore = "Benchmark: 200.000 URLs × 768 Dimensionen genähert, Release-Profil, Mac mini"]
fn bench_approximate_200k() {
    let (_dir, file, source) = store(&generate(200_000, 768, 1_000, true));
    let analysis = load(&file, &source, SearchOptions::default());
    let rows = timed("200k Näherung", &analysis);
    let (_, pairs) = agreement(&rows, &rows);
    println!("E01 200k Näherung: Paare {pairs}/1000");
    assert!(pairs >= 990);
}

/// Exakt gegen Näherung mit mehreren Budgets. Rückgabe: die kleinste Zahl gefundener Paare über der Schwelle (von 1.000).
fn compare_ways(n: usize, d: usize, budgets: &[usize]) -> usize {
    let mut fewest = usize::MAX;
    let (_dir, file, source) = store(&generate(n, d, 1_000, true));
    let exact = load(&file, &source, options(usize::MAX, 1, 0));
    let expected = timed(&format!("{n} x {d} exakt"), &exact);
    for budget in budgets {
        let analysis = load(&file, &source, options(1, *budget, 0));
        let label = format!("{n} x {d} Budget {budget}");
        let (closest, pairs) = agreement(&expected, &timed(&label, &analysis));
        println!("E01 {label}: gleiche Partner {closest:.4}, Paare {pairs}/1000");
        fewest = fewest.min(pairs);
    }
    fewest
}

// spec: INTEG-181
#[test]
#[ignore = "Benchmark: exakt gegen Näherung bei 60.000, 100.000 und 150.000 URLs, Release-Profil, Mac mini"]
fn bench_crossover() {
    compare_ways(60_000, 256, &[65_536, 32_768, 16_384]);
    compare_ways(100_000, 256, &[65_536, 32_768, 16_384]);
    compare_ways(150_000, 256, &[65_536, 32_768]);
    compare_ways(60_000, 1_536, &[65_536, 32_768]);
    compare_ways(100_000, 1_536, &[65_536, 32_768]);
}

// spec: INTEG-181
#[test]
#[ignore = "Benchmark: Näherung bei 150.000 URLs × 256 Dimensionen, Release-Profil, Mac mini"]
fn bench_recall_150k() {
    let pairs = compare_ways(150_000, 256, &[32_768]);
    assert!(pairs >= 995, "{pairs}");
}

// spec: INTEG-181
#[test]
#[ignore = "Benchmark: Näherung bei 200.000 URLs × 768 Dimensionen, Release-Profil, Mac mini"]
fn bench_recall_200k() {
    let pairs = compare_ways(200_000, 768, &[32_768]);
    assert!(pairs >= 995, "{pairs}");
}

// spec: INTEG-181
#[test]
#[ignore = "Benchmark: Näherung bei 300.000 URLs × 256 Dimensionen, Release-Profil, Mac mini"]
fn bench_recall_300k() {
    let pairs = compare_ways(300_000, 256, &[32_768]);
    assert!(pairs >= 995, "{pairs}");
}

// spec: UI-072
#[test]
#[ignore = "Benchmark: Suche über 100.000 Vektoren × 768 Dimensionen, Release-Profil, Mac mini"]
fn bench_search_100k() {
    let vectors = generate(100_000, 768, 1_000, true);
    let (_dir, file, source) = store(&vectors);
    let inputs: Vec<_> = (1..=100_000_i64)
        .map(|id| (id, "hash".to_string()))
        .collect();
    embeddings::set_current_inputs(file.conn(), &inputs).unwrap();
    for round in 0..3 {
        let start = Instant::now();
        let hits = os_analyze::semantic::search::search(
            file.conn(),
            &source,
            &vectors[0].1,
            0.5,
            100,
            &CancelToken::new(),
        )
        .unwrap();
        let took = start.elapsed();
        println!(
            "E01 Suche 100k, Lauf {round}: {} ms, {} Treffer",
            took.as_millis(),
            hits.total
        );
        // Der erste Lauf liest die Datei von der Platte.
        assert!(round == 0 || took.as_millis() < 500);
    }
}

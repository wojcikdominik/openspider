//! Hilfen der unabhängigen Abnahmetests E01 (semantische Ähnlichkeit): Aufbau der Crawl-Datei, Zufallsvektoren mit festem Seed und
//! eine einfache Vergleichsrechnung. Nichts davon benutzt den Rechenkern des Produkts.
// acceptance: independent
#![allow(dead_code)]

#[path = "../framework_common.rs"]
mod common;

use std::path::{Path, PathBuf};

use os_analyze::semantic::{SearchOptions, SemanticAnalysis, SemanticRow};
use os_model::config::{EmbeddingPairRule, EmbeddingRule, EmbeddingRuleMode};
use os_model::{CancelToken, CrawlConfig};
use os_store::ai::embeddings::{put, EmbeddingSource, NewEmbedding};
use os_store::CrawlFile;

pub const SITE: &str = "https://site.test";

/// Rundungsspielraum beim Vergleich mit der eigenen Rechnung: Vektoren sind `f32` (INTEG-180), Exporte brauchen mindestens sechs
/// Nachkommastellen (INTEG-181).
pub const EPS: f64 = 1e-6;

pub fn source(dimensions: usize) -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: "system:page-embedding".into(),
        prompt_version: "1".into(),
        provider: "openai".into(),
        model: "text-embedding-3-small".into(),
        dimensions: dimensions as u32,
    }
}

/// Beide Teilfunktionen an, sonst Standardwerte.
pub fn config() -> CrawlConfig {
    let mut cfg = CrawlConfig::default();
    cfg.embeddings.enabled = true;
    cfg.embeddings.similarity_enabled = true;
    cfg.embeddings.low_relevance_enabled = true;
    cfg
}

pub fn include(regex: &str) -> EmbeddingRule {
    EmbeddingRule {
        mode: EmbeddingRuleMode::Include,
        regex: regex.into(),
    }
}

pub fn exclude(regex: &str) -> EmbeddingRule {
    EmbeddingRule {
        mode: EmbeddingRuleMode::Exclude,
        regex: regex.into(),
    }
}

pub fn pair(source: &str, target: &str) -> EmbeddingPairRule {
    EmbeddingPairRule {
        source_regex: source.into(),
        target_regex: target.into(),
    }
}

pub struct Site {
    pub _dir: tempfile::TempDir,
    pub path: PathBuf,
    pub file: CrawlFile,
}

impl Site {
    pub fn empty() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (path, file) = common::create(dir.path(), "e01.ospider", 180);
        Self {
            _dir: dir,
            path,
            file,
        }
    }

    /// Seiten mit Kennung 1, 2, … in der Reihenfolge der Liste und je einem Vektor des Satzes [`source`].
    pub fn new(pages: &[(String, Vec<f32>)]) -> Self {
        let site = Self::empty();
        site.file.conn().execute_batch("BEGIN").unwrap();
        for (i, (path, _)) in pages.iter().enumerate() {
            site.page(i as i64 + 1, path);
        }
        site.file.conn().execute_batch("COMMIT").unwrap();
        if let Some((_, first)) = pages.first() {
            let rows: Vec<_> = pages
                .iter()
                .enumerate()
                .map(|(i, (_, v))| (i as i64 + 1, v.as_slice()))
                .collect();
            site.vectors(&source(first.len()), &rows);
        }
        site
    }

    pub fn page(&self, id: i64, path: &str) {
        self.page_with(id, path, "Indexable");
    }

    pub fn page_with(&self, id: i64, path: &str, indexability: &str) {
        common::insert(
            &self.file,
            &[common::row(id, &format!("{SITE}{path}"))
                .text("content_class", "HTML")
                .int("status_code", 200)
                .text("indexability", indexability)],
        );
    }

    pub fn vectors(&self, source: &EmbeddingSource, rows: &[(i64, &[f32])]) {
        let rows: Vec<_> = rows
            .iter()
            .map(|(url_id, vector)| NewEmbedding {
                url_id: *url_id,
                input_hash: "hash",
                vector,
            })
            .collect();
        put(self.file.conn(), source, &rows).unwrap();
    }

    pub fn load(&self, cfg: &CrawlConfig, source: &EmbeddingSource) -> SemanticAnalysis {
        self.load_with(cfg, source, SearchOptions::default())
    }

    pub fn load_with(
        &self,
        cfg: &CrawlConfig,
        source: &EmbeddingSource,
        options: SearchOptions,
    ) -> SemanticAnalysis {
        load(&self.file, cfg, source, options)
    }

    /// Laden und Rechnen in einem Schritt.
    pub fn rows(&self, cfg: &CrawlConfig, dimensions: usize) -> Vec<Out> {
        run(&self.load(cfg, &source(dimensions)), cfg)
    }
}

pub fn load(
    file: &CrawlFile,
    cfg: &CrawlConfig,
    source: &EmbeddingSource,
    options: SearchOptions,
) -> SemanticAnalysis {
    SemanticAnalysis::load(file, cfg, source, None, options, &CancelToken::new()).unwrap()
}

/// Ergebniszeile ohne Leihgaben und ohne URL-Kennungen; Adressen ohne Host.
#[derive(Debug, Clone, PartialEq)]
pub struct Out {
    pub path: String,
    pub closest: Option<(String, f64)>,
    pub similar: Option<u32>,
    pub relevance: Option<f64>,
    pub low: bool,
}

pub fn short(address: &str) -> String {
    address.strip_prefix(SITE).unwrap().to_string()
}

impl From<SemanticRow<'_>> for Out {
    fn from(row: SemanticRow<'_>) -> Self {
        Self {
            path: short(row.address),
            closest: row.closest.map(|p| (short(p.address), p.score)),
            similar: row.similar,
            relevance: row.relevance,
            low: row.low_relevance,
        }
    }
}

pub fn run(analysis: &SemanticAnalysis, cfg: &CrawlConfig) -> Vec<Out> {
    let mut rows: Vec<Out> = analysis
        .run(&cfg.embeddings, &CancelToken::new())
        .unwrap()
        .into_iter()
        .map(Out::from)
        .collect();
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    rows
}

pub fn get<'a>(rows: &'a [Out], path: &str) -> &'a Out {
    let mut hits = rows.iter().filter(|r| r.path == path);
    let row = hits
        .next()
        .unwrap_or_else(|| panic!("keine Zeile für {path}"));
    assert!(hits.next().is_none(), "mehrere Zeilen für {path}");
    row
}

pub fn paths(rows: &[Out], filter: impl Fn(&Out) -> bool) -> Vec<&str> {
    rows.iter()
        .filter(|r| filter(r))
        .map(|r| r.path.as_str())
        .collect()
}

pub fn is_similar(row: &Out) -> bool {
    row.similar.unwrap() > 0
}

/// Detailansicht einer Seite über ihre Adresse.
pub fn partners(
    analysis: &SemanticAnalysis,
    cfg: &CrawlConfig,
    file: &CrawlFile,
    path: &str,
) -> Vec<(String, f64)> {
    let id: i64 = file
        .conn()
        .query_row(
            "SELECT id FROM urls WHERE address = ?1",
            [format!("{SITE}{path}")],
            |r| r.get(0),
        )
        .unwrap();
    analysis
        .partners(id, &cfg.embeddings, &CancelToken::new())
        .unwrap()
        .into_iter()
        .map(|p| (short(p.address), p.score))
        .collect()
}

pub fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= EPS,
        "{actual} statt {expected}"
    );
}

// ---- Vergleichsrechnung in f64 ----

pub fn unit(v: &[f32]) -> Vec<f64> {
    let norm = v
        .iter()
        .map(|x| f64::from(*x) * f64::from(*x))
        .sum::<f64>()
        .sqrt();
    v.iter().map(|x| f64::from(*x) / norm).collect()
}

pub fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Kosinus jeder Seite zum Mittelwert der normalisierten Vektoren (INTEG-182).
pub fn expected_relevance(units: &[Vec<f64>]) -> Vec<f64> {
    let mut mean = vec![0.0; units[0].len()];
    for u in units {
        for (m, x) in mean.iter_mut().zip(u) {
            *m += x / units.len() as f64;
        }
    }
    let norm = dot(&mean, &mean).sqrt();
    units.iter().map(|u| dot(u, &mean) / norm).collect()
}

/// Paarweise Rechnung nach INTEG-181 und INTEG-182 für Seiten, deren Vektoren alle zur Vergleichsmenge gehören. Bricht ab, wenn ein
/// Wert so nah an einer Entscheidung liegt, dass die `f32`-Rundung sie kippen könnte: Solche Fälle prüfen eigene Tests.
pub fn expected(
    pages: &[(String, Vec<f32>)],
    cfg: &CrawlConfig,
    allows: impl Fn(&str, &str) -> bool,
) -> Vec<Out> {
    let units: Vec<_> = pages.iter().map(|(_, v)| unit(v)).collect();
    let relevance = expected_relevance(&units);
    let clear = |value: f64, limit: f64| {
        assert!((value - limit).abs() > EPS, "Testdaten zu knapp: {value}");
    };
    let mut rows: Vec<Out> = pages
        .iter()
        .enumerate()
        .map(|(i, (path, _))| {
            let mut scores: Vec<(f64, &str)> = pages
                .iter()
                .enumerate()
                .filter(|(j, (target, _))| *j != i && allows(path, target))
                .map(|(j, (target, _))| (dot(&units[i], &units[j]), target.as_str()))
                .collect();
            scores.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
            if let [first, second, ..] = scores[..] {
                clear(first.0, second.0);
            }
            for (score, _) in &scores {
                clear(*score, cfg.embeddings.similarity_threshold);
            }
            clear(relevance[i], cfg.embeddings.low_relevance_threshold);
            let similar = scores
                .iter()
                .filter(|s| s.0 >= cfg.embeddings.similarity_threshold)
                .count();
            Out {
                path: path.clone(),
                closest: scores.first().map(|(s, t)| ((*t).to_string(), *s)),
                similar: Some(similar as u32),
                relevance: Some(relevance[i]),
                low: relevance[i] < cfg.embeddings.low_relevance_threshold,
            }
        })
        .collect();
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    rows
}

pub fn assert_rows(actual: &[Out], expected: &[Out]) {
    assert_eq!(actual.len(), expected.len(), "Zahl der Zeilen");
    for (a, e) in actual.iter().zip(expected) {
        assert_eq!(a.path, e.path);
        assert_eq!(a.similar, e.similar, "Anzahl bei {}", a.path);
        assert_eq!(a.low, e.low, "Low Relevance bei {}", a.path);
        assert_eq!(
            a.closest.as_ref().map(|c| &c.0),
            e.closest.as_ref().map(|c| &c.0),
            "nächster Partner von {}",
            a.path
        );
        if let (Some(a), Some(e)) = (&a.closest, &e.closest) {
            close(a.1, e.1);
        }
        assert_eq!(a.relevance.is_some(), e.relevance.is_some());
        if let (Some(a), Some(e)) = (a.relevance, e.relevance) {
            close(a, e);
        }
    }
}

// ---- Zufall mit festem Seed (splitmix64, Box-Muller) ----

pub struct Random(pub u64);

impl Random {
    pub fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.bits() % n as u64) as usize
    }

    /// Gleichverteilt in (0, 1].
    pub fn uniform(&mut self) -> f64 {
        ((self.bits() >> 11) + 1) as f64 / (1_u64 << 53) as f64
    }

    pub fn normal(&mut self) -> f64 {
        let radius = (-2.0 * self.uniform().ln()).sqrt();
        radius * (std::f64::consts::TAU * self.uniform()).cos()
    }

    pub fn direction(&mut self, dimensions: usize) -> Vec<f64> {
        let v: Vec<f64> = (0..dimensions).map(|_| self.normal()).collect();
        let norm = dot(&v, &v).sqrt();
        v.into_iter().map(|x| x / norm).collect()
    }

    /// Einheitsvektor mit genau dem Kosinus `cosine` zu `to`.
    pub fn at_cosine(&mut self, to: &[f64], cosine: f64) -> Vec<f64> {
        let mut side = self.direction(to.len());
        // Zweimal, damit der Rest entlang `to` verschwindet.
        for _ in 0..2 {
            let along = dot(&side, to);
            for (s, t) in side.iter_mut().zip(to) {
                *s -= along * t;
            }
        }
        let norm = dot(&side, &side).sqrt();
        let sine = (1.0 - cosine * cosine).sqrt();
        to.iter()
            .zip(&side)
            .map(|(t, s)| cosine * t + sine * s / norm)
            .collect()
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

pub fn f32s(v: &[f64]) -> Vec<f32> {
    v.iter().map(|x| *x as f32).collect()
}

pub fn scaled(v: &[f64], factor: f64) -> Vec<f32> {
    v.iter().map(|x| (x * factor) as f32).collect()
}

pub fn pages(list: &[(&str, &[f32])]) -> Vec<(String, Vec<f32>)> {
    list.iter()
        .map(|(p, v)| ((*p).to_string(), v.to_vec()))
        .collect()
}

/// Zehn Seiten wie `fixtures/integ/embed/site/`: drei Laufschuh-Seiten mit den Werten 0,97 / 0,965 / 0,96, sechs thematisch
/// passende Seiten und eine über Steuerrecht.
pub fn ten_pages() -> Vec<(String, Vec<f32>)> {
    const DIM: usize = 12;
    let axis = |i: usize| -> Vec<f64> { (0..DIM).map(|j| f64::from(u8::from(i == j))).collect() };
    let mix = |parts: &[(f64, Vec<f64>)]| -> Vec<f64> {
        (0..DIM)
            .map(|j| parts.iter().map(|(f, v)| f * v[j]).sum())
            .collect()
    };
    let topic = |own: usize| mix(&[(0.8, axis(0)), (0.6, axis(own))]);
    // A·B = 0,97, A·C = 0,965, B·C = 0,96 über die Zerlegung im Raum aus `shoe` und zwei freien Achsen.
    let shoe = topic(1);
    let (ab, ac, bc) = (0.97_f64, 0.965_f64, 0.96_f64);
    let b2 = (1.0 - ab * ab).sqrt();
    let c2 = (bc - ab * ac) / b2;
    let c3 = (1.0 - ac * ac - c2 * c2).sqrt();
    let mut list = vec![
        ("/laufschuhe-a".to_string(), f32s(&shoe)),
        (
            "/laufschuhe-b".to_string(),
            f32s(&mix(&[(ab, shoe.clone()), (b2, axis(8))])),
        ),
        (
            "/laufschuhe-c".to_string(),
            f32s(&mix(&[(ac, shoe), (c2, axis(8)), (c3, axis(9))])),
        ),
        (
            "/steuerrecht".to_string(),
            f32s(&mix(&[(0.1, axis(0)), ((1.0_f64 - 0.01).sqrt(), axis(11))])),
        ),
    ];
    // Kleine, verschiedene Anteile der Laufschuh-Achse halten die Werte auseinander.
    for i in 0..6 {
        let v = mix(&[
            (1.0, topic(2 + i)),
            (0.02 * (i + 1) as f64, axis(1)),
            (0.01 * (i * i) as f64, axis(10)),
        ]);
        list.push((format!("/thema-{i}"), f32s(&v)));
    }
    list
}

/// Vektoren in Gruppen plus eingebettete Paare mit Kosinus ab 0,95, die sonst nirgends vorkommen.
pub struct Clustered {
    pub pages: Vec<(String, Vec<f32>)>,
    /// Pfade der eingebetteten Paare.
    pub pairs: Vec<(String, String)>,
}

pub fn clustered(count: usize, dimensions: usize, pair_count: usize, seed: u64) -> Clustered {
    let mut random = Random(seed);
    let centers: Vec<_> = (0..(count / 60).max(4))
        .map(|_| random.direction(dimensions))
        .collect();
    let mut vectors = Vec::with_capacity(count);
    for i in 0..pair_count {
        let first = random.direction(dimensions);
        let cosine = 0.951 + 0.048 * i as f64 / pair_count as f64;
        let second = random.at_cosine(&first, cosine);
        vectors.push(f32s(&first));
        vectors.push(scaled(&second, 0.5 + 2.0 * random.uniform()));
    }
    while vectors.len() < count {
        let center = random.below(centers.len());
        let cosine = 0.6 + 0.3 * random.uniform();
        let v = random.at_cosine(&centers[center], cosine);
        vectors.push(f32s(&v));
    }
    // Adressen ohne Zusammenhang mit Gruppe und Paar.
    let mut numbers: Vec<usize> = (0..count).collect();
    random.shuffle(&mut numbers);
    let name = |i: usize| format!("/s/{:07}", numbers[i]);
    let pairs = (0..pair_count)
        .map(|i| (name(2 * i), name(2 * i + 1)))
        .collect();
    let pages = vectors
        .into_iter()
        .enumerate()
        .map(|(i, v)| (name(i), v))
        .collect();
    Clustered { pages, pairs }
}

pub fn reopen(path: &Path) -> CrawlFile {
    CrawlFile::open(path, os_store::OpenMode::ReadOnly).unwrap()
}

//! Unabhängige Abnahme E02, Rechenkern des Cluster-Diagramms: Wiederholbarkeit unabhängig von Threads und Reihenfolge der Datei,
//! Stichprobe, Grundlage der Verfahren, Ausreißer, viele gleiche Vektoren, Abbruch.
//!
//! Soll nur aus `docs/spec/04-custom-integrations.md` INTEG-186 (mit Nachtrag 22.12.2026) und INTEG-189. Vektoren und Seiten entstehen
//! hier aus festem Seed.
// acceptance: independent
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::collections::{BTreeMap, BTreeSet};

use os_analyze::semantic::cluster::{
    density_clusters, ClusterMap, ClusterOptions, Clustering, Notice, Preset, Projection,
    ProjectionParams, Sample, NOISE,
};
use os_model::{CancelToken, CrawlConfig};
use os_store::ai::embeddings::{self, EmbeddingSource, NewEmbedding};
use os_store::CrawlFile;

const D: usize = 24;

fn source() -> EmbeddingSource {
    EmbeddingSource {
        prompt_id: os_model::config::PAGE_EMBEDDING_PROMPT.into(),
        prompt_version: os_model::config::PAGE_EMBEDDING_VERSION.into(),
        provider: "openai".into(),
        model: "m".into(),
        dimensions: D as u32,
    }
}

/// Kleiner fester Zufallsgenerator (xorshift).
struct Random(u64);
impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 2_000_001) as f32 / 1_000_000.0 - 1.0
    }
}

/// `n` Seiten in vier Themen mit etwas Streuung.
fn topics(n: usize) -> Vec<(String, Vec<f32>)> {
    let mut r = Random(4_711);
    (0..n)
        .map(|i| {
            let mut v: Vec<f32> = (0..D).map(|_| r.next() * 0.12).collect();
            v[i % 4] += 1.0;
            (format!("http://c.test/thema-{}/{i:05}", i % 4), v)
        })
        .collect()
}

/// Crawl-Datei mit diesen Seiten; `reverse` vergibt die Kennungen in umgekehrter Reihenfolge.
fn file(
    pages: &[(String, Vec<f32>)],
    reverse: bool,
) -> (tempfile::TempDir, CrawlFile, CrawlConfig) {
    let dir = tempfile::tempdir().unwrap();
    let mut config = CrawlConfig::default();
    config.embeddings.enabled = true;
    let created = os_model::Timestamp::from_db("2026-12-23T09:00:00.000Z").unwrap();
    let init = os_store::CrawlInit {
        crawl_id: os_model::IdSource::new_crawl_id(&os_model::SeededIds::new(23), created),
        mode: os_model::CrawlMode::Spider,
        start_url: Some("http://c.test/".into()),
        list_source: None,
        project: "Abnahme E02".into(),
        name: "Cluster".into(),
        config: config.clone(),
        created_at: created,
    };
    let f = CrawlFile::create(
        &dir.path().join("c.ospider"),
        &init,
        os_store::StorageProfile::Balanced,
    )
    .unwrap();
    let order: Vec<&(String, Vec<f32>)> = if reverse {
        pages.iter().rev().collect()
    } else {
        pages.iter().collect()
    };
    let conn = f.conn();
    conn.execute_batch("BEGIN").unwrap();
    let mut inputs = Vec::new();
    let hashes: Vec<String> = order.iter().map(|p| format!("hash {}", p.0)).collect();
    for (i, (address, _)) in order.iter().enumerate() {
        let id = i as i64 + 1;
        conn.execute(
            "INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length, \
             status_code, content_class, in_tables, indexability) \
             VALUES (?1, ?2, ?2, 'http://c.test', 1, 'done', 'link', 1, length(?2), 200, 'HTML', 1, 'Indexable')",
            (id, address),
        )
        .unwrap();
        inputs.push((id, hashes[i].clone()));
    }
    let rows: Vec<NewEmbedding<'_>> = order
        .iter()
        .enumerate()
        .map(|(i, p)| NewEmbedding {
            url_id: i as i64 + 1,
            input_hash: &hashes[i],
            vector: &p.1,
        })
        .collect();
    embeddings::put(conn, &source(), &rows).unwrap();
    embeddings::set_inputs_of(conn, &source().prompt_id, &inputs).unwrap();
    conn.execute_batch("COMMIT").unwrap();
    (dir, f, config)
}

fn sample(f: &CrawlFile, cfg: &CrawlConfig, o: &ClusterOptions) -> Sample {
    Sample::load(f, cfg, &source(), o, &CancelToken::new()).unwrap()
}

fn draw(f: &CrawlFile, cfg: &CrawlConfig, o: &ClusterOptions, threads: usize) -> ClusterMap {
    sample(f, cfg, o)
        .map_with(threads, &CancelToken::new())
        .unwrap()
}

/// Gruppen als Mengen von Adressen, unabhängig von ihrer Nummer.
fn groups(m: &ClusterMap) -> BTreeSet<BTreeSet<String>> {
    let mut out: BTreeMap<i32, BTreeSet<String>> = BTreeMap::new();
    for p in &m.points {
        out.entry(p.cluster).or_default().insert(p.address.clone());
    }
    out.into_values().collect()
}

fn assert_counts(m: &ClusterMap) {
    let mut counted: BTreeMap<i32, usize> = BTreeMap::new();
    m.points
        .iter()
        .for_each(|p| *counted.entry(p.cluster).or_default() += 1);
    assert_eq!(
        m.clusters.iter().copied().collect::<BTreeMap<_, _>>(),
        counted
    );
    let csv = m.csv();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[1], "Address,x,y,Cluster");
    assert_eq!(lines.len(), 2 + m.points.len());
    for (line, p) in lines[2..].iter().zip(&m.points) {
        let end = format!(",{}", p.cluster);
        assert!(
            line.starts_with(&p.address) && line.ends_with(&end),
            "{line}"
        );
    }
    assert!(m.points.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
}

fn all_methods() -> Vec<ClusterOptions> {
    let mut out = Vec::new();
    for projection in [Projection::Umap, Projection::Tsne] {
        for clustering in [Clustering::Kmeans, Clustering::Hdbscan] {
            out.push(ClusterOptions {
                projection,
                clustering,
                seed: 42,
                ..ClusterOptions::default()
            });
        }
    }
    out
}

// spec: INTEG-186
// spec: INTEG-189
// Gleiche Eingabe und gleicher Seed ergeben byte-gleiche CSV: mit 1, 2, 3 und 8 Threads und auch, wenn die Datei die Seiten in
// umgekehrter Reihenfolge gespeichert hat. Ein anderer Seed ergibt andere Koordinaten.
#[test]
fn the_file_depends_only_on_input_and_seed() {
    let pages = topics(300);
    let (_a, f, cfg) = file(&pages, false);
    let (_b, g, _) = file(&pages, true);
    for o in all_methods() {
        let first = draw(&f, &cfg, &o, 1);
        assert_counts(&first);
        let csv = first.csv();
        for threads in [2, 3, 8] {
            assert_eq!(
                draw(&f, &cfg, &o, threads).csv(),
                csv,
                "{o:?} mit {threads} Threads"
            );
        }
        assert_eq!(
            draw(&g, &cfg, &o, 4).csv(),
            csv,
            "{o:?}, andere Reihenfolge in der Datei"
        );
        assert_eq!(
            sample(&f, &cfg, &o).map(&CancelToken::new()).unwrap().csv(),
            csv
        );
        let other = draw(
            &f,
            &cfg,
            &ClusterOptions {
                seed: 43,
                ..o.clone()
            },
            2,
        );
        assert_ne!(
            other.csv().lines().skip(1).collect::<Vec<_>>(),
            csv.lines().skip(1).collect::<Vec<_>>(),
            "{o:?}: Seed ohne Wirkung"
        );
    }
}

// spec: INTEG-186
// Mehr Seiten als die Stichprobe: genau so viele Zeilen, zufällig, aber je Seed gleich; der Hinweis nennt beide Zahlen. Bei genau so
// vielen Seiten kein Hinweis.
#[test]
fn the_sample_has_exactly_its_size() {
    let pages = topics(400);
    let (_a, f, cfg) = file(&pages, false);
    let of = |seed: u64, size: usize| {
        let m = draw(
            &f,
            &cfg,
            &ClusterOptions {
                sample_size: size,
                seed,
                ..ClusterOptions::default()
            },
            2,
        );
        assert_counts(&m);
        let set: BTreeSet<String> = m.points.iter().map(|p| p.address.clone()).collect();
        assert_eq!((m.points.len(), set.len()), (size.min(400), size.min(400)));
        (set, m)
    };
    let (one, m) = of(1, 150);
    assert!(
        m.notices.contains(&Notice::Sampled {
            shown: 150,
            total: 400
        }),
        "{:?}",
        m.notices
    );
    assert_eq!(of(1, 150).1.csv(), m.csv());
    let (two, _) = of(2, 150);
    assert_ne!(one, two, "der Seed steuert die Ziehung");
    // Zufällig, nicht die ersten 150: Aus jeder Hälfte der Liste ist etwas dabei.
    let late = one
        .iter()
        .filter(|a| a.rsplit('/').next().unwrap() >= "00200")
        .count();
    assert!((40..=110).contains(&late), "{late}");
    let (_, m) = of(1, 400);
    assert!(
        !m.notices
            .iter()
            .any(|n| matches!(n, Notice::Sampled { .. })),
        "{:?}",
        m.notices
    );
}

// spec: INTEG-186
// spec: INTEG-189
// k-means rechnet auf den Vektoren: gleiche Gruppen bei UMAP und t-SNE, Lokal und Global, nur `x`/`y` ändern sich. Die vier Themen werden
// getrennt.
#[test]
fn kmeans_does_not_depend_on_the_projection() {
    let (_a, f, cfg) = file(&topics(300), false);
    let base = ClusterOptions {
        k: Some(4),
        seed: 7,
        ..ClusterOptions::default()
    };
    let first = draw(&f, &cfg, &base, 2);
    assert_eq!(first.clusters.len(), 4);
    assert!(groups(&first).iter().all(|g| g
        .iter()
        .map(|a| a.split('/').nth(3).unwrap())
        .collect::<BTreeSet<_>>()
        .len()
        == 1));
    let mut seen = vec![first.points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>()];
    for (projection, preset) in [
        (Projection::Umap, Preset::Local),
        (Projection::Umap, Preset::Global),
        (Projection::Tsne, Preset::Balanced),
        (Projection::Tsne, Preset::Local),
    ] {
        let m = draw(
            &f,
            &cfg,
            &ClusterOptions {
                projection,
                preset,
                ..base.clone()
            },
            2,
        );
        let ids = |m: &ClusterMap| {
            m.points
                .iter()
                .map(|p| (p.address.clone(), p.cluster))
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&m), ids(&first), "{projection:?} {preset:?}");
        let xy: Vec<_> = m.points.iter().map(|p| (p.x, p.y)).collect();
        assert!(
            !seen.contains(&xy),
            "{projection:?} {preset:?}: gleiche Koordinaten"
        );
        seen.push(xy);
    }
}

// spec: INTEG-186
// HDBSCAN rechnet auf der Projektion: Die Zuordnung ergibt sich aus den exportierten `x`/`y`. Rauschpunkte haben −1. Zwei getrennte
// Gruppen in der Ebene ergeben zwei Cluster, ein einzelner Punkt dazwischen ist Ausreißer.
#[test]
fn hdbscan_can_be_repeated_from_the_exported_file() {
    let (_a, f, cfg) = file(&topics(500), false);
    for projection in [Projection::Umap, Projection::Tsne] {
        let o = ClusterOptions {
            projection,
            clustering: Clustering::Hdbscan,
            min_cluster_size: 10,
            ..ClusterOptions::default()
        };
        let m = draw(&f, &cfg, &o, 3);
        assert_counts(&m);
        let csv = m.csv();
        let mut xy = Vec::new();
        let mut labels = Vec::new();
        for line in csv.lines().skip(2) {
            let cells: Vec<&str> = line.rsplitn(4, ',').collect();
            xy.push([cells[2].parse().unwrap(), cells[1].parse().unwrap()]);
            labels.push(cells[0].parse::<i32>().unwrap());
        }
        assert_eq!(
            density_clusters(&xy, 10, &CancelToken::new()).unwrap(),
            labels,
            "{projection:?}"
        );
        assert!(
            m.clusters
                .iter()
                .filter(|c| c.0 != NOISE)
                .all(|c| c.1 >= 10),
            "{:?}",
            m.clusters
        );
    }
    let mut plane: Vec<[f64; 2]> = Vec::new();
    for i in 0..60 {
        let t = f64::from(i) * 0.7;
        let r = 0.05 * f64::from(i % 10);
        let shift = if i < 30 { 0.0 } else { 20.0 };
        plane.push([shift + r * t.cos(), r * t.sin()]);
    }
    plane.push([10.0, 200.0]);
    let labels = density_clusters(&plane, 10, &CancelToken::new()).unwrap();
    assert_eq!(labels[60], NOISE);
    assert_eq!(
        labels[..60]
            .iter()
            .filter(|l| **l != NOISE)
            .collect::<BTreeSet<_>>()
            .len(),
        2
    );
    assert_ne!(labels[0], labels[30]);
}

// spec: INTEG-186
// Leere Menge, 1, 2, 3 Seiten und viele gleiche Vektoren: kein Absturz, keine unendlichen Koordinaten, k höchstens so groß wie die Zahl
// verschiedener Vektoren mit Hinweis.
#[test]
fn small_and_degenerate_inputs_work() {
    let same = |n: usize, kinds: usize| -> Vec<(String, Vec<f32>)> {
        (0..n)
            .map(|i| {
                let mut v = vec![0.0; D];
                v[i % kinds] = 1.0;
                (format!("http://c.test/{i:05}"), v)
            })
            .collect()
    };
    for (pages, distinct) in [
        (vec![], 0),
        (same(1, 1), 1),
        (same(2, 1), 1),
        (same(2, 2), 2),
        (same(3, 3), 3),
        (same(200, 1), 1),
        (same(200, 3), 3),
    ] {
        let (_a, f, cfg) = file(&pages, false);
        for mut o in all_methods() {
            o.k = Some(8);
            o.min_cluster_size = 2;
            let m = draw(&f, &cfg, &o, 2);
            assert_eq!(m.points.len(), pages.len());
            assert_counts(&m);
            assert_eq!(draw(&f, &cfg, &o, 5).csv(), m.csv());
            if o.clustering == Clustering::Kmeans && distinct > 0 {
                assert_eq!(m.clusters.len(), distinct, "{} Seiten, {o:?}", pages.len());
                assert!(
                    m.notices.contains(&Notice::ClustersLimited {
                        from: 8,
                        to: distinct
                    }),
                    "{:?}",
                    m.notices
                );
            }
        }
    }
}

// spec: INTEG-189
// Voreinstellungen übergeben die Werte der Spec; „Benutzerdefiniert“ die freien; perplexity wird auf ⌊(n−1)/3⌋ begrenzt.
#[test]
fn presets_and_limits_follow_the_table() {
    let (_a, f, cfg) = file(&topics(100), false);
    for (preset, n, d, p) in [
        (Preset::Local, 5, 0.0, 5.0),
        (Preset::Balanced, 15, 0.1, 30.0),
        (Preset::Global, 50, 0.5, 50.0),
    ] {
        for projection in [Projection::Umap, Projection::Tsne] {
            let m = draw(
                &f,
                &cfg,
                &ClusterOptions {
                    projection,
                    preset,
                    ..ClusterOptions::default()
                },
                2,
            );
            assert_eq!(
                m.params,
                ProjectionParams {
                    n_neighbors: n,
                    min_dist: d,
                    perplexity: p
                }
            );
            assert!(m.notices.is_empty(), "{:?}", m.notices);
        }
    }
    let custom = ProjectionParams {
        n_neighbors: 7,
        min_dist: 0.33,
        perplexity: 100.0,
    };
    let o = ClusterOptions {
        preset: Preset::Custom,
        custom,
        projection: Projection::Tsne,
        ..ClusterOptions::default()
    };
    let m = draw(&f, &cfg, &o, 2);
    assert_eq!(
        m.params.perplexity, 33.0,
        "100 Punkte, perplexity 100 → ⌊99/3⌋"
    );
    assert!(
        m.settings_line().contains("Custom") && m.settings_line().contains("33"),
        "{}",
        m.settings_line()
    );
}

// spec: INTEG-186
// Abbruch vor und während der Rechnung: Fehler statt halbem Ergebnis.
#[test]
fn a_cancelled_token_ends_the_work() {
    let (_a, f, cfg) = file(&topics(2_000), false);
    let o = ClusterOptions::default();
    let done = CancelToken::new();
    done.cancel();
    assert!(Sample::load(&f, &cfg, &source(), &o, &done).is_err());
    let s = sample(&f, &cfg, &o);
    assert!(s.map_with(2, &done).is_err());
    let token = CancelToken::new();
    let other = token.clone();
    let result = std::thread::scope(|scope| {
        let work = scope.spawn(|| s.map_with(2, &token));
        while other.progress() <= 0.0 && !work.is_finished() {
            std::thread::yield_now();
        }
        other.cancel();
        work.join().unwrap()
    });
    assert!(result.is_err(), "trotz Abbruch fertig gerechnet");
    assert_eq!(
        s.map_with(2, &CancelToken::new()).unwrap().points.len(),
        2_000,
        "danach wieder benutzbar"
    );
}

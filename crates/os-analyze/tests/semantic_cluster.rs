//! Content-Cluster (INTEG-186, INTEG-189) auf vorgegebenen und erzeugten Vektoren: Gruppen der Fixture, gleiche Ergebnisse bei
//! gleichem Seed, Stichprobe, Segment, Voreinstellungen, Grundlage der Gruppenbildung, Abbruch und Laufzeit.
#[path = "framework_common.rs"]
mod common;

use os_analyze::semantic::cluster::{
    density_clusters, ClusterMap, ClusterOptions, Clustering, Notice, Preset, Projection,
    ProjectionParams, Sample, NOISE,
};
use os_analyze::semantic::SemanticError;
use os_model::config::{EmbeddingRule, EmbeddingRuleMode};
use os_model::{CancelToken, CrawlConfig};
use os_store::ai::embeddings::{self, EmbeddingSource, NewEmbedding};
use os_store::CrawlFile;

/// SplitMix64 mit festem Startwert.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }
    fn vector(&mut self, d: usize) -> Vec<f32> {
        (0..d).map(|_| (self.next() - self.next()) as f32).collect()
    }
}

/// `n` Seiten in `themes` gleich großen Themen, der Reihe nach verteilt.
fn themes(n: usize, d: usize, themes: usize) -> Vec<(String, Vec<f32>)> {
    let mut random = Random(0xe02);
    let centers: Vec<Vec<f32>> = (0..themes).map(|_| random.vector(d)).collect();
    (0..n)
        .map(|i| {
            let noise = random.vector(d);
            let vector = centers[i % themes]
                .iter()
                .zip(noise)
                .map(|(c, x)| c + 0.6 * x)
                .collect();
            (format!("https://embed.test/{i:06}"), vector)
        })
        .collect()
}

fn fixture() -> Vec<(String, Vec<f32>)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/integ-embed/site/vectors.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let pages = doc["pages"].as_array().unwrap().iter();
    pages
        .map(|p| {
            let vector = serde_json::from_value(p["vector"].clone()).unwrap();
            (p["address"].as_str().unwrap().to_string(), vector)
        })
        .collect()
}

struct Site {
    _dir: tempfile::TempDir,
    file: CrawlFile,
    source: EmbeddingSource,
    cfg: CrawlConfig,
}

impl Site {
    fn new(pages: &[(String, Vec<f32>)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (_, file) = common::create(dir.path(), "cluster.ospider", 0xe02);
        let source = EmbeddingSource {
            prompt_id: "satz".into(),
            prompt_version: "1".into(),
            provider: "mock".into(),
            model: "modell".into(),
            dimensions: pages[0].1.len() as u32,
        };
        file.conn().execute_batch("BEGIN").unwrap();
        for (id, (address, vector)) in (1_i64..).zip(pages) {
            let row = common::row(id, address)
                .text("content_class", "HTML")
                .int("status_code", 200);
            common::insert(&file, &[row]);
            let new = NewEmbedding {
                url_id: id,
                input_hash: "hash",
                vector,
            };
            embeddings::put(file.conn(), &source, &[new]).unwrap();
        }
        file.conn().execute_batch("COMMIT").unwrap();
        let inputs: Vec<_> = (1..=pages.len() as i64)
            .map(|id| (id, "hash".to_string()))
            .collect();
        embeddings::set_current_inputs(file.conn(), &inputs).unwrap();
        let mut cfg = CrawlConfig::default();
        cfg.embeddings.enabled = true;
        Self {
            _dir: dir,
            file,
            source,
            cfg,
        }
    }
    fn sample(&self, options: &ClusterOptions) -> Sample {
        let cancel = CancelToken::new();
        Sample::load(&self.file, &self.cfg, &self.source, options, &cancel).unwrap()
    }
    fn map(&self, options: &ClusterOptions) -> ClusterMap {
        self.sample(options).map(&CancelToken::new()).unwrap()
    }
}

fn options() -> ClusterOptions {
    ClusterOptions::default()
}

fn labels(map: &ClusterMap) -> Vec<i32> {
    map.points.iter().map(|p| p.cluster).collect()
}

fn positions(map: &ClusterMap) -> Vec<[f64; 2]> {
    map.points.iter().map(|p| [p.x, p.y]).collect()
}

/// Anteil der Punktpaare, bei denen „gleiche Gruppe“ und „gleiches Thema“ übereinstimmen.
fn agreement(map: &ClusterMap, themes: usize) -> f64 {
    let theme = |i: usize| {
        let name = map.points[i].address.rsplit('/').next().unwrap();
        name.parse::<usize>().unwrap() % themes
    };
    let (mut same, mut all) = (0, 0);
    for i in 0..map.points.len() {
        for j in 0..i {
            all += 1;
            let (a, b) = (map.points[i].cluster, map.points[j].cluster);
            same += usize::from((a == b && a != NOISE) == (theme(i) == theme(j)));
        }
    }
    f64::from(same as u32) / f64::from(all)
}

// spec: INTEG-186
// spec: UI-101
#[test]
fn running_shoes_share_a_cluster_that_tax_law_is_not_in() {
    let site = Site::new(&fixture());
    let all = [None, Some(2), Some(4), Some(8)];
    for (projection, k) in [Projection::Umap, Projection::Tsne]
        .into_iter()
        .flat_map(|p| all.map(|k| (p, k)))
    {
        for seed in 1..=20 {
            let map = site.map(&ClusterOptions {
                projection,
                k,
                seed,
                ..options()
            });
            let of = |name: &str| {
                let hit = map.points.iter().find(|p| p.address.contains(name));
                hit.unwrap().cluster
            };
            let shoes = of("laufschuhe-a");
            assert_eq!([of("laufschuhe-b"), of("laufschuhe-c")], [shoes; 2]);
            assert_ne!(of("steuerrecht"), shoes, "{projection:?} {k:?} {seed}");
            assert_eq!(map.points.len(), 10);
        }
    }
}

// spec: INTEG-186
// spec: INTEG-189
#[test]
fn the_same_seed_gives_the_same_bytes_on_any_number_of_threads() {
    let site = Site::new(&themes(700, 32, 6));
    let mut seen = Vec::new();
    for projection in [Projection::Umap, Projection::Tsne] {
        for preset in [Preset::Local, Preset::Balanced, Preset::Global] {
            for clustering in [Clustering::Kmeans, Clustering::Hdbscan] {
                let o = ClusterOptions {
                    projection,
                    preset,
                    clustering,
                    ..options()
                };
                let cancel = CancelToken::new();
                let one = site.sample(&o).map_with(1, &cancel).unwrap();
                let many = site.sample(&o).map_with(5, &cancel).unwrap();
                assert_eq!(one.csv(), many.csv(), "{o:?}");
                if clustering == Clustering::Kmeans {
                    assert!(!seen.contains(&positions(&one)), "{o:?}");
                    seen.push(positions(&one));
                }
            }
        }
    }
    let other = site.map(&ClusterOptions {
        seed: 2,
        ..options()
    });
    assert_ne!(positions(&other), positions(&site.map(&options())));
}

// spec: INTEG-186
#[test]
fn both_methods_find_well_separated_themes() {
    let site = Site::new(&themes(600, 64, 5));
    for projection in [Projection::Umap, Projection::Tsne] {
        for clustering in [Clustering::Kmeans, Clustering::Hdbscan] {
            let map = site.map(&ClusterOptions {
                projection,
                clustering,
                k: Some(5),
                ..options()
            });
            let agreement = agreement(&map, 5);
            assert!(
                agreement > 0.98,
                "{projection:?} {clustering:?}: {agreement} {:?}",
                map.clusters
            );
        }
    }
}

// spec: INTEG-186
// k-means rechnet auf den Vektoren: Projektion und Voreinstellung ändern nur die Lage.
#[test]
fn k_means_does_not_depend_on_the_projection() {
    let site = Site::new(&themes(300, 16, 4));
    let base = site.map(&options());
    for (projection, preset) in [
        (Projection::Tsne, Preset::Balanced),
        (Projection::Umap, Preset::Global),
        (Projection::Tsne, Preset::Local),
    ] {
        let map = site.map(&ClusterOptions {
            projection,
            preset,
            ..options()
        });
        assert_eq!(labels(&map), labels(&base));
        assert_ne!(positions(&map), positions(&base));
    }
}

// spec: INTEG-186
// HDBSCAN rechnet auf der Projektion: Die Zuordnung lässt sich aus den exportierten Werten nachrechnen.
#[test]
fn hdbscan_can_be_repeated_from_the_exported_coordinates() {
    let site = Site::new(&themes(400, 16, 4));
    let map = site.map(&ClusterOptions {
        clustering: Clustering::Hdbscan,
        min_cluster_size: 10,
        ..options()
    });
    let (mut exported, mut groups) = (Vec::new(), Vec::new());
    for line in map.csv().lines().skip(2) {
        let cells: Vec<&str> = line.split(',').collect();
        exported.push([cells[1].parse().unwrap(), cells[2].parse().unwrap()]);
        groups.push(cells[3].parse::<i32>().unwrap());
    }
    let cancel = CancelToken::new();
    assert_eq!(density_clusters(&exported, 10, &cancel).unwrap(), groups);
}

// spec: INTEG-186
#[test]
fn density_finds_groups_and_outliers_in_the_plane() {
    let mut random = Random(7);
    let mut points: Vec<[f64; 2]> = Vec::new();
    for center in [[0.0, 0.0], [20.0, 0.0]] {
        for _ in 0..30 {
            points.push([center[0] + random.next(), center[1] + random.next()]);
        }
    }
    points.push([10.0, 60.0]);
    // Aufeinanderliegende Punkte stören nicht.
    points.extend([points[0]; 4]);
    let cancel = CancelToken::new();
    let found = density_clusters(&points, 5, &cancel).unwrap();
    assert!(found[..30].iter().all(|c| *c == 1), "{found:?}");
    assert!(found[30..60].iter().all(|c| *c == 2), "{found:?}");
    assert_eq!(found[60], NOISE);
    assert_eq!(found[61..], [1; 4]);
    assert_eq!(
        density_clusters(&points[..3], 5, &cancel).unwrap(),
        [NOISE; 3]
    );
    assert_eq!(
        density_clusters(&[[1.0, 1.0]; 9], 5, &cancel)
            .unwrap()
            .len(),
        9
    );
}

// spec: INTEG-186
#[test]
fn a_larger_site_is_sampled_by_seed() {
    let site = Site::new(&themes(350, 8, 3));
    let draw = |seed| {
        site.map(&ClusterOptions {
            sample_size: 100,
            seed,
            ..options()
        })
    };
    let map = draw(1);
    assert_eq!(map.points.len(), 100);
    assert_eq!(map.csv().lines().count(), 102);
    assert!(map.notices.contains(&Notice::Sampled {
        shown: 100,
        total: 350
    }));
    let names =
        |m: &ClusterMap| -> Vec<String> { m.points.iter().map(|p| p.address.clone()).collect() };
    assert!(names(&map).is_sorted());
    assert_eq!(names(&map), names(&draw(1)));
    assert_ne!(names(&map), names(&draw(2)));
}

// spec: INTEG-186
// spec: INTEG-184
#[test]
fn segment_rules_and_outdated_vectors_limit_the_pages() {
    let mut pages = themes(40, 8, 2);
    for (i, page) in pages.iter_mut().enumerate() {
        page.0 = format!(
            "https://embed.test/{}/{i:02}",
            if i < 12 { "blog" } else { "shop" }
        );
    }
    let mut site = Site::new(&pages);
    for id in 1..=12 {
        site.file
            .conn()
            .execute(
                "INSERT INTO url_segments(url_id, segment_id) VALUES (?1, 0)",
                [id],
            )
            .unwrap();
    }
    let blog = ClusterOptions {
        segment: Some(0),
        ..options()
    };
    let map = site.map(&blog);
    assert_eq!(map.points.len(), 12);
    assert!(map.points.iter().all(|p| p.address.contains("/blog/")));
    embeddings::set_current_inputs(site.file.conn(), &[(1, "neu".into())]).unwrap();
    assert_eq!(site.map(&blog).points.len(), 11, "veralteter Vektor");
    site.cfg.embeddings.rules = vec![EmbeddingRule {
        mode: EmbeddingRuleMode::Exclude,
        regex: "/shop/".into(),
    }];
    assert_eq!(site.map(&options()).points.len(), 11);
    let nothing = ClusterOptions {
        segment: Some(9),
        ..options()
    };
    let empty = site.map(&nothing);
    assert!(empty.points.is_empty() && empty.clusters.is_empty());
}

// spec: INTEG-189
#[test]
fn presets_set_the_documented_parameters_and_small_sites_limit_them() {
    let fresh = options();
    assert_eq!(
        (fresh.projection, fresh.preset, fresh.sample_size),
        (Projection::Umap, Preset::Balanced, 5_000)
    );
    for (preset, n, d, p) in [
        (Preset::Local, 5, 0.0, 5.0),
        (Preset::Balanced, 15, 0.1, 30.0),
        (Preset::Global, 50, 0.5, 50.0),
    ] {
        let params = ClusterOptions {
            preset,
            ..options()
        }
        .params();
        assert_eq!(
            (params.n_neighbors, params.min_dist, params.perplexity),
            (n, d, p)
        );
    }
    let custom = ProjectionParams {
        n_neighbors: 7,
        min_dist: 0.25,
        perplexity: 12.0,
    };
    let own = ClusterOptions {
        preset: Preset::Custom,
        custom,
        ..options()
    };
    assert_eq!(own.params(), custom);

    let site = Site::new(&fixture());
    let map = site.map(&ClusterOptions {
        projection: Projection::Tsne,
        preset: Preset::Global,
        ..options()
    });
    assert_eq!(map.params.perplexity, 3.0);
    assert_eq!(
        map.notices,
        [Notice::PerplexityLimited {
            from: 50.0,
            to: 3.0
        }]
    );
    let first = map.csv().lines().next().unwrap().to_string();
    assert_eq!(
        first,
        "# Method=t-SNE; perplexity=3; Preset=Global; Clustering=k-means (on vectors); k=2; Seed=1"
    );
    assert_eq!(map.csv().lines().nth(1), Some("Address,x,y,Cluster"));
}

// spec: INTEG-186
#[test]
fn more_clusters_than_distinct_vectors_are_limited() {
    let mut pages = themes(9, 6, 3);
    for i in 3..9 {
        // Gleiche Richtung, andere Länge.
        pages[i].1 = pages[i % 3].1.iter().map(|x| x * i as f32).collect();
    }
    let site = Site::new(&pages);
    let map = site.map(&ClusterOptions {
        k: Some(8),
        ..options()
    });
    assert_eq!((map.k, map.clusters.len()), (Some(3), 3));
    assert!(map
        .notices
        .contains(&Notice::ClustersLimited { from: 8, to: 3 }));
    for (i, p) in map.points.iter().enumerate() {
        assert_eq!(p.cluster, map.points[i % 3].cluster);
    }
}

// spec: INTEG-186
#[test]
fn tiny_and_uniform_sites_still_have_finite_positions() {
    for pages in [
        themes(1, 4, 1),
        themes(2, 4, 1),
        themes(3, 4, 1),
        themes(4, 4, 2),
        vec![("https://embed.test/a".to_string(), vec![1.0, 0.0]); 1],
        (0..30)
            .map(|i| (format!("https://embed.test/{i}"), vec![1.0, 2.0]))
            .collect(),
    ] {
        let site = Site::new(&pages);
        for projection in [Projection::Umap, Projection::Tsne] {
            for clustering in [Clustering::Kmeans, Clustering::Hdbscan] {
                let map = site.map(&ClusterOptions {
                    projection,
                    clustering,
                    ..options()
                });
                assert_eq!(map.points.len(), pages.len());
                assert!(map
                    .points
                    .iter()
                    .all(|p| p.x.is_finite() && p.y.is_finite()));
            }
        }
    }
}

// spec: INTEG-186
#[test]
fn invalid_values_and_a_cancelled_run_end_without_a_result() {
    let site = Site::new(&themes(1_500, 16, 3));
    let cancel = CancelToken::new();
    for wrong in [
        ClusterOptions {
            sample_size: 99,
            ..options()
        },
        ClusterOptions {
            k: Some(0),
            ..options()
        },
        ClusterOptions {
            preset: Preset::Custom,
            custom: ProjectionParams {
                n_neighbors: 1,
                ..options().custom
            },
            ..options()
        },
    ] {
        let error = Sample::load(&site.file, &site.cfg, &site.source, &wrong, &cancel).unwrap_err();
        assert!(matches!(error, SemanticError::InvalidThreshold { .. }));
    }
    for projection in [Projection::Umap, Projection::Tsne] {
        let sample = site.sample(&ClusterOptions {
            projection,
            ..options()
        });
        let cancel = CancelToken::new();
        let stop = cancel.clone();
        // Mitten in der Projektion, sobald sie Fortschritt meldet.
        let watcher = std::thread::spawn(move || {
            while stop.progress() < 0.32 {
                std::thread::yield_now();
            }
            stop.cancel();
        });
        let result = sample.map(&cancel);
        watcher.join().unwrap();
        assert!(matches!(result, Err(SemanticError::Cancelled(_))));
    }
}

fn measure(n: usize, d: usize, projection: Projection, clustering: Clustering) -> f64 {
    let site = Site::new(&themes(n, d, 40));
    let o = ClusterOptions {
        sample_size: 50_000,
        projection,
        clustering,
        ..options()
    };
    let start = std::time::Instant::now();
    let sample = site.sample(&o);
    let loaded = start.elapsed().as_secs_f64();
    let map = sample.map(&CancelToken::new()).unwrap();
    let took = start.elapsed().as_secs_f64();
    println!(
        "E02 {n} x {d} {projection:?} {clustering:?}: {took:.1} s (Laden {loaded:.1} s), {} Gruppen",
        map.clusters.len()
    );
    took
}

mod zeitbudget {
    use super::*;

    // spec: INTEG-186
    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "Benchmark: 10.000 Punkte in höchstens 30 s, Release-Profil"
    )]
    fn ten_thousand_pages_take_at_most_thirty_seconds() {
        for projection in [Projection::Umap, Projection::Tsne] {
            for clustering in [Clustering::Kmeans, Clustering::Hdbscan] {
                assert!(measure(10_000, 1_536, projection, clustering) <= 30.0);
            }
        }
    }
}

// spec: INTEG-186
#[test]
#[ignore = "Benchmark: 5.000 und 50.000 Seiten, Release-Profil, Mac mini"]
fn bench_cluster_sizes() {
    for n in [5_000, 50_000] {
        for projection in [Projection::Umap, Projection::Tsne] {
            for clustering in [Clustering::Kmeans, Clustering::Hdbscan] {
                measure(n, 1_536, projection, clustering);
            }
        }
    }
}

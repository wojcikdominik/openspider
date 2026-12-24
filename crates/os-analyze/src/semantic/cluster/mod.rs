//! Content-Cluster (INTEG-186, INTEG-189, UI-101): Projektion der Vektoren in die Ebene (UMAP oder t-SNE) und Gruppen (k-means auf
//! den Vektoren oder HDBSCAN auf der Projektion).
//!
//! Zwei Schritte, damit die Rechnung keine Datenbankverbindung hält: [`Sample::load`] zieht die Stichprobe aus der Crawl-Datei,
//! [`Sample::map`] rechnet ohne sie. Beide brechen über das `CancelToken` ab und melden ihren Fortschritt.
//!
//! Gleiche Datei, gleiche [`ClusterOptions`]: gleiche Koordinaten und gleiche Gruppen, unabhängig von der Threadzahl. Gerundet wird
//! vor der Gruppenbildung ([`DECIMALS`]); deshalb lässt sich die HDBSCAN-Zuordnung aus den exportierten Werten nachrechnen.
mod hdbscan;
mod kmeans;
mod layout;
mod rng;
mod tsne;
mod umap;

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use os_model::{CancelToken, CrawlConfig};
use os_store::ai::embeddings::{self, EmbeddingSource};
use os_store::ai::prompt_results;
use os_store::CrawlFile;
use serde::{Deserialize, Serialize};

use super::rules::CompiledRules;
use super::vectors::normalize;
use super::SemanticError;
use layout::Units;
use rng::Rng;

/// Erlaubte Stichprobe und ihr Standard.
pub const SAMPLE: (usize, usize) = (100, 50_000);
pub const DEFAULT_SAMPLE: usize = 5_000;
/// Erlaubte Zahl der Gruppen bei k-means.
pub const CLUSTERS: (usize, usize) = (1, 100);
/// Erlaubte Mindestgröße einer Gruppe bei HDBSCAN und ihr Standard.
pub const CLUSTER_SIZE: (usize, usize) = (2, 1_000);
pub const DEFAULT_CLUSTER_SIZE: usize = 15;
/// Erlaubte freie Parameter der Voreinstellung „Benutzerdefiniert“ (INTEG-189).
pub const NEIGHBORS: (usize, usize) = (2, 200);
pub const MIN_DIST: (f64, f64) = (0.0, 0.99);
pub const PERPLEXITY: (f64, f64) = (2.0, 100.0);
/// Nachkommastellen der Koordinaten.
pub const DECIMALS: u32 = 6;
/// Gruppe der Ausreißer.
pub const NOISE: i32 = -1;

/// Verfahren der Projektion.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Projection {
    #[default]
    Umap,
    Tsne,
}

/// Voreinstellung (INTEG-189).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    Local,
    #[default]
    Balanced,
    Global,
    /// Freie Parameter.
    Custom,
}

/// Parameter der Projektion.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectionParams {
    pub n_neighbors: usize,
    pub min_dist: f64,
    pub perplexity: f64,
}

impl Preset {
    /// Werte der Voreinstellung; `None` bei „Benutzerdefiniert“.
    pub fn params(self) -> Option<ProjectionParams> {
        let (n_neighbors, min_dist, perplexity) = match self {
            Self::Local => (5, 0.0, 5.0),
            Self::Balanced => (15, 0.1, 30.0),
            Self::Global => (50, 0.5, 50.0),
            Self::Custom => return None,
        };
        Some(ProjectionParams {
            n_neighbors,
            min_dist,
            perplexity,
        })
    }
}

/// Verfahren der Gruppenbildung.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Clustering {
    /// Auf den Vektoren in voller Dimension.
    #[default]
    Kmeans,
    /// Auf der Projektion.
    Hdbscan,
}

/// Einstellungen des Diagramms; die Standardwerte gelten für eine frische Installation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClusterOptions {
    pub sample_size: usize,
    pub projection: Projection,
    pub preset: Preset,
    /// Gilt nur mit [`Preset::Custom`].
    pub custom: ProjectionParams,
    pub clustering: Clustering,
    /// Zahl der Gruppen bei k-means; `None` = nach der Zahl der Seiten ([`automatic_k`]).
    pub k: Option<usize>,
    /// Mindestgröße einer Gruppe bei HDBSCAN.
    pub min_cluster_size: usize,
    pub seed: u64,
    /// Nur dieses Segment (Nummer in `segments.list`).
    pub segment: Option<usize>,
}

impl Default for ClusterOptions {
    fn default() -> Self {
        Self {
            sample_size: DEFAULT_SAMPLE,
            projection: Projection::default(),
            preset: Preset::default(),
            custom: ProjectionParams {
                n_neighbors: 15,
                min_dist: 0.1,
                perplexity: 30.0,
            },
            clustering: Clustering::default(),
            k: None,
            min_cluster_size: DEFAULT_CLUSTER_SIZE,
            seed: 1,
            segment: None,
        }
    }
}

impl ClusterOptions {
    /// Die an das Verfahren übergebenen Werte.
    pub fn params(&self) -> ProjectionParams {
        self.preset.params().unwrap_or(self.custom)
    }

    /// Prüft die Grenzen; der Fehler nennt das Feld.
    pub fn validate(&self) -> Result<(), SemanticError> {
        let p = self.params();
        let whole = |(min, max): (usize, usize)| (min as f64, max as f64);
        let mut fields = vec![
            ("sampleSize", self.sample_size as f64, whole(SAMPLE)),
            ("nNeighbors", p.n_neighbors as f64, whole(NEIGHBORS)),
            ("minDist", p.min_dist, MIN_DIST),
            ("perplexity", p.perplexity, PERPLEXITY),
            (
                "minClusterSize",
                self.min_cluster_size as f64,
                whole(CLUSTER_SIZE),
            ),
        ];
        fields.extend(self.k.map(|k| ("k", k as f64, whole(CLUSTERS))));
        for (key, value, (min, max)) in fields {
            if !(min..=max).contains(&value) {
                return Err(SemanticError::InvalidThreshold {
                    key,
                    value,
                    min,
                    max,
                });
            }
        }
        Ok(())
    }
}

/// Zahl der Gruppen, wenn keine eingestellt ist: ein Viertel der Wurzel der Seitenzahl, zwischen 2 und 20.
pub fn automatic_k(pages: usize) -> usize {
    ((pages as f64).sqrt() / 4.0).round().clamp(2.0, 20.0) as usize
}

/// Was von den Einstellungen abweicht oder an den Daten auffällt. Der Aufrufer übersetzt.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum Notice {
    /// Mehr Seiten als die Stichprobe: `shown` von `total` zufällig gezogen.
    Sampled { shown: usize, total: usize },
    /// `perplexity` war nicht kleiner als die Zahl der Punkte.
    PerplexityLimited { from: f64, to: f64 },
    /// `n_neighbors` war nicht kleiner als die Zahl der Punkte.
    NeighborsLimited { from: usize, to: usize },
    /// `k` war größer als die Zahl der verschiedenen Vektoren.
    ClustersLimited { from: usize, to: usize },
    /// HDBSCAN fand keine Gruppe.
    NoClusters,
}

/// Teilt den Fortschritt auf Abschnitte auf.
pub(super) struct Progress<'a> {
    token: &'a CancelToken,
    range: (f64, f64),
}

struct Steps<'a> {
    progress: &'a Progress<'a>,
    total: u64,
    done: AtomicU64,
}

impl Progress<'_> {
    fn steps(&self, total: usize) -> Steps<'_> {
        Steps {
            progress: self,
            total: total.max(1) as u64,
            done: AtomicU64::new(0),
        }
    }
}

impl Steps<'_> {
    fn done(&self) {
        let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        // Höchstens 256 Meldungen je Abschnitt; jede sperrt das Token kurz.
        if self.total <= 256 || done.is_multiple_of(self.total / 256) {
            let (from, to) = self.progress.range;
            let part = done as f64 / self.total as f64;
            self.progress
                .token
                .set_progress((from + (to - from) * part.min(1.0)) as f32);
        }
    }
}

/// Seiten der Stichprobe mit ihren Vektoren, aufsteigend nach Adresse.
#[derive(Debug)]
pub struct Sample {
    urls: Vec<(i64, String)>,
    units: Units,
    /// Seiten der Vergleichsmenge mit brauchbarem Vektor, aus denen gezogen wurde.
    total: usize,
    options: ClusterOptions,
}

/// Ein Punkt des Diagramms.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub url_id: i64,
    pub address: String,
    pub x: f64,
    pub y: f64,
    /// Ab 1 absteigend nach Größe; [`NOISE`] = Ausreißer.
    pub cluster: i32,
}

/// Fertiges Diagramm.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusterMap {
    /// Aufsteigend nach Adresse.
    pub points: Vec<Point>,
    /// Gruppe und Zahl ihrer Punkte, größte zuerst, Ausreißer zuletzt.
    pub clusters: Vec<(i32, usize)>,
    pub options: ClusterOptions,
    /// Tatsächlich verwendete Werte; siehe `notices`.
    pub params: ProjectionParams,
    /// Zahl der Gruppen bei k-means nach Begrenzung.
    pub k: Option<usize>,
    pub notices: Vec<Notice>,
}

impl Sample {
    /// Zieht die Stichprobe aus der Vergleichsmenge (INTEG-184) von `source`, wahlweise nur aus einem Segment. Veraltete Vektoren
    /// nehmen nicht teil. Gelesen werden nur die Vektoren der gezogenen Seiten.
    pub fn load(
        file: &CrawlFile,
        cfg: &CrawlConfig,
        source: &EmbeddingSource,
        options: &ClusterOptions,
        cancel: &CancelToken,
    ) -> Result<Self, SemanticError> {
        options.validate()?;
        cancel.checkpoint()?;
        let conn = file.conn();
        let rules = CompiledRules::compile(&cfg.embeddings)?;
        let pages = super::pages(file, cfg, &rules, cancel)?;
        let inputs = embeddings::expected_inputs(conn, source)?;
        let members: Option<HashSet<i64>> = match options.segment {
            Some(segment) => Some(
                conn.prepare("SELECT url_id FROM url_segments WHERE segment_id = ?1")?
                    .query_map([i64::try_from(segment).unwrap_or(-1)], |r| r.get(0))?
                    .collect::<Result<_, _>>()?,
            ),
            None => None,
        };
        let mut candidates: Vec<(i64, &str)> = embeddings::input_hashes(conn, source)?
            .into_iter()
            .filter(|(id, hash)| {
                inputs.get(id) == Some(hash) && members.as_ref().is_none_or(|m| m.contains(id))
            })
            .filter_map(|(id, _)| Some((id, pages.get(&id)?.address.as_str())))
            .collect();
        // Nach Adresse, damit die Ziehung nicht von den Kennungen der Datei abhängt.
        candidates.sort_unstable_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(&b.0)));
        let mut rng = Rng::new(options.seed, 1);
        let mut order: Vec<usize> = (0..candidates.len()).collect();
        let mut drawn: Vec<(usize, Vec<f32>)> = Vec::new();
        let mut total = candidates.len();
        for i in 0..order.len() {
            if drawn.len() == options.sample_size {
                break;
            }
            cancel.checkpoint()?;
            order.swap(i, i + rng.below(candidates.len() - i));
            match prompt_results::vector(conn, source, candidates[order[i]].0)? {
                Some(vector) => drawn.push((order[i], vector)),
                None => total -= 1,
            }
        }
        drawn.sort_unstable_by_key(|(i, _)| *i);
        let dimensions = usize::try_from(source.dimensions).unwrap_or(0);
        let mut data = Vec::with_capacity(drawn.len() * dimensions);
        let mut urls = Vec::with_capacity(drawn.len());
        for (i, vector) in drawn {
            data.extend(vector);
            let (id, address) = candidates[i];
            urls.push((id, address.to_string()));
        }
        Ok(Self::new(urls, dimensions, data, total, options))
    }

    fn new(
        urls: Vec<(i64, String)>,
        dimensions: usize,
        mut data: Vec<f32>,
        total: usize,
        options: &ClusterOptions,
    ) -> Self {
        data.chunks_exact_mut(dimensions.max(1)).for_each(normalize);
        Self {
            urls,
            units: Units { dimensions, data },
            total,
            options: options.clone(),
        }
    }

    pub fn len(&self) -> usize {
        self.urls.len()
    }

    pub fn is_empty(&self) -> bool {
        self.urls.is_empty()
    }

    /// Kennungen in der Reihenfolge der späteren Punkte.
    pub fn url_ids(&self) -> Vec<i64> {
        self.urls.iter().map(|(id, _)| *id).collect()
    }

    /// Rechnet Projektion und Gruppen. Ein Kern bleibt frei, damit die Oberfläche bedienbar bleibt.
    pub fn map(&self, cancel: &CancelToken) -> Result<ClusterMap, SemanticError> {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        self.map_with(cores.saturating_sub(1).max(1), cancel)
    }

    /// Wie [`Sample::map`] mit fester Threadzahl.
    pub fn map_with(
        &self,
        threads: usize,
        cancel: &CancelToken,
    ) -> Result<ClusterMap, SemanticError> {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|i| format!("os-cluster-{i}"))
            .build()
            .map_err(|e| os_store::StoreError::InvalidInput(e.to_string()))?;
        pool.install(|| self.compute(cancel))
    }

    fn compute(&self, cancel: &CancelToken) -> Result<ClusterMap, SemanticError> {
        cancel.checkpoint()?;
        cancel.set_progress(0.0);
        let n = self.len();
        let o = &self.options;
        let mut notices = Vec::new();
        if self.total > n {
            notices.push(Notice::Sampled {
                shown: n,
                total: self.total,
            });
        }
        let params = limit(o, n, &mut notices);
        let positions: Vec<[f64; 2]> = self
            .project(&params, cancel)?
            .into_iter()
            .map(|p| p.map(round))
            .collect();
        let progress = Progress {
            token: cancel,
            range: (0.85, 1.0),
        };
        let mut k = None;
        let groups: Vec<Option<u32>> = match o.clustering {
            Clustering::Kmeans => {
                let wanted = o.k.unwrap_or_else(|| automatic_k(n));
                let mut rng = Rng::new(o.seed, 3);
                let (groups, found) =
                    kmeans::cluster(&self.units, wanted, &mut rng, cancel, &progress)?;
                if found < wanted && n > 0 {
                    notices.push(Notice::ClustersLimited {
                        from: wanted,
                        to: found,
                    });
                }
                k = Some(found);
                groups.into_iter().map(Some).collect()
            }
            Clustering::Hdbscan => {
                let groups = hdbscan::cluster(&positions, o.min_cluster_size, cancel, &progress)?;
                if n > 0 && groups.iter().all(Option::is_none) {
                    notices.push(Notice::NoClusters);
                }
                groups
            }
        };
        let (labels, clusters) = number(&groups);
        cancel.checkpoint()?;
        cancel.set_progress(1.0);
        Ok(ClusterMap {
            points: self
                .urls
                .iter()
                .zip(positions.iter().zip(labels))
                .map(|((url_id, address), ([x, y], cluster))| Point {
                    url_id: *url_id,
                    address: address.clone(),
                    x: *x,
                    y: *y,
                    cluster,
                })
                .collect(),
            clusters,
            options: o.clone(),
            params,
            k,
            notices,
        })
    }

    fn project(
        &self,
        params: &ProjectionParams,
        cancel: &CancelToken,
    ) -> Result<Vec<[f64; 2]>, SemanticError> {
        let n = self.len();
        let umap = self.options.projection == Projection::Umap;
        let mut rng = Rng::new(self.options.seed, 2);
        if n < 3 {
            // Zwei Punkte liegen nebeneinander; ein Verfahren braucht mehr.
            return Ok((0..n).map(|i| [i as f64, 0.0]).collect());
        }
        let part = |from, to| Progress {
            token: cancel,
            range: (from, to),
        };
        let start = layout::principal_axes(
            &self.units,
            if umap { 10.0 } else { 1e-2 },
            &mut rng,
            cancel,
        )?;
        let count = if umap {
            params.n_neighbors - 1
        } else {
            tsne::neighbor_count(params.perplexity)
        };
        let neighbors = layout::neighbors(&self.units, count, cancel, &part(0.05, 0.3))?;
        let progress = part(0.3, 0.85);
        if umap {
            umap::project(
                &neighbors,
                params.min_dist,
                &start,
                &mut rng,
                cancel,
                &progress,
            )
        } else {
            tsne::project(&neighbors, params.perplexity, &start, cancel, &progress)
        }
    }
}

/// Begrenzt die Parameter auf die Zahl der Punkte (INTEG-189).
fn limit(o: &ClusterOptions, n: usize, notices: &mut Vec<Notice>) -> ProjectionParams {
    let mut p = o.params();
    match o.projection {
        Projection::Tsne if n >= 3 && p.perplexity >= n as f64 => {
            let to = ((n - 1) / 3).max(1) as f64;
            notices.push(Notice::PerplexityLimited {
                from: p.perplexity,
                to,
            });
            p.perplexity = to;
        }
        Projection::Umap if n >= 3 && p.n_neighbors > n => {
            notices.push(Notice::NeighborsLimited {
                from: p.n_neighbors,
                to: n,
            });
            p.n_neighbors = n;
        }
        _ => {}
    }
    p
}

fn round(x: f64) -> f64 {
    let scale = 10_f64.powi(DECIMALS as i32);
    // `+ 0.0` macht aus −0 eine 0.
    (x * scale).round() / scale + 0.0
}

/// Nummeriert die Gruppen ab 1 nach Größe, bei Gleichstand nach ihrem ersten Punkt.
fn number(groups: &[Option<u32>]) -> (Vec<i32>, Vec<(i32, usize)>) {
    let mut sizes: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    for (i, g) in groups
        .iter()
        .enumerate()
        .filter_map(|(i, g)| Some((i, (*g)?)))
    {
        sizes.entry(g).or_insert((0, i)).0 += 1;
    }
    let mut order: Vec<(u32, usize, usize)> = sizes
        .into_iter()
        .map(|(g, (size, first))| (g, size, first))
        .collect();
    order.sort_unstable_by_key(|(_, size, first)| (std::cmp::Reverse(*size), *first));
    let numbers: BTreeMap<u32, i32> = order.iter().map(|o| o.0).zip(1..).collect();
    let labels: Vec<i32> = groups
        .iter()
        .map(|g| g.and_then(|g| numbers.get(&g).copied()).unwrap_or(NOISE))
        .collect();
    let mut clusters: Vec<(i32, usize)> = (1..).zip(order.iter().map(|o| o.1)).collect();
    let noise = labels.iter().filter(|l| **l == NOISE).count();
    if noise > 0 {
        clusters.push((NOISE, noise));
    }
    (labels, clusters)
}

/// Konfiguration der Datei mit den Segmenten der gespeicherten Zuordnung, auf die sich [`ClusterOptions::segment`] bezieht.
pub fn saved_config(file: &CrawlFile) -> Result<CrawlConfig, os_store::StoreError> {
    crate::segments::saved_config(file)
        .map_err(|e| os_store::StoreError::InvalidInput(e.to_string()))
}

/// Angaben einer Seite für Tooltip und Färbung nach Segment.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub title: Option<String>,
    pub status_code: Option<u16>,
    pub indexability: Option<String>,
    pub crawl_depth: Option<u32>,
    pub unique_inlinks: Option<u64>,
    pub link_score: Option<f64>,
    /// Erstes Segment der Seite (Nummer in `segments.list`).
    pub segment: Option<usize>,
}

/// Liest die Angaben der Seiten in der Reihenfolge von `url_ids`.
pub fn page_infos(file: &CrawlFile, url_ids: &[i64]) -> Result<Vec<PageInfo>, SemanticError> {
    let mut stmt = file.conn().prepare(
        "SELECT u.title_1, u.status_code, u.indexability, u.crawl_depth, c.unique_inlinks, \
         (SELECT COALESCE(v_real, v_int) FROM url_ext WHERE url_id = u.id AND key = 'linkscore.score'), \
         (SELECT MIN(segment_id) FROM url_segments WHERE url_id = u.id) \
         FROM urls u LEFT JOIN url_counters c ON c.url_id = u.id WHERE u.id = ?1",
    )?;
    let mut out = Vec::with_capacity(url_ids.len());
    for id in url_ids {
        out.push(stmt.query_row([id], |r| {
            Ok(PageInfo {
                title: r.get(0)?,
                status_code: r.get(1)?,
                indexability: r.get(2)?,
                crawl_depth: r.get(3)?,
                unique_inlinks: r.get(4)?,
                link_score: r.get(5)?,
                segment: r.get(6)?,
            })
        })?);
    }
    Ok(out)
}

/// HDBSCAN auf Punkten der Ebene, wie das Diagramm es aufruft: Gruppe je Punkt ab 1, [`NOISE`] = Ausreißer.
pub fn density_clusters(
    points: &[[f64; 2]],
    min_cluster_size: usize,
    cancel: &CancelToken,
) -> Result<Vec<i32>, SemanticError> {
    let progress = Progress {
        token: cancel,
        range: (0.0, 1.0),
    };
    let groups = hdbscan::cluster(points, min_cluster_size, cancel, &progress)?;
    Ok(number(&groups).0)
}

impl ClusterMap {
    /// Erste Zeile der CSV (INTEG-189): Verfahren, Voreinstellung und Parameter, unabhängig von der Sprache der Oberfläche.
    pub fn settings_line(&self) -> String {
        let (o, p) = (&self.options, &self.params);
        let projection = match o.projection {
            Projection::Umap => format!(
                "UMAP; n_neighbors={}; min_dist={}",
                p.n_neighbors, p.min_dist
            ),
            Projection::Tsne => format!("t-SNE; perplexity={}", p.perplexity),
        };
        let preset = match o.preset {
            Preset::Local => "Local",
            Preset::Balanced => "Balanced",
            Preset::Global => "Global",
            Preset::Custom => "Custom",
        };
        let clustering = match o.clustering {
            Clustering::Kmeans => format!("k-means (on vectors); k={}", self.k.unwrap_or(0)),
            Clustering::Hdbscan => format!(
                "HDBSCAN (on projection); min_cluster_size={}",
                o.min_cluster_size
            ),
        };
        format!(
            "# Method={projection}; Preset={preset}; Clustering={clustering}; Seed={}",
            o.seed
        )
    }

    /// CSV aller Punkte, unabhängig von ausgeblendeten Gruppen: Einstellungen, Kopfzeile `Address,x,y,Cluster`, eine Zeile je Punkt.
    pub fn csv(&self) -> String {
        use std::fmt::Write;
        let mut out = format!("{}\r\nAddress,x,y,Cluster\r\n", self.settings_line());
        for p in &self.points {
            let quoted = p.address.contains([',', '"', '\r', '\n']);
            let address = if quoted {
                format!("\"{}\"", p.address.replace('"', "\"\""))
            } else {
                p.address.clone()
            };
            let _ = write!(out, "{address},{},{},{}\r\n", p.x, p.y, p.cluster);
        }
        out
    }
}

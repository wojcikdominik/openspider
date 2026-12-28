//! Unveränderliche Graph-Schnappschüsse (K-16) ohne DOM oder Seiteninhalte.
mod links;
mod load;
mod words;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

pub use links::{linked_pages, LinkDirection, LinkOverlay, LinkOverlayOptions};
pub use words::{body_terms, BodyWordOptions, WordOptions, WordUnit};

/// Größtes Knotenbudget der 2D-Darstellungen (UI-096).
pub const MAX_BUDGET_2D: u32 = 50_000;
/// Standard- und Höchstgrenze der 3D-Varianten (UI-098: Knotengrenze Standard 100 000).
pub const MAX_BUDGET_3D: u32 = 100_000;

/// Umfang einer Aufnahme: Zeilengrenze der URLs (die übrigen Grenzen wachsen anteilig mit), ob die Ankertexte der
/// Wortwolke (UI-099) mitgelesen werden und ob alle numerischen Erweiterungswerte (`url_ext`) als Metriken dienen.
/// Ohne Ankertexte liest die Aufnahme `links` nur, wenn die Entdeckungsherkunft fehlt (Rückfall über Links).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureScope {
    pub max_urls: u64,
    pub anchors: bool,
    /// `false`: aus `url_ext` nur der Link Score (UI-095); API-Werte und Custom Extraction bleiben.
    pub ext_metrics: bool,
}

impl Default for CaptureScope {
    fn default() -> Self {
        Self {
            max_urls: u64::from(MAX_BUDGET_2D),
            anchors: true,
            ext_metrics: true,
        }
    }
}

impl CaptureScope {
    /// Graphen ohne Wortwolke (2D bzw. 3D nach `max_urls`).
    pub fn graph(max_urls: u32) -> Self {
        Self {
            max_urls: u64::from(max_urls),
            anchors: false,
            ext_metrics: true,
        }
    }

    /// 3D-Varianten (UI-098): bis 100 000 URLs; aus `url_ext` nur der Link Score, damit die Zahl der
    /// Erweiterungswerte je Seite die Aufnahme großer Crawls nicht verhindert.
    pub fn three_d() -> Self {
        Self {
            max_urls: u64::from(MAX_BUDGET_3D),
            anchors: false,
            ext_metrics: false,
        }
    }
}

/// Gemeinsame Daten für Baum und Kraftgraph; das Layout bestimmt die Darstellung.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: i64,
    pub label: String,
    pub address: Option<String>,
    pub depth: u32,
    pub status_code: Option<u16>,
    pub indexability: Option<String>,
    pub unique_inlinks: Option<u64>,
    pub link_score: Option<f64>,
    pub segment_id: Option<String>,
    pub segment_color: Option<String>,
    pub metric: Option<f64>,
    pub color_value: Option<f64>,
    pub hidden_children: u64,
    pub hidden_descendants: u64,
}

#[derive(Debug, Clone, Default)]
struct Tree {
    nodes: BTreeMap<i64, Record>,
    children: HashMap<i64, Vec<i64>>,
    roots: Vec<i64>,
}

#[derive(Debug, Clone)]
struct Record {
    node: Node,
    html: bool,
    internal: bool,
    metrics: BTreeMap<String, f64>,
}

/// Konsistenter Stand aus einer SQLite-Lesetransaktion, vor dem Fensteröffnen freigegeben.
#[derive(Debug)]
pub struct Snapshot {
    crawl: Tree,
    directories: Tree,
    anchors: Vec<load::SnapshotGroup>,
    pub change_seq: u64,
    pub reset_seq: u64,
    pub provenance_missing: bool,
}

/// Datenlimits gelten unabhängig vom gewählten 2D-Layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphOptions {
    pub directory: bool,
    pub root: Option<i64>,
    pub budget: u32,
    pub expand_depth: u32,
    pub explore_node: Option<i64>,
    pub expanded_nodes: Vec<i64>,
    pub include_non_html: bool,
    pub include_non_indexable: bool,
    pub metric: String,
    pub color_metric: Option<String>,
    /// Höchstes zulässiges Budget: 2D 50 000 (UI-096), 3D 100 000 (UI-098).
    pub max_budget: u32,
}

impl Default for GraphOptions {
    fn default() -> Self {
        Self {
            directory: false,
            root: None,
            budget: 10_000,
            expand_depth: 3,
            explore_node: None,
            expanded_nodes: Vec::new(),
            include_non_html: false,
            include_non_indexable: true,
            metric: "crawl_depth".into(),
            color_metric: None,
            max_budget: MAX_BUDGET_2D,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<(i64, i64)>,
    pub truncated: bool,
}

fn invalid(message: &str) -> os_store::StoreError {
    os_store::StoreError::InvalidInput(message.into())
}

pub(crate) fn metric_key(name: &str) -> String {
    match name {
        "" | "Crawl Depth" | "crawlDepth" => "crawl_depth".into(),
        "Unique Inlinks" | "uniqueInlinks" => "unique_inlinks".into(),
        "Word Count" | "wordCount" => "word_count".into(),
        "Response Time" | "responseTime" => "response_time".into(),
        "Link Score" | "linkScore" => "link_score".into(),
        "GA Sessions" => "ga4.sessions".into(),
        "GSC Clicks" => "gsc.clicks".into(),
        "GSC Impressions" => "gsc.impressions".into(),
        other => other.into(),
    }
}

impl Snapshot {
    /// Aufnahme über den Lese-Pool der App oder direkt im Betrieb ohne Oberfläche.
    pub fn capture(file: &os_store::CrawlFile) -> Result<Self, os_store::StoreError> {
        load::capture(file, CaptureScope::default())
    }

    /// Aufnahme mit eigenem Umfang (3D bis 100 000 URLs, Graphen ohne Ankertexte).
    pub fn capture_scoped(
        file: &os_store::CrawlFile,
        scope: CaptureScope,
    ) -> Result<Self, os_store::StoreError> {
        load::capture(file, scope)
    }

    /// Nur der Stand der Datei, ohne Knoten: für Fenster, die ihre Punkte selbst laden (Cluster-Diagramm, INTEG-186).
    pub fn stamp(file: &os_store::CrawlFile) -> Result<Self, os_store::StoreError> {
        load::stamp(file)
    }

    /// Direkte Kinder eines Knotens im Entdeckungs- bzw. Verzeichnisbaum (Reihenfolge der Entdeckung).
    pub fn children_of(&self, id: i64, directory: bool) -> Vec<i64> {
        let tree = if directory {
            &self.directories
        } else {
            &self.crawl
        };
        tree.children.get(&id).cloned().unwrap_or_default()
    }

    /// Adresse eines Knotens; Pfadknoten des Verzeichnisbaums haben keine.
    pub fn address_of(&self, id: i64, directory: bool) -> Option<&str> {
        let tree = if directory {
            &self.directories
        } else {
            &self.crawl
        };
        tree.nodes.get(&id).and_then(|r| r.node.address.as_deref())
    }

    pub fn contains_url(&self, id: i64) -> bool {
        self.crawl.nodes.contains_key(&id)
    }

    pub fn contains_node(&self, id: i64, directory: bool) -> bool {
        if directory {
            self.directories.nodes.contains_key(&id)
        } else {
            self.contains_url(id)
        }
    }

    pub fn is_internal(&self, id: i64) -> Option<bool> {
        self.crawl.nodes.get(&id).map(|r| r.internal)
    }

    /// Tatsächlich vorhandene numerische Daten; nicht verfügbare API-Metriken fehlen.
    pub fn available_metrics(&self) -> BTreeSet<String> {
        self.crawl
            .nodes
            .values()
            .flat_map(|r| r.metrics.keys().cloned())
            .collect()
    }

    /// Breitensuche mit exakten Zählern für eingeklappte oder gekappte Nachkommen.
    pub fn graph(&self, options: &GraphOptions) -> Result<Graph, os_store::StoreError> {
        if !(1..=options.max_budget).contains(&options.budget) {
            return Err(invalid(&format!(
                "budget must be between 1 and {}",
                options.max_budget
            )));
        }
        let tree = if options.directory {
            &self.directories
        } else {
            &self.crawl
        };
        if options.root.is_some_and(|r| !tree.nodes.contains_key(&r)) {
            return Err(invalid("unknown graph root"));
        }
        let roots = options.root.map_or_else(|| tree.roots.clone(), |r| vec![r]);
        // Kinder ausgeschlossener URLs unter Wahrung der Entdeckungsreihenfolge hochziehen.
        let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut projected_roots = Vec::new();
        let mut order = Vec::new();
        let mut queue: VecDeque<_> = roots.into_iter().map(|r| (r, None)).collect();
        while let Some((id, parent)) = queue.pop_front() {
            let record = &tree.nodes[&id];
            let eligible = record.node.address.is_none()
                || ((options.include_non_html || record.html)
                    && (options.include_non_indexable
                        || record.node.indexability.as_deref() == Some("Indexable")));
            let next_parent = if eligible {
                match parent {
                    Some(parent) => children.entry(parent).or_default().push(id),
                    None => projected_roots.push(id),
                }
                order.push(id);
                Some(id)
            } else {
                parent
            };
            for child in tree.children.get(&id).into_iter().flatten() {
                queue.push_back((*child, next_parent));
            }
        }
        let mut descendants = HashMap::<i64, u64>::new();
        for id in order.iter().rev() {
            let count = children
                .get(id)
                .into_iter()
                .flatten()
                .map(|c| 1 + descendants.get(c).copied().unwrap_or(0))
                .sum();
            descendants.insert(*id, count);
        }
        let mut visible = Vec::new();
        let mut selected = BTreeSet::new();
        // Nur wenn das Budget die Auswahl beendet: Ebenen unter der Aufklapptiefe sind eingeklappt, nicht gekürzt (UI-096).
        let mut budget_reached = false;
        let mut queue: VecDeque<_> = projected_roots.into_iter().map(|r| (r, 0)).collect();
        while let Some((id, depth)) = queue.pop_front() {
            if visible.len() == options.budget as usize {
                budget_reached = true;
                break;
            }
            selected.insert(id);
            visible.push(id);
            if depth < options.expand_depth {
                for child in children.get(&id).into_iter().flatten() {
                    queue.push_back((*child, depth + 1));
                }
            }
        }
        for explore in options
            .expanded_nodes
            .iter()
            .copied()
            .chain(options.explore_node)
        {
            if !selected.contains(&explore) {
                return Err(invalid("explore node must be visible"));
            }
            let extra: Vec<_> = children
                .get(&explore)
                .into_iter()
                .flatten()
                .filter(|c| !selected.contains(c))
                .copied()
                .collect();
            if visible.len() + extra.len() > options.budget as usize + 1_000 {
                return Err(invalid(
                    "explore exceeds budget by more than 1000; focus this node instead",
                ));
            }
            for id in extra {
                selected.insert(id);
                visible.push(id);
            }
        }
        let mut visible_descendants = HashMap::<i64, u64>::new();
        for id in order.iter().rev() {
            let count = children
                .get(id)
                .into_iter()
                .flatten()
                .filter(|c| selected.contains(c))
                .map(|c| 1 + visible_descendants.get(c).copied().unwrap_or(0))
                .sum();
            visible_descendants.insert(*id, count);
        }
        let size_key = metric_key(&options.metric);
        let color_key = options.color_metric.as_deref().map(metric_key);
        let mut nodes = Vec::with_capacity(visible.len());
        let mut edges = Vec::with_capacity(visible.len());
        for id in visible {
            let record = &tree.nodes[&id];
            let mut node = record.node.clone();
            node.metric = record.metrics.get(&size_key).copied();
            node.color_value = color_key
                .as_ref()
                .and_then(|k| record.metrics.get(k))
                .copied();
            for child in children.get(&id).into_iter().flatten() {
                if selected.contains(child) {
                    edges.push((id, *child));
                } else {
                    node.hidden_children += 1;
                    node.hidden_descendants += 1 + descendants[child];
                }
            }
            // Verborgene Nachkommen unter sichtbaren Kindern ebenfalls mitzählen.
            node.hidden_descendants = descendants[&id] - visible_descendants[&id];
            nodes.push(node);
        }
        let truncated = budget_reached && selected.len() < order.len();
        Ok(Graph {
            nodes,
            edges,
            truncated,
        })
    }
}

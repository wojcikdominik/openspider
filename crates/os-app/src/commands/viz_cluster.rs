//! Content-Cluster-Diagramm (04 INTEG-186, INTEG-188, INTEG-189; UI-101) in einem Visualisierungsfenster (`viz.open` mit
//! `contentCluster`). Alle Angaben kommen aus der Crawl-Datei; kein Anbieter wird gefragt.
//!
//! * `viz.clusterInfo` (`{snapshotId}`): was fehlt, Embedding-Sätze, Segmente, Standardwerte und Grenzen des Dialogs.
//! * `viz.cluster` (`{snapshotId, options, set}` → Operation [`OP_LABEL`]): rechnet ein Diagramm und legt es am Fenster ab. `set`
//!   gilt nur für dieses Diagramm; die Satzwahl der Datei bleibt.
//! * `viz.clusterResult` (`{snapshotId}`): das Diagramm als Spalten; `null` vor der ersten Rechnung.
//! * `viz.clusterLinks` (`{snapshotId, urlId, mode}`): verlinkte Seiten eines Punkts; `mode` = `inlinks`, `outlinks` oder
//!   `inlinksWithinCluster`.
//! * `viz.clusterCsv` (`{snapshotId}`): CSV aller Punkte als Text.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use os_analyze::semantic::cluster::{self, ClusterMap, ClusterOptions, PageInfo, Preset, Sample};
use os_analyze::semantic::{self, SemanticError};
use os_model::config::SegmentsConfig;
use os_store::StoreError;
use serde::Deserialize;
use serde_json::{json, Value};

use super::ai_run::preview_required;
use super::ai_semantic::SetView;
use super::viz::{cluster_of, crawl_of, set_cluster};
use crate::dto::{CmdError, ErrorCode};
use crate::registry::{CmdResult, CommandMeta, Handler, Registry};
use crate::runtime::error::{internal, parse_args, to_json};
use crate::{App, CallCtx};

/// Bezeichnung der Operation.
pub const OP_LABEL: &str = "op-viz-cluster";

/// Ein gerechnetes Diagramm mit den Angaben seiner Seiten.
#[derive(Debug)]
pub struct Stored {
    map: ClusterMap,
    infos: Vec<PageInfo>,
    set: SetView,
    segments: SegmentsConfig,
    /// Kennung → Stelle in `map.points`.
    positions: HashMap<i64, usize>,
}

impl Stored {
    pub(super) fn contains(&self, url_id: i64) -> bool {
        self.positions.contains_key(&url_id)
    }

    /// Spaltenweise, weil bis zu 50.000 Punkte übertragen werden.
    fn view(&self) -> Value {
        let points = &self.map.points;
        json!({
            "set": self.set,
            "options": self.map.options,
            "params": self.map.params,
            "k": self.map.k,
            "notices": self.map.notices,
            "clusters": self.map.clusters.iter().map(|(id, count)| json!({"id": id, "count": count})).collect::<Vec<_>>(),
            "segments": segments_json(&self.segments),
            "urlIds": points.iter().map(|p| p.url_id).collect::<Vec<_>>(),
            "addresses": points.iter().map(|p| p.address.as_str()).collect::<Vec<_>>(),
            "x": points.iter().map(|p| p.x).collect::<Vec<_>>(),
            "y": points.iter().map(|p| p.y).collect::<Vec<_>>(),
            "cluster": points.iter().map(|p| p.cluster).collect::<Vec<_>>(),
            "pages": self.infos,
        })
    }
}

fn segments_json(segments: &SegmentsConfig) -> Value {
    let rows = segments.list.iter().enumerate();
    rows.map(|(i, s)| json!({"index": i, "name": s.name, "color": s.color}))
        .collect()
}

fn read_error(e: SemanticError) -> StoreError {
    match e {
        SemanticError::Store(e) => e,
        SemanticError::Sql(e) => e.into(),
        other => StoreError::InvalidInput(other.to_string()),
    }
}

fn cluster_error(e: SemanticError) -> CmdError {
    match e {
        SemanticError::Cancelled(_) => CmdError::new(ErrorCode::Cancelled, "err-cancelled"),
        SemanticError::InvalidThreshold { key, min, max, .. } => {
            CmdError::invalid_input("err-viz-cluster-range", key)
                .with_arg("field", key)
                .with_arg("min", min)
                .with_arg("max", max)
        }
        other => internal("viz.cluster", other.to_string()),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotArgs {
    snapshot_id: String,
}

fn info<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: SnapshotArgs = parse_args(args)?;
        let key = crawl_of(app, &args.snapshot_id)?;
        let view = app
            .read_pool()
            .run_snapshot(key, |file, _| {
                let cfg = saved_config(file)?;
                let active = semantic::active_set(file.conn(), &cfg)?;
                let sets = SetView::all(file.conn(), &cfg, active.as_ref())?;
                let missing = if cfg.embeddings.enabled {
                    semantic::missing_prerequisite(file, &cfg)?
                } else {
                    Some("embeddings.enabled".to_string())
                };
                Ok(json!({
                    "missing": missing,
                    "sets": sets,
                    "segments": segments_json(&cfg.segments),
                    "defaults": ClusterOptions::default(),
                    "presets": {
                        "local": Preset::Local.params(),
                        "balanced": Preset::Balanced.params(),
                        "global": Preset::Global.params(),
                    },
                    "limits": {
                        "sampleSize": cluster::SAMPLE,
                        "k": cluster::CLUSTERS,
                        "minClusterSize": cluster::CLUSTER_SIZE,
                        "nNeighbors": cluster::NEIGHBORS,
                        "minDist": cluster::MIN_DIST,
                        "perplexity": cluster::PERPLEXITY,
                    },
                }))
            })
            .await?;
        to_json(&view)
    })
}

/// Konfiguration der Datei mit den Segmenten der gespeicherten Zuordnung.
fn saved_config(file: &os_store::CrawlFile) -> Result<os_model::CrawlConfig, StoreError> {
    os_analyze::segments::saved_config(file).map_err(|e| StoreError::InvalidInput(e.to_string()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClusterArgs {
    snapshot_id: String,
    #[serde(default)]
    options: ClusterOptions,
    /// Embedding-Satz (INTEG-188); ohne Angabe der gewählte Satz der Datei.
    #[serde(default)]
    set: Option<SetView>,
}

fn compute<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        preview_required(app)?;
        let args: ClusterArgs = parse_args(args)?;
        args.options.validate().map_err(cluster_error)?;
        let key = crawl_of(app, &args.snapshot_id)?;
        let app2 = app.clone();
        let handle = app.ops().spawn(OP_LABEL, true, move |token, progress| {
            Box::pin(async move {
                let id = args.snapshot_id.clone();
                let work = draw(&app2, key, args, token.clone());
                tokio::pin!(work);
                loop {
                    tokio::select! {
                        done = &mut work => return done,
                        () = tokio::time::sleep(Duration::from_millis(100)) => {
                            progress.report((token.progress() * 100.0) as u64, Some(100));
                            // Fenster geschlossen: Niemand braucht das Ergebnis mehr.
                            if crawl_of(&app2, &id).is_err() {
                                token.cancel();
                            }
                        }
                    }
                }
            })
        });
        to_json(&handle)
    })
}

/// Lesen über den Pool, Rechnen ohne Datenbankverbindung.
async fn draw(
    app: &App,
    key: crate::pool::CrawlKey,
    args: ClusterArgs,
    token: os_analyze::analysis::CancelToken,
) -> CmdResult {
    let (options, wanted) = (args.options, args.set);
    let loaded = app
        .read_pool()
        .run_with(key, token.clone(), move |file, cancel| {
            let cfg = saved_config(file)?;
            let active = semantic::active_set(file.conn(), &cfg)?;
            let source = wanted.map(|set| set.source()).or_else(|| active.clone());
            let set = SetView::all(file.conn(), &cfg, active.as_ref())?
                .into_iter()
                .find(|s| Some(s.source()) == source);
            let Some(set) = set else {
                return Ok(None);
            };
            let sample =
                Sample::load(file, &cfg, &set.source(), &options, cancel).map_err(read_error)?;
            let infos = cluster::page_infos(file, &sample.url_ids()).map_err(read_error)?;
            Ok(Some((sample, infos, set, cfg.segments)))
        })
        .await?;
    let Some((sample, infos, set, segments)) = loaded else {
        return Err(CmdError::new(
            ErrorCode::Unsupported,
            "err-embeddings-no-vectors",
        ));
    };
    let map = tokio::task::spawn_blocking(move || sample.map(&token))
        .await
        .map_err(|e| internal("viz.cluster", e.to_string()))?
        .map_err(cluster_error)?;
    let points = map.points.len();
    let positions = map.points.iter().map(|p| p.url_id).zip(0..).collect();
    let stored = Stored {
        map,
        infos,
        set,
        segments,
        positions,
    };
    set_cluster(app, &args.snapshot_id, Arc::new(stored))?;
    to_json(&json!({ "points": points }))
}

fn result<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: SnapshotArgs = parse_args(args)?;
        Ok(cluster_of(app, &args.snapshot_id)?.map_or(Value::Null, |c| c.view()))
    })
}

fn current(app: &App, id: &str) -> Result<Arc<Stored>, CmdError> {
    cluster_of(app, id)?.ok_or_else(|| CmdError::invalid_input("err-invalid-input", "snapshotId"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum LinkMode {
    Inlinks,
    Outlinks,
    InlinksWithinCluster,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LinksArgs {
    snapshot_id: String,
    url_id: i64,
    mode: LinkMode,
}

/// → `{urlIds, total}`: verlinkte Seiten im Diagramm und die Zahl aller. Bei `inlinksWithinCluster` zählt `total` nur Seiten des
/// Diagramms, weil die übrigen keine Gruppe haben.
fn links<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: LinksArgs = parse_args(args)?;
        let stored = current(app, &args.snapshot_id)?;
        let cluster = |id: &i64| Some(stored.map.points[*stored.positions.get(id)?].cluster);
        let own = cluster(&args.url_id)
            .ok_or_else(|| CmdError::invalid_input("err-invalid-input", "urlId"))?;
        let (url_id, inbound) = (args.url_id, args.mode != LinkMode::Outlinks);
        let mut all = app
            .read_pool()
            .run_with(
                crawl_of(app, &args.snapshot_id)?,
                ctx.cancel.clone(),
                move |file, _| os_analyze::graph::linked_pages(file, url_id, inbound),
            )
            .await?;
        if args.mode == LinkMode::InlinksWithinCluster {
            all.retain(|id| cluster(id) == Some(own));
        }
        let total = all.len();
        all.retain(|id| stored.contains(*id));
        to_json(&json!({ "urlIds": all, "total": total }))
    })
}

fn csv<'a>(app: &'a App, _: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
    Box::pin(async move {
        let args: SnapshotArgs = parse_args(args)?;
        to_json(&current(app, &args.snapshot_id)?.map.csv())
    })
}

/// Trägt die Commands ein.
pub fn register(r: &mut Registry) {
    let mut add = |name, ret, long_running, handler: Handler| {
        r.register(
            CommandMeta {
                name,
                args: "JsonValue",
                ret,
                long_running,
            },
            handler,
        );
    };
    add("viz.clusterInfo", "JsonValue", false, info);
    add("viz.cluster", "JsonValue", true, compute);
    add("viz.clusterResult", "JsonValue", false, result);
    add("viz.clusterLinks", "JsonValue", false, links);
    add("viz.clusterCsv", "string", false, csv);
}

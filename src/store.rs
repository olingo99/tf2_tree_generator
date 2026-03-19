use std::fs;
use std::path::Path;

use rand::prelude::*;
use serde::Serialize;

use crate::config::{Config, Queries, QueryTimeMode};
use crate::frame::{quat_from_rpy, DynamicModel, EdgeKind, TfGraph};
use crate::tree::FrameId;

#[derive(Debug, Serialize)]
pub struct DatasetFile {
    pub version: &'static str,
    pub meta: DatasetMeta,
    pub timing: DatasetTiming,
    pub frames: Vec<FrameRecord>,
    pub static_transforms: Vec<StoredTransform>,
    pub dynamic_transforms: Vec<StampedTransform>,
}

#[derive(Debug, Serialize)]
pub struct DatasetMeta {
    pub name: String,
    pub description: String,
    pub seed: u64,
}

#[derive(Debug, Serialize)]
pub struct DatasetTiming {
    pub start_ns: i64,
    pub duration_ns: i64,
    pub end_ns_exclusive: i64,
}

#[derive(Debug, Serialize)]
pub struct FrameRecord {
    pub id: u32,
    pub name: String,
    pub parent_id: Option<u32>,
    pub parent_name: Option<String>,
    pub depth: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct StoredTransform {
    pub edge_id: u32,
    pub parent: String,
    pub child: String,
    pub translation: [f64; 3],
    pub rotation_xyzw: [f64; 4],
}

#[derive(Debug, Clone, Serialize)]
pub struct StampedTransform {
    pub stamp_ns: i64,
    pub edge_id: u32,
    pub parent: String,
    pub child: String,
    pub translation: [f64; 3],
    pub rotation_xyzw: [f64; 4],
}

#[derive(Debug, Serialize)]
pub struct QueryWorkloadFile {
    pub version: &'static str,
    pub meta: QueryMeta,
    pub timing: DatasetTiming,
    pub query_window: QueryWindow,
    pub query_stats: QueryStats,
    pub queries: Vec<QueryRecord>,
}

#[derive(Debug, Serialize)]
pub struct QueryMeta {
    pub dataset_name: String,
    pub description: String,
    pub seed: u64,
}

#[derive(Debug, Serialize)]
pub struct QueryWindow {
    pub start_ns: i64,
    pub end_ns_exclusive: i64,
    pub rate_hz: f64,
}

#[derive(Debug, Serialize)]
pub struct QueryStats {
    pub total_queries: u64,
    pub exact_sample_hits: u64,
    pub non_exact_sample_hits: u64,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QueryClass {
    Hot,
    Cold,
    Near,
    Far,
}

#[derive(Debug, Serialize)]
pub struct QueryRecord {
    pub seq: u64,
    pub stamp_ns: i64,
    pub target_frame: String,
    pub source_frame: String,
    pub exact_sample_hit: bool,
    pub class: QueryClass,
    pub path_hops: u32,
    pub hot_burst_id: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
struct FramePair {
    target: FrameId,
    source: FrameId,
    hops: u32,
}

pub fn build_dataset(graph: &TfGraph, cfg: &Config) -> DatasetFile {
    let end_ns_exclusive = cfg.time.start_ns + cfg.time.duration_ns;

    let frames = graph
        .tree
        .nodes
        .iter()
        .map(|n| FrameRecord {
            id: n.id.0,
            name: n.name.clone(),
            parent_id: n.parent.map(|p| p.0),
            parent_name: n.parent.map(|p| frame_name(graph, p).to_string()),
            depth: n.depth,
        })
        .collect();

    let mut static_transforms = Vec::with_capacity(graph.static_edges.len());
    let mut dynamic_transforms = Vec::new();

    for edge in &graph.edges {
        match edge.kind {
            EdgeKind::Static => {
                if let Some(tf) = &graph.static_tf[edge.id.0 as usize] {
                    static_transforms.push(StoredTransform {
                        edge_id: edge.id.0,
                        parent: frame_name(graph, tf.parent).to_string(),
                        child: frame_name(graph, tf.child).to_string(),
                        translation: tf.t,
                        rotation_xyzw: tf.r,
                    });
                }
            }
            EdgeKind::Dynamic => {
                if let Some(spec) = &graph.dynamic_tf[edge.id.0 as usize] {
                    realize_dynamic_edge(graph, cfg, spec, edge.id.0, &mut dynamic_transforms);
                }
            }
        }
    }

    dynamic_transforms.sort_by_key(|msg| (msg.stamp_ns, msg.edge_id));

    DatasetFile {
        version: "tfbench-dataset-1",
        meta: DatasetMeta {
            name: cfg.meta.name.clone(),
            description: cfg.meta.description.clone(),
            seed: cfg.seed,
        },
        timing: DatasetTiming {
            start_ns: cfg.time.start_ns,
            duration_ns: cfg.time.duration_ns,
            end_ns_exclusive,
        },
        frames,
        static_transforms,
        dynamic_transforms,
    }
}

pub fn write_dataset_json<P: AsRef<Path>>(
    graph: &TfGraph,
    cfg: &Config,
    path: P,
) -> Result<(), Box<dyn std::error::Error>> {
    let dataset = build_dataset(graph, cfg);
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let json = serde_json::to_string_pretty(&dataset)?;
    fs::write(path, json)?;
    Ok(())
}

pub fn write_query_workload_json<P: AsRef<Path>>(
    graph: &TfGraph,
    cfg: &Config,
    path: P,
) -> Result<bool, Box<dyn std::error::Error>> {
    let Some(qcfg) = cfg.queries.as_ref() else {
        return Ok(false);
    };
    if !qcfg.enabled {
        return Ok(false);
    }

    let workload = build_query_workload(graph, cfg, qcfg)?;
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let json = serde_json::to_string_pretty(&workload)?;
    fs::write(path, json)?;
    Ok(true)
}

pub fn build_query_workload(
    graph: &TfGraph,
    cfg: &Config,
    qcfg: &Queries,
) -> Result<QueryWorkloadFile, Box<dyn std::error::Error>> {
    let dataset_end_ns = cfg.time.start_ns + cfg.time.duration_ns;
    let mut effective_query_end_ns = qcfg.end_ns.min(dataset_end_ns);
    if let Some(dynamic_safe_end_exclusive) = resolve_dynamic_safe_end_exclusive(graph, cfg) {
        effective_query_end_ns = effective_query_end_ns.min(dynamic_safe_end_exclusive);
    }
    if effective_query_end_ns <= qcfg.start_ns {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "no valid query window after dynamic interpolation safety clamp: start_ns={}, end_ns_exclusive={}",
                qcfg.start_ns, effective_query_end_ns
            ),
        )
        .into());
    }

    let pairs = classify_frame_pairs(graph, qcfg);
    if pairs.all.is_empty() {
        let msg = match qcfg.exact_hops {
            Some(h) => format!(
                "no source/target frame pairs found with exact hop distance {} for this tree",
                h
            ),
            None => "no source/target frame pairs available for query generation".to_string(),
        };
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg).into());
    }
    let mut rng = SmallRng::seed_from_u64(cfg.seed ^ 0x5155_4552_595F_574B); // "QUERY_WK"
    // Keep `exact_sample_hit` on a single shared sample grid so the published
    // workload files remain byte-for-byte reproducible. This metadata is not a
    // full, path-aware tf2 lookup-feasibility analysis for mixed dynamic trees.
    let sample_period_ns = resolve_sample_period_ns(graph, cfg, qcfg);

    let mut hot_pool = if !pairs.far.is_empty() {
        pairs.far.clone()
    } else {
        pairs.all.clone()
    };
    hot_pool.shuffle(&mut rng);
    if hot_pool.len() > qcfg.hot_set_size {
        hot_pool.truncate(qcfg.hot_set_size);
    }
    if hot_pool.is_empty() && !pairs.all.is_empty() {
        hot_pool.push(pairs.all[0]);
    }

    let mut queries = Vec::new();
    let mut exact_sample_hits: u64 = 0;
    let mut seq: u64 = 0;
    let mut k: u64 = 0;
    let mut hot_state: Option<(u32, FramePair, u32)> = None; // (burst_id, pair, remaining)
    let mut next_hot_burst_id: u32 = 0;

    loop {
        let stamp_ns = query_stamp_ns(qcfg, sample_period_ns, k);
        if stamp_ns >= effective_query_end_ns {
            break;
        }

        let (pair, class, hot_burst_id) = if let Some((burst_id, pair, remaining)) = hot_state {
            if remaining > 0 {
                hot_state = Some((burst_id, pair, remaining - 1));
                (pair, QueryClass::Hot, Some(burst_id))
            } else {
                hot_state = None;
                choose_query_pair(&pairs, &hot_pool, qcfg, &mut rng, &mut hot_state, &mut next_hot_burst_id)
            }
        } else {
            choose_query_pair(&pairs, &hot_pool, qcfg, &mut rng, &mut hot_state, &mut next_hot_burst_id)
        };
        let exact_sample_hit = is_exact_sample_hit(stamp_ns, cfg.time.start_ns, sample_period_ns);
        if exact_sample_hit {
            exact_sample_hits += 1;
        }

        queries.push(QueryRecord {
            seq,
            stamp_ns,
            target_frame: frame_name(graph, pair.target).to_string(),
            source_frame: frame_name(graph, pair.source).to_string(),
            exact_sample_hit,
            class,
            path_hops: pair.hops,
            hot_burst_id,
        });

        seq += 1;
        k += 1;
    }

    Ok(QueryWorkloadFile {
        version: "tfbench-query-workload-1",
        meta: QueryMeta {
            dataset_name: cfg.meta.name.clone(),
            description: format!(
                "ROS2 tf2 query workload (hot/cold/near/far) for dataset '{}'",
                cfg.meta.name
            ),
            seed: cfg.seed,
        },
        timing: DatasetTiming {
            start_ns: cfg.time.start_ns,
            duration_ns: cfg.time.duration_ns,
            end_ns_exclusive: dataset_end_ns,
        },
        query_window: QueryWindow {
            start_ns: qcfg.start_ns,
            end_ns_exclusive: effective_query_end_ns,
            rate_hz: qcfg.rate_hz,
        },
        query_stats: QueryStats {
            total_queries: queries.len() as u64,
            exact_sample_hits,
            non_exact_sample_hits: (queries.len() as u64).saturating_sub(exact_sample_hits),
        },
        queries,
    })
}

fn is_exact_sample_hit(stamp_ns: i64, dataset_start_ns: i64, sample_period_ns: i64) -> bool {
    if sample_period_ns <= 0 {
        return false;
    }
    let rel = stamp_ns - dataset_start_ns;
    if rel < 0 {
        return false;
    }
    rel % sample_period_ns == 0
}

fn query_stamp_ns(qcfg: &Queries, sample_period_ns: i64, k: u64) -> i64 {
    let dt_ns = ((k as f64) * 1_000_000_000.0 / qcfg.rate_hz).round() as i64;
    let raw_stamp = qcfg.start_ns + dt_ns;
    match qcfg.query_time_mode {
        QueryTimeMode::Monotonic => raw_stamp,
        QueryTimeMode::SampleAligned => {
            let rel = (raw_stamp - qcfg.start_ns).max(0);
            let step = if sample_period_ns > 0 { sample_period_ns } else { 1 };
            let idx = rel / step;
            qcfg.start_ns + idx * step
        }
        QueryTimeMode::InterpolationOnly => {
            let rel = (raw_stamp - qcfg.start_ns).max(0);
            let step = if sample_period_ns > 0 { sample_period_ns } else { 2 };
            let idx = rel / step;
            let half = (step / 2).max(1);
            qcfg.start_ns + idx * step + half
        }
    }
}

fn resolve_sample_period_ns(graph: &TfGraph, cfg: &Config, qcfg: &Queries) -> i64 {
    if let Some(p) = qcfg.sample_period_ns {
        return p.max(1);
    }

    for edge_id in &graph.dynamic_edges {
        if let Some(spec) = &graph.dynamic_tf[edge_id.0 as usize] {
            if spec.rate_hz > 0.0 {
                return ((1_000_000_000.0 / spec.rate_hz).round() as i64).max(1);
            }
        }
    }

    if cfg.graph.dynamic_rate_min > 0.0 {
        // Static-only datasets also fall back here to preserve existing
        // `exact_sample_hit` metadata in the published benchmark artifacts.
        return ((1_000_000_000.0 / cfg.graph.dynamic_rate_min).round() as i64).max(1);
    }

    10_000_000 // 100 Hz default fallback
}

fn resolve_dynamic_safe_end_exclusive(graph: &TfGraph, cfg: &Config) -> Option<i64> {
    if graph.dynamic_edges.is_empty() {
        return None;
    }

    let start_ns = cfg.time.start_ns;
    let end_ns_exclusive = cfg.time.start_ns + cfg.time.duration_ns;
    if end_ns_exclusive <= start_ns {
        return Some(start_ns);
    }

    let mut min_last_stamp_ns: Option<i64> = None;
    let mut any_sampled_edge = false;
    for edge_id in &graph.dynamic_edges {
        let Some(spec) = &graph.dynamic_tf[edge_id.0 as usize] else {
            continue;
        };
        if spec.rate_hz <= 0.0 {
            continue;
        }
        let edge_start_ns = start_ns.saturating_add(spec.phase_offset_ns.max(0));
        if edge_start_ns >= end_ns_exclusive {
            continue;
        }
        let step_ns = ((1_000_000_000.0 / spec.rate_hz).round() as i64).max(1);
        let max_k = ((end_ns_exclusive - 1).saturating_sub(edge_start_ns)) / step_ns;
        let last_stamp_ns = edge_start_ns + max_k * step_ns;
        any_sampled_edge = true;
        min_last_stamp_ns = Some(match min_last_stamp_ns {
            Some(curr) => curr.min(last_stamp_ns),
            None => last_stamp_ns,
        });
    }

    if !any_sampled_edge {
        return Some(start_ns);
    }

    min_last_stamp_ns.map(|last| last.saturating_add(1))
}

fn realize_dynamic_edge(
    graph: &TfGraph,
    cfg: &Config,
    spec: &crate::frame::DynamicSpec,
    edge_id: u32,
    out: &mut Vec<StampedTransform>,
) {
    if spec.rate_hz <= 0.0 {
        return;
    }

    let dataset_start_ns = cfg.time.start_ns;
    let first_stamp_ns = dataset_start_ns.saturating_add(spec.phase_offset_ns.max(0));
    let end_ns_exclusive = cfg.time.start_ns + cfg.time.duration_ns;
    if first_stamp_ns >= end_ns_exclusive {
        return;
    }
    let parent = frame_name(graph, spec.parent).to_string();
    let child = frame_name(graph, spec.child).to_string();

    let mut k: u64 = 0;
    loop {
        let dt_ns = ((k as f64) * 1_000_000_000.0 / spec.rate_hz).round() as i64;
        let stamp_ns = first_stamp_ns + dt_ns;
        if stamp_ns >= end_ns_exclusive {
            break;
        }

        let t_s = (stamp_ns - dataset_start_ns) as f64 / 1_000_000_000.0;
        let (translation, rotation_xyzw) = realize_dynamic_pose(cfg, edge_id, &spec.model, t_s);

        out.push(StampedTransform {
            stamp_ns,
            edge_id,
            parent: parent.clone(),
            child: child.clone(),
            translation,
            rotation_xyzw,
        });

        k += 1;
    }
}

#[derive(Debug, Clone)]
struct PairBuckets {
    all: Vec<FramePair>,
    near: Vec<FramePair>,
    far: Vec<FramePair>,
}

fn choose_query_pair(
    pairs: &PairBuckets,
    hot_pool: &[FramePair],
    qcfg: &Queries,
    rng: &mut SmallRng,
    hot_state: &mut Option<(u32, FramePair, u32)>,
    next_hot_burst_id: &mut u32,
) -> (FramePair, QueryClass, Option<u32>) {
    let hot = qcfg.hot_weight.max(0.0);
    let cold = qcfg.cold_weight.max(0.0);
    let near = qcfg.near_weight.max(0.0);
    let far = qcfg.far_weight.max(0.0);
    let total = hot + cold + near + far;

    let class = if total <= 0.0 {
        QueryClass::Cold
    } else {
        let x = rng.random::<f64>() * total;
        if x < hot {
            QueryClass::Hot
        } else if x < hot + cold {
            QueryClass::Cold
        } else if x < hot + cold + near {
            QueryClass::Near
        } else {
            QueryClass::Far
        }
    };

    match class {
        QueryClass::Hot => {
            if let Some(pair) = choose_from(hot_pool, rng).or_else(|| choose_from(&pairs.all, rng)) {
                let run_len = rng.random_range(qcfg.hot_run_min_len..=qcfg.hot_run_max_len);
                let burst_id = *next_hot_burst_id;
                *next_hot_burst_id = next_hot_burst_id.wrapping_add(1);
                // minus one because the current query consumes the first element in the burst
                let remaining = run_len.saturating_sub(1);
                *hot_state = Some((burst_id, pair, remaining));
                (pair, QueryClass::Hot, Some(burst_id))
            } else {
                fallback_pair(pairs)
            }
        }
        QueryClass::Cold => choose_from(&pairs.all, rng)
            .map(|p| (p, QueryClass::Cold, None))
            .unwrap_or_else(|| fallback_pair(pairs)),
        QueryClass::Near => choose_from(&pairs.near, rng)
            .or_else(|| choose_from(&pairs.all, rng))
            .map(|p| (p, QueryClass::Near, None))
            .unwrap_or_else(|| fallback_pair(pairs)),
        QueryClass::Far => choose_from(&pairs.far, rng)
            .or_else(|| choose_from(&pairs.all, rng))
            .map(|p| (p, QueryClass::Far, None))
            .unwrap_or_else(|| fallback_pair(pairs)),
    }
}

fn fallback_pair(pairs: &PairBuckets) -> (FramePair, QueryClass, Option<u32>) {
    let pair = pairs.all.first().copied().unwrap_or(FramePair {
        target: FrameId(0),
        source: FrameId(0),
        hops: 0,
    });
    (pair, QueryClass::Cold, None)
}

fn choose_from(v: &[FramePair], rng: &mut SmallRng) -> Option<FramePair> {
    if v.is_empty() {
        None
    } else {
        let idx = rng.random_range(0..v.len());
        Some(v[idx])
    }
}

fn classify_frame_pairs(graph: &TfGraph, qcfg: &Queries) -> PairBuckets {
    let n = graph.tree.nodes.len();
    let mut all = Vec::with_capacity(n.saturating_mul(n.saturating_sub(1)));
    let mut near = Vec::new();
    let mut far = Vec::new();

    for ti in 0..n {
        for si in 0..n {
            if ti == si {
                continue;
            }
            let target = FrameId(ti as u32);
            let source = FrameId(si as u32);
            let hops = tree_hops(&graph.tree, target, source);
            if let Some(exact_hops) = qcfg.exact_hops {
                if hops != exact_hops {
                    continue;
                }
            }
            let pair = FramePair { target, source, hops };
            all.push(pair);

            if hops > 0 && hops <= qcfg.near_hops_max {
                near.push(pair);
            }
            if hops >= qcfg.far_hops_min {
                far.push(pair);
            }
        }
    }

    PairBuckets { all, near, far}
}

fn tree_hops(tree: &crate::tree::Tree, a: FrameId, b: FrameId) -> u32 {
    if a == b {
        return 0;
    }

    let mut x = a;
    let mut y = b;
    let mut dx = tree.node(x).depth;
    let mut dy = tree.node(y).depth;
    let mut hops = 0;

    while dx > dy {
        x = tree.node(x).parent.expect("non-root must have parent");
        dx -= 1;
        hops += 1;
    }
    while dy > dx {
        y = tree.node(y).parent.expect("non-root must have parent");
        dy -= 1;
        hops += 1;
    }
    while x != y {
        x = tree.node(x).parent.expect("non-root must have parent");
        y = tree.node(y).parent.expect("non-root must have parent");
        hops += 2;
    }
    hops
}

fn realize_dynamic_pose(
    cfg: &Config,
    edge_id: u32,
    model: &DynamicModel,
    t_s: f64,
) -> ([f64; 3], [f64; 4]) {
    match model {
        DynamicModel::Fixed { t, r } => (*t, *r),
        DynamicModel::ConstantTwist2D {
            v_m_s,
            yaw_rate_rad_s,
            base_t,
            base_yaw,
        } => {
            let translation = [
                base_t[0] + v_m_s[0] * t_s,
                base_t[1] + v_m_s[1] * t_s,
                base_t[2],
            ];
            let yaw = base_yaw + yaw_rate_rad_s * t_s;
            (translation, quat_from_rpy(0.0, 0.0, yaw))
        }
        DynamicModel::Random {} => deterministic_random_pose(cfg, edge_id, t_s),
    }
}

fn deterministic_random_pose(cfg: &Config, edge_id: u32, t_s: f64) -> ([f64; 3], [f64; 4]) {
    let tx_max = cfg.graph.translation_max[0];
    let ty_max = cfg.graph.translation_max[1];
    let tz_max = cfg.graph.translation_max[2];
    let yaw_max = cfg.graph.rotation_max[2];

    // Deterministic, smooth trajectory from edge id + seed, no extra RNG state required.
    let s = cfg.seed ^ ((edge_id as u64) << 32) ^ 0x4459_4E54_4653; // "DYNTFS"
    let unit = |n: u64| -> f64 {
        let x = mix64(s.wrapping_add(n.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
        (x as f64) / (u64::MAX as f64)
    };
    let centered = |n: u64| -> f64 { unit(n) * 2.0 - 1.0 };

    let base = [centered(1) * tx_max * 0.5, centered(2) * ty_max * 0.5, centered(3) * tz_max * 0.5];
    let amp = [
        unit(4) * tx_max * 0.2,
        unit(5) * ty_max * 0.2,
        unit(6) * tz_max * 0.2,
    ];
    let freq = [0.1 + unit(7) * 1.4, 0.1 + unit(8) * 1.4, 0.1 + unit(9) * 1.4];
    let phase = [unit(10) * std::f64::consts::TAU, unit(11) * std::f64::consts::TAU, unit(12) * std::f64::consts::TAU];

    let yaw_amp = unit(13) * yaw_max.min(std::f64::consts::PI) * 0.5;
    let yaw_freq = 0.1 + unit(14) * 1.4;
    let yaw_phase = unit(15) * std::f64::consts::TAU;

    let translation = [
        base[0] + amp[0] * (freq[0] * t_s + phase[0]).sin(),
        base[1] + amp[1] * (freq[1] * t_s + phase[1]).sin(),
        base[2] + amp[2] * (freq[2] * t_s + phase[2]).sin(),
    ];
    let yaw = yaw_amp * (yaw_freq * t_s + yaw_phase).sin();

    (translation, quat_from_rpy(0.0, 0.0, yaw))
}

fn frame_name(graph: &TfGraph, id: FrameId) -> &str {
    &graph.tree.node(id).name
}

fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

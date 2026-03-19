use rand::prelude::*;

use crate::tree::{Tree, FrameId};
use crate::config::Config;

pub type Quat = [f64; 4];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EdgeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    Static,
    Dynamic,
}

#[derive(Debug, Clone)]
pub struct Edge {
    pub id: EdgeId,
    pub parent: FrameId,
    pub child: FrameId,
    pub kind: EdgeKind,
}

#[derive(Debug, Clone)]
pub struct StaticTransform {
    pub parent: FrameId,
    pub child: FrameId,
    pub t: [f64; 3],   // meters
    pub r: Quat,
}


#[derive(Debug, Clone)]
pub struct DynamicSpec {
    pub parent: FrameId,
    pub child: FrameId,
    pub rate_hz: f64,
    pub phase_offset_ns: i64,
    pub model: DynamicModel,
}

// Only `Random` is currently emitted by the generator. The other variants are
// retained as explicit scaffolding for future config-selectable motion models.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum DynamicModel {
    Fixed { t: [f64; 3], r: Quat },

    ConstantTwist2D {
        v_m_s: [f64; 2],         // x,y
        yaw_rate_rad_s: f64,
        base_t: [f64; 3],
        base_yaw: f64,
    },

    Random{}
}

#[derive(Debug, Clone)]
pub struct TfGraph {
    pub tree: Tree,
    pub edges: Vec<Edge>,
    pub static_edges: Vec<EdgeId>,
    pub dynamic_edges: Vec<EdgeId>,

    pub static_tf: Vec<Option<StaticTransform>>,
    pub dynamic_tf: Vec<Option<DynamicSpec>>,
}

impl TfGraph {
    #[allow(dead_code)]
    pub fn edge(&self, id: EdgeId) -> &Edge {
        &self.edges[id.0 as usize]
    }


    pub fn from_tree(tree: Tree, config: &Config) -> Self{

        let mut edges = Vec::with_capacity(tree.len().saturating_sub(1));
        for node in &tree.nodes {
            if let Some(p) = node.parent {
                let id = EdgeId(edges.len() as u32);
                edges.push(Edge {
                    id,
                    parent: p,
                    child: node.id,
                    kind: EdgeKind::Dynamic,
                });
            }
        }

        let n_edges = edges.len();
        let k_static = ((config.graph.static_fraction.clamp(0.0, 1.0)) * (n_edges as f64)).round() as usize;

        let mut rng_split = SmallRng::seed_from_u64(config.seed ^ 0x5350_4C49_54); // "SPLIT"
        let mut rng_tf    = SmallRng::seed_from_u64(config.seed ^ 0x5452_414E_5346); // "TRANSF"

        let mut ids: Vec<usize> = (0..n_edges).collect();
        ids.shuffle(&mut rng_split);

        let mut static_edges: Vec<EdgeId> = Vec::with_capacity(k_static);
        let mut dynamic_edges: Vec<EdgeId> = Vec::with_capacity(n_edges - k_static);

        let mut static_tf = vec![None; n_edges];
        let mut dynamic_tf = vec![None; n_edges];


        for (rank, idx) in ids.into_iter().enumerate(){
            let edge = &mut edges[idx];
            if rank < k_static{
                edge.kind = EdgeKind::Static;
                static_edges.push(edge.id);

                static_tf[edge.id.0 as usize] = Some(gen_static_tf(edge.parent, edge.child, config, &mut rng_tf));

            } else{
                edge.kind = EdgeKind::Dynamic;
                dynamic_edges.push(edge.id);

                dynamic_tf[edge.id.0 as usize] = Some(gen_dynamic_spec(edge.parent, edge.child, config, &mut rng_tf));


            }
        }

        static_edges.sort_by_key(|id| id.0);
        dynamic_edges.sort_by_key(|id| id.0);


        TfGraph {
            tree,
            edges,
            static_edges,
            dynamic_edges,
            static_tf,
            dynamic_tf
        }

    }


}

pub fn quat_from_rpy(roll: f64, pitch: f64, yaw: f64) -> Quat {
    let (sr, cr) = (0.5 * roll).sin_cos();
    let (sp, cp) = (0.5 * pitch).sin_cos();
    let (sy, cy) = (0.5 * yaw).sin_cos();

    // q = qz(yaw) * qy(pitch) * qx(roll)
    let w = cy * cp * cr + sy * sp * sr;
    let x = cy * cp * sr - sy * sp * cr;
    let y = cy * sp * cr + sy * cp * sr;
    let z = sy * cp * cr - cy * sp * sr;

    [x, y, z, w]
}

pub fn normalize_quat(q: Quat) -> Quat {
    let n2 = q[0]*q[0] + q[1]*q[1] + q[2]*q[2] + q[3]*q[3];
    if n2 < 1e-24 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv_n = 1.0 / n2.sqrt();
    [q[0] * inv_n, q[1] * inv_n, q[2] * inv_n, q[3] * inv_n]
}

pub fn random_quat_from_rpy_bounds<R: Rng + ?Sized>(
    rng: &mut R,
    rotation_rpy_max: [f64; 3],
) -> Quat {
    let roll  = rng.random_range(-rotation_rpy_max[0]..=rotation_rpy_max[0]);
    let pitch = rng.random_range(-rotation_rpy_max[1]..=rotation_rpy_max[1]);
    let yaw   = rng.random_range(-rotation_rpy_max[2]..=rotation_rpy_max[2]);

    let q = quat_from_rpy(roll, pitch, yaw);
    normalize_quat(q)
}

fn gen_static_tf(parent: FrameId, child: FrameId, config: &Config, rng: &mut SmallRng) -> StaticTransform{
    StaticTransform {
        parent,
        child,
        t: [
            rng.random_range(-config.graph.translation_max[0]..=config.graph.translation_max[0]),
            rng.random_range(-config.graph.translation_max[1]..=config.graph.translation_max[1]),
            rng.random_range(-config.graph.translation_max[2]..=config.graph.translation_max[2]),
        ],
        r: random_quat_from_rpy_bounds(rng, config.graph.rotation_max)
    }
}



fn gen_dynamic_spec(parent: FrameId, child: FrameId, config: &Config, rng: &mut SmallRng) -> DynamicSpec{
    let rate_min = config.graph.dynamic_rate_min;
    let rate_max = config.graph.dynamic_rate_max;
    let rate_hz = if (rate_max - rate_min).abs() < f64::EPSILON {
        rate_min
    } else {
        rng.random_range(rate_min..=rate_max)
    };
    let max_phase_offset_ns = config.graph.dynamic_phase_offset_max_ns.max(0);
    let phase_offset_ns = if max_phase_offset_ns == 0 {
        0
    } else {
        rng.random_range(0..=max_phase_offset_ns)
    };

    DynamicSpec{
        parent,
        child,
        rate_hz,
        phase_offset_ns,
        model: DynamicModel::Random {  }
    }

}

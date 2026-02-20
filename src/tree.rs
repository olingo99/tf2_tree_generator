use std::collections::VecDeque;
use rand::prelude::*;
use crate::config::{self, Config};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameId(pub u32);

#[derive(Debug, Clone)]
pub struct Node {
    pub id: FrameId,
    pub name: String,
    pub parent: Option<FrameId>,     // None for root
    pub children: Vec<FrameId>,
    pub depth: u32,
}

#[derive(Debug, Clone)]
pub struct Tree {
    pub root: FrameId,
    pub nodes: Vec<Node>,            // index == FrameId.0 as usize
}

impl Tree {
    pub fn node(&self, id: FrameId) -> &Node {
        &self.nodes[id.0 as usize]
    }
    pub fn node_mut(&mut self, id: FrameId) -> &mut Node {
        &mut self.nodes[id.0 as usize]
    }
    pub fn len(&self) -> usize {
        self.nodes.len()
    }


    pub fn push_node(&mut self, name: String, parent: Option<FrameId>, depth: u32) -> FrameId {
        let id = FrameId(self.nodes.len() as u32);
        self.nodes.push(Node {
            id,
            name,
            parent,
            children: Vec::new(),
            depth,
        });
        if let Some(p) = parent {
            self.node_mut(p).children.push(id);
        }
        id
    }

    pub fn new_with_root(root_name: impl Into<String>) -> Self {
        let mut tree = Tree {
            root: FrameId(0),
            nodes: Vec::new(),
        };
        let _root = tree.push_node(root_name.into(), None, 0);
        debug_assert_eq!(tree.root, _root);
        tree
    }
}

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
pub struct TfGraph {
    pub tree: Tree,
    pub edges: Vec<Edge>,            // one per non-root node
    pub static_edges: Vec<EdgeId>,
    pub dynamic_edges: Vec<EdgeId>,
}

impl TfGraph {
    pub fn edge(&self, id: EdgeId) -> &Edge {
        &self.edges[id.0 as usize]
    }
}



pub fn build_tree(config: &Config) -> Tree{

    let mut rng = SmallRng::seed_from_u64(config.seed);
    let config = &config.graph;

    let mut tree = Tree::new_with_root(config.root.to_string());

    let mut q: VecDeque<FrameId> = VecDeque::new();
    q.push_back(tree.root);
    
    let mut next_frame_idx: usize = 0;
    let mut created: usize = 0;

    while created < config.n_frames {
    
        let Some(parent) = q.pop_front() else {
            dbg!("no parents in q");
            break;
        };

        let parent_depth = tree.node(parent).depth;
        let child_depth = parent_depth+1;

        if child_depth > config.depth {continue;}



        let remaining = config.n_frames - created;

        let mut k = match config.topology{
            config::Topology::BalancedTree => config.branching,
            config::Topology::RandomTree => rng.random_range(0..=config.branching),
        } as usize;


        if matches!(config.topology, config::Topology::RandomTree) && k == 0 && q.is_empty() && remaining > 0 {
            dbg!("add k because not enough nodes");
            k = 1;
        }

        k = k.min(remaining);



        for i in 0..=k{
            let name = format!("{}{}", config.name_prefix, next_frame_idx);
            next_frame_idx += 1;


            let child = tree.push_node(name, Some(parent), child_depth);
            q.push_back(child);

            created += 1;
            if created >= config.n_frames { dbg!("too many nodes");break;}

        }

    }
    tree
}
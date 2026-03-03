use std::collections::VecDeque;
use rand::prelude::*;
use crate::config::{Config, Graph, Topology};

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


pub fn build_tree(config: &Config) -> Tree{
    match config.graph.topology {
        Topology::BalancedTree => build_balanced_tree(&config.graph),
        Topology::RandomTree => build_random_tree_exact(&config.graph, config.seed),
    }
}

fn build_balanced_tree(config: &Graph) -> Tree {
    let mut tree = Tree::new_with_root(config.root.to_string());
    let mut q: VecDeque<FrameId> = VecDeque::new();
    q.push_back(tree.root);

    let mut next_frame_idx: usize = 0;
    let mut created: usize = 0;
    let mut skipped_due_to_depth: usize = 0;
    let mut stop_reason: Option<String> = None;

    while created < config.n_frames {
        let Some(parent) = q.pop_front() else {
            stop_reason = Some(
                "stopped early: no parent nodes left to expand (queue empty); likely depth/branching limits prevented reaching n_frames".to_string()
            );
            break;
        };

        let child_depth = tree.node(parent).depth + 1;
        if child_depth > config.depth {
            skipped_due_to_depth += 1;
            continue;
        }

        let remaining = config.n_frames - created;
        let k = (config.branching as usize).min(remaining);
        for _ in 0..k {
            let name = format!("{}{}", config.name_prefix, next_frame_idx);
            next_frame_idx += 1;
            let child = tree.push_node(name, Some(parent), child_depth);
            q.push_back(child);
            created += 1;
            if created >= config.n_frames {
                break;
            }
        }
    }

    log_tree_generation_summary(config, &tree, created, stop_reason, skipped_due_to_depth);
    tree
}

fn build_random_tree_exact(config: &Graph, seed: u64) -> Tree {
    let mut rng = SmallRng::seed_from_u64(seed);
    let mut tree = Tree::new_with_root(config.root.to_string());
    let mut expandable = Vec::<FrameId>::new();
    let mut next_frame_idx: usize = 0;
    let mut created: usize = 0;
    let mut stop_reason: Option<String> = None;

    if can_expand_node(&tree, tree.root, config) {
        expandable.push(tree.root);
    }

    while created < config.n_frames {
        if expandable.is_empty() {
            stop_reason = Some(
                "stopped early: no expandable nodes left; depth/branching constraints made n_frames infeasible".to_string(),
            );
            break;
        }

        let parent_idx = rng.random_range(0..expandable.len());
        let parent = expandable[parent_idx];
        let child_depth = tree.node(parent).depth + 1;
        let name = format!("{}{}", config.name_prefix, next_frame_idx);
        next_frame_idx += 1;
        let child = tree.push_node(name, Some(parent), child_depth);
        created += 1;

        if !can_expand_node(&tree, parent, config) {
            expandable.swap_remove(parent_idx);
        }
        if can_expand_node(&tree, child, config) {
            expandable.push(child);
        }
    }

    log_tree_generation_summary(config, &tree, created, stop_reason, 0);
    tree
}

fn can_expand_node(tree: &Tree, id: FrameId, config: &Graph) -> bool {
    let node = tree.node(id);
    node.depth < config.depth && node.children.len() < config.branching as usize
}

fn log_tree_generation_summary(
    config: &Graph,
    tree: &Tree,
    created: usize,
    stop_reason: Option<String>,
    skipped_due_to_depth: usize,
) {
    if created >= config.n_frames {
        eprintln!(
            "tree generation complete: created {} frames (target {}), total nodes including root {}",
            created,
            config.n_frames,
            tree.len()
        );
    } else {
        let reason = stop_reason.unwrap_or_else(|| "stopped for unspecified reason".to_string());
        eprintln!(
            "tree generation incomplete: {}. created {} / {} frames, total nodes including root {}, skipped_due_to_depth={}",
            reason,
            created,
            config.n_frames,
            tree.len(),
            skipped_due_to_depth
        );
    }
}

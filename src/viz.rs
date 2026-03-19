
// Usage examples:
//   println!("{}", tree.to_mermaid());
//   println!("{}", graph.to_mermaid());              // includes edge kinds
//   std::fs::write("tree.mmd", tree.to_mermaid())?;

use std::fmt::Write;

use crate::tree::{Tree};
use crate::frame::{Edge,EdgeId, EdgeKind, TfGraph};


impl Tree {

    pub fn to_mermaid(&self) -> String {
        let mut out = String::new();
        out.push_str("flowchart TD\n");


        for n in &self.nodes {
            let label = mermaid_escape_label(&n.name);
            let _ = writeln!(&mut out, "  N{}[\"{}\"]", n.id.0, label);
        }

        // Edges: parent -> child
        for n in &self.nodes {
            if let Some(p) = n.parent {
                let _ = writeln!(&mut out, "  N{} --> N{}", p.0, n.id.0);
            }
        }
        out
    }

    pub fn write_mermaid_to_file<P: AsRef<std::path::Path>>(
        &self,
        path: P,
    ) -> std::io::Result<()> {
        std::fs::write(path, self.to_mermaid())
    }
}

impl TfGraph {
    /// Mermaid including edge kind styling:
    /// - static edges: solid, thicker
    /// - dynamic edges: dashed
    pub fn to_mermaid(&self) -> String {
        let mut out = String::new();
        out.push_str("flowchart TD\n");

        for n in &self.tree.nodes {
            let label = mermaid_escape_label(&n.name);
            let _ = writeln!(&mut out, "  N{}[\"{}\"]", n.id.0, label);
        }

        let mut link_idx: usize = 0;
        for e in &self.edges {
            let arrow = match e.kind {
                EdgeKind::Static => "-->",
                EdgeKind::Dynamic => "-.->",
            };
            let _ = writeln!(&mut out, "  N{} {} N{}", e.parent.0, arrow, e.child.0);

            match e.kind {
                EdgeKind::Static => {
                    let _ = writeln!(&mut out, "  linkStyle {} stroke-width:2px;", link_idx);
                }
                EdgeKind::Dynamic => {
                }
            }

            link_idx += 1;
        }

        out.push_str("  %% Legend:\n");
        out.push_str("  %% solid/thick = static, dashed = dynamic\n");

        out
    }

    #[allow(dead_code)]
    pub fn recompute_edge_partitions(&mut self) {
        self.static_edges.clear();
        self.dynamic_edges.clear();
        for e in &self.edges {
            match e.kind {
                EdgeKind::Static => self.static_edges.push(e.id),
                EdgeKind::Dynamic => self.dynamic_edges.push(e.id),
            }
        }
        self.static_edges.sort_by_key(|id| id.0);
        self.dynamic_edges.sort_by_key(|id| id.0);
    }

    #[allow(dead_code)]
    pub fn rebuild_edges_from_tree(&mut self) {
        self.edges.clear();
        for n in &self.tree.nodes {
            if let Some(p) = n.parent {
                let id = EdgeId(self.edges.len() as u32);
                self.edges.push(Edge {
                    id,
                    parent: p,
                    child: n.id,
                    kind: EdgeKind::Dynamic,
                });
            }
        }
        self.recompute_edge_partitions();
    }

    pub fn write_mermaid_to_file<P: AsRef<std::path::Path>>(
        &self,
        path: P,
    ) -> std::io::Result<()> {
        std::fs::write(path, self.to_mermaid())
    }
}

fn mermaid_escape_label(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}
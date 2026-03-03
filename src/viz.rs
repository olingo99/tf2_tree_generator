// Add this in the same module as Tree/TfGraph (or a new `viz.rs`).
// It produces Mermaid "flowchart" diagrams.
//
// Usage examples:
//   println!("{}", tree.to_mermaid());
//   println!("{}", graph.to_mermaid());              // includes edge kinds
//   std::fs::write("tree.mmd", tree.to_mermaid())?;

use std::fmt::Write;

use crate::tree::{Tree};
use crate::frame::{Edge,EdgeId, EdgeKind, TfGraph};


impl Tree {
    /// Mermaid for the pure tree (no static/dynamic coloring).
    /// Output is a complete Mermaid block you can paste into GitHub/Markdown.
    pub fn to_mermaid(&self) -> String {
        let mut out = String::new();
        out.push_str("flowchart TD\n");

        // Declare nodes with stable internal ids (avoid issues with special chars in names).
        for n in &self.nodes {
            // Node IDs: N0, N1, ...
            // Labels: frame names (escaped)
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

    /// Write Mermaid to a file path (optional helper).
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

        // Node declarations
        for n in &self.tree.nodes {
            let label = mermaid_escape_label(&n.name);
            let _ = writeln!(&mut out, "  N{}[\"{}\"]", n.id.0, label);
        }

        // Define link styles by edge id (0-based link index in Mermaid = order of edge lines).
        // We emit edges first, then append `linkStyle i ...` lines.
        let mut link_idx: usize = 0;
        for e in &self.edges {
            let arrow = match e.kind {
                EdgeKind::Static => "-->",
                EdgeKind::Dynamic => "-.->",
            };
            let _ = writeln!(&mut out, "  N{} {} N{}", e.parent.0, arrow, e.child.0);

            // Style per edge line
            match e.kind {
                EdgeKind::Static => {
                    // thicker
                    let _ = writeln!(&mut out, "  linkStyle {} stroke-width:2px;", link_idx);
                }
                EdgeKind::Dynamic => {
                    // dashed already via arrow, but you can also set opacity etc.
                    // (Mermaid's dashed arrow does most of it)
                }
            }

            link_idx += 1;
        }

        // Optional legend (simple)
        out.push_str("  %% Legend:\n");
        out.push_str("  %% solid/thick = static, dashed = dynamic\n");

        out
    }

    /// Convenience: rebuild edges + static/dynamic lists from the current tree & edges kinds.
    /// Useful if you "alter the TfGraph" by changing kinds or reassigning splits.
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

    /// Convenience: rebuild `edges` from the current `tree` (one edge per non-root node),
    /// preserving *no* kinds (defaults everything to Dynamic).
    /// If you already have an assignment function, call it afterwards and then `recompute_edge_partitions()`.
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

/// Mermaid labels are inside ["..."] so we mainly need to escape quotes and backslashes.
/// (Mermaid isn't super strict, but this avoids breaking the diagram.)
fn mermaid_escape_label(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}
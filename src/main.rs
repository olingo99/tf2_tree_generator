mod config;
mod tree;
mod frame;
mod viz;
mod store;

use config::Config;

use crate::tree::build_tree;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cfg_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "config/config.toml".to_string());
    let cfg = Config::from_path(&cfg_path)?;
    println!("using config: {}", cfg_path);
    println!("{:#?}", cfg);
    println!("total frames (excluding root): {}", cfg.graph.n_frames);

    let tree = build_tree(&cfg);
    tree.write_mermaid_to_file("tree.mmd")?;
    let tf_graph = frame::TfGraph::from_tree(tree, &cfg);
    tf_graph.write_mermaid_to_file("tfgraph.mmd")?;
    let dataset_dir = format!("datasets/{}", cfg.meta.name);
    let dataset_path = format!("{}/{}.json", dataset_dir, cfg.meta.name);
    store::write_dataset_json(&tf_graph, &cfg, &dataset_path)?;
    println!("wrote dataset: {}", dataset_path);
    let queries_path = format!("{}/{}_queries.json", dataset_dir, cfg.meta.name);
    if store::write_query_workload_json(&tf_graph, &cfg, &queries_path)? {
        println!("wrote queries: {}", queries_path);
    } else {
        println!("query generation disabled");
    }
    Ok(())
}

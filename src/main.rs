mod config;
mod tree;
mod frame;
mod viz;
mod store;

use config::Config;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::tree::build_tree;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let input_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("config/config.toml"));

    if input_path.is_dir() {
        generate_from_config_dir(&input_path)
    } else {
        generate_from_config_path(&input_path, true)
    }
}

fn generate_from_config_dir(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let cfg_paths = collect_toml_files_recursively(dir)?;
    if cfg_paths.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no .toml config files found in {}", dir.display()),
        )
        .into());
    }

    println!(
        "found {} config(s) under {}",
        cfg_paths.len(),
        dir.display()
    );

    let mut failed: Vec<(PathBuf, String)> = Vec::new();
    for cfg_path in cfg_paths {
        println!("\n=== generating from {} ===", cfg_path.display());
        if let Err(err) = generate_from_config_path(&cfg_path, false) {
            eprintln!("generation failed for {}: {}", cfg_path.display(), err);
            failed.push((cfg_path, err.to_string()));
        }
    }

    if failed.is_empty() {
        println!("\ncompleted all configs in {}", dir.display());
        Ok(())
    } else {
        eprintln!("\n{} config(s) failed:", failed.len());
        for (path, err) in &failed {
            eprintln!("  {} -> {}", path.display(), err);
        }
        Err(io::Error::other(format!("{} config(s) failed", failed.len())).into())
    }
}

fn generate_from_config_path(
    cfg_path: &Path,
    write_root_mermaid: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = Config::from_path(cfg_path)?;
    println!("using config: {}", cfg_path.display());
    println!("{:#?}", cfg);
    println!("total frames (excluding root): {}", cfg.graph.n_frames);

    let tree = build_tree(&cfg);
    if write_root_mermaid {
        tree.write_mermaid_to_file("tree.mmd")?;
    }
    let tf_graph = frame::TfGraph::from_tree(tree, &cfg);
    if write_root_mermaid {
        tf_graph.write_mermaid_to_file("tfgraph.mmd")?;
    }

    let dataset_dir = Path::new("datasets").join(&cfg.meta.name);
    let dataset_path = dataset_dir.join(format!("{}.json", cfg.meta.name));
    store::write_dataset_json(&tf_graph, &cfg, &dataset_path)?;
    println!("wrote dataset: {}", dataset_path.display());

    let queries_path = dataset_dir.join(format!("{}_queries.json", cfg.meta.name));
    if store::write_query_workload_json(&tf_graph, &cfg, &queries_path)? {
        println!("wrote queries: {}", queries_path.display());
    } else {
        println!("query generation disabled");
    }
    Ok(())
}

fn collect_toml_files_recursively(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut stack = vec![root.to_path_buf()];
    let mut files: Vec<PathBuf> = Vec::new();

    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let path = entry.path();
            if file_type.is_dir() {
                stack.push(path);
                continue;
            }
            if file_type.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
            {
                files.push(path);
            }
        }
    }

    files.sort();
    Ok(files)
}

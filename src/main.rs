mod config;
mod tree;
mod frame;
mod viz;

use config::Config;

use crate::tree::build_tree;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = Config::from_path("config/config.toml")?;
    println!("{:#?}", cfg);
    println!("total frames (excluding root): {}", cfg.graph.n_frames);

    let tree = build_tree(&cfg);
    tree.write_mermaid_to_file("tree.mmd")?;

    Ok(())
}
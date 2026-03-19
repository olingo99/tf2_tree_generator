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

#[derive(Debug)]
struct CliOptions {
    input_path: PathBuf,
    output_dir: Option<PathBuf>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = parse_args(std::env::args().skip(1))?;
    let output_namespace = if cli.output_dir.is_some() {
        None
    } else {
        resolve_output_namespace(&cli.input_path)
    };

    if cli.input_path.is_dir() {
        generate_from_config_dir(
            &cli.input_path,
            cli.output_dir.as_deref(),
            output_namespace.as_deref(),
        )
    } else {
        generate_from_config_path(
            &cli.input_path,
            true,
            cli.output_dir.as_deref(),
            output_namespace.as_deref(),
        )
    }
}

fn generate_from_config_dir(
    dir: &Path,
    output_dir: Option<&Path>,
    output_namespace: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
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
        if let Err(err) = generate_from_config_path(&cfg_path, false, output_dir, output_namespace)
        {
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
    output_dir: Option<&Path>,
    output_namespace: Option<&str>,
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

    let dataset_root = output_dir.map(Path::to_path_buf).unwrap_or_else(|| {
        output_namespace
            .map(|ns| Path::new("datasets").join(ns))
            .unwrap_or_else(|| PathBuf::from("datasets"))
    });
    let dataset_dir = dataset_root.join(&cfg.meta.name);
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

fn parse_args<I>(args: I) -> Result<CliOptions, io::Error>
where
    I: IntoIterator<Item = String>,
{
    let mut input_path: Option<PathBuf> = None;
    let mut output_dir: Option<PathBuf> = None;

    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                std::process::exit(0);
            }
            "-o" | "--output-dir" => {
                let value = iter.next().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "--output-dir requires a path argument",
                    )
                })?;
                output_dir = Some(PathBuf::from(value));
            }
            _ if arg.starts_with("--output-dir=") => {
                let value = arg.trim_start_matches("--output-dir=");
                if value.is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "--output-dir requires a non-empty path argument",
                    ));
                }
                output_dir = Some(PathBuf::from(value));
            }
            _ if arg.starts_with('-') => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown option: {arg}"),
                ));
            }
            _ => {
                if input_path.is_some() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("unexpected extra positional argument: {arg}"),
                    ));
                }
                input_path = Some(PathBuf::from(arg));
            }
        }
    }

    Ok(CliOptions {
        input_path: input_path.unwrap_or_else(|| PathBuf::from("config/config.toml")),
        output_dir,
    })
}

fn print_usage() {
    eprintln!(
        "\
Usage:
  tf2_tree_generator [INPUT_PATH] [--output-dir PATH]

Arguments:
  INPUT_PATH          Config file or directory (default: config/config.toml)

Options:
  -o, --output-dir    Output dataset root directory. When set, overrides the
                      default derived datasets/<namespace> location.
  -h, --help          Show this help
"
    );
}

fn resolve_output_namespace(input_path: &Path) -> Option<String> {
    let raw = if input_path.is_dir() {
        input_path.file_name()
    } else {
        input_path.parent().and_then(Path::file_name)
    }?;

    let name = raw.to_str()?.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("config") {
        None
    } else {
        Some(name.to_string())
    }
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

use toml::Table;
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Debug, Deserialize)]
pub struct Config {
    pub version: String,
    pub seed: u64,
    pub meta: Meta,
    pub time: Time,
    pub graph: Graph,
}

#[derive(Debug, Deserialize)]
pub struct Meta {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Deserialize)]
pub struct Time {
    pub start_ns: i64,
    pub duration_ns: i64,
}

#[derive(Debug, Deserialize)]
pub struct Graph {
    pub root: String,
    pub name_prefix: String,
    pub n_frames: usize,
    pub static_fraction: f64,

    pub topology: Topology,
    pub branching: u32,
    pub depth: u32,
    pub max_children: u32,

    pub dynamic_rate_max: f64,
    pub dynamic_rate_min: f64,

    pub translation_max: [f64; 3],
    pub rotation_max: [f64; 3], // rpy
}

#[derive(Debug, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Topology {
    BalancedTree,
    RandomTree,
}


#[derive(thiserror::Error, Debug)]
pub enum ConfigError {
    #[error("failed to read config file: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse TOML: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("invalid config: {0}")]
    Invalid(String),
}


impl Config {
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let s = fs::read_to_string(path)?;
        let cfg: Config = toml::from_str(&s)?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if self.version.trim() != "tfbench-1" {
            return Err(ConfigError::Invalid(format!(
                "unsupported version '{}'",
                self.version
            )));
        }

        if self.time.duration_ns <= 0 {
            return Err(ConfigError::Invalid("time.duration_ns must be > 0".into()));
        }

        if self.graph.n_frames == 0 {
            return Err(ConfigError::Invalid("graph.n_frames must be > 0".into()));
        }

        if !(0.0..=1.0).contains(&self.graph.static_fraction) {
            return Err(ConfigError::Invalid(
                "graph.static_fraction must be within [0, 1]".into(),
            ));
        }

        if self.graph.dynamic_rate_min <= 0.0 || self.graph.dynamic_rate_max <= 0.0 {
            return Err(ConfigError::Invalid(
                "dynamic rates must be >= 0".into(),
            ));
        }
        if self.graph.dynamic_rate_min > self.graph.dynamic_rate_max {
            return Err(ConfigError::Invalid(
                "dynamic_rate_min must be <= dynamic_rate_max".into(),
            ));
        }

        if self.graph.branching == 0 {
            return Err(ConfigError::Invalid("graph.branching must be >= 1".into()));
        }
        if self.graph.max_children == 0 {
            return Err(ConfigError::Invalid("graph.max_children must be >= 1".into()));
        }
        if self.graph.depth == 0 {
            // you *can* allow depth=0 (only root), but it makes n_frames impossible
            return Err(ConfigError::Invalid("graph.depth must be >= 1".into()));
        }

        Ok(())
    }
}
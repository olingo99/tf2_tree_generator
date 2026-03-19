use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Debug, Deserialize)]
pub struct Config {
    pub version: String,
    pub seed: u64,
    pub meta: Meta,
    pub time: Time,
    pub graph: Graph,
    pub queries: Option<Queries>,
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

fn default_hot_set_size() -> usize {
    1
}

fn default_hot_run_len() -> u32 {
    1
}

fn default_near_hops_max() -> u32 {
    3
}

fn default_far_hops_min() -> u32 {
    8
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

    pub dynamic_rate_max: f64,
    pub dynamic_rate_min: f64,
    #[serde(default)]
    pub dynamic_phase_offset_max_ns: i64,

    pub translation_max: [f64; 3],
    pub rotation_max: [f64; 3], // rpy
}

#[derive(Debug, Deserialize)]
pub struct Queries {
    pub enabled: bool,
    pub rate_hz: f64,
    pub start_ns: i64,
    pub end_ns: i64,
    pub exact_hops: Option<u32>,
    #[serde(default)]
    pub query_time_mode: QueryTimeMode,
    pub sample_period_ns: Option<i64>,

    pub hot_weight: f64,
    pub cold_weight: f64,
    pub near_weight: f64,
    pub far_weight: f64,

    #[serde(default = "default_hot_set_size")]
    pub hot_set_size: usize,
    #[serde(default = "default_hot_run_len")]
    pub hot_run_min_len: u32,
    #[serde(default = "default_hot_run_len")]
    pub hot_run_max_len: u32,

    #[serde(default = "default_near_hops_max")]
    pub near_hops_max: u32,
    #[serde(default = "default_far_hops_min")]
    pub far_hops_min: u32,
}

#[derive(Debug, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum QueryTimeMode {
    Monotonic,
    SampleAligned,
    InterpolationOnly,
}

impl Default for QueryTimeMode {
    fn default() -> Self {
        Self::Monotonic
    }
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
                "dynamic rates must be > 0".into(),
            ));
        }
        if self.graph.dynamic_rate_min > self.graph.dynamic_rate_max {
            return Err(ConfigError::Invalid(
                "dynamic_rate_min must be <= dynamic_rate_max".into(),
            ));
        }
        if self.graph.dynamic_phase_offset_max_ns < 0 {
            return Err(ConfigError::Invalid(
                "graph.dynamic_phase_offset_max_ns must be >= 0".into(),
            ));
        }

        if self.graph.branching == 0 {
            return Err(ConfigError::Invalid("graph.branching must be >= 1".into()));
        }
        if self.graph.depth == 0 {
            // you *can* allow depth=0 (only root), but it makes n_frames impossible
            return Err(ConfigError::Invalid("graph.depth must be >= 1".into()));
        }

        if let Some(q) = &self.queries {
            if q.rate_hz <= 0.0 {
                return Err(ConfigError::Invalid("queries.rate_hz must be > 0".into()));
            }
            if q.start_ns < self.time.start_ns {
                return Err(ConfigError::Invalid(
                    "queries.start_ns must be >= time.start_ns".into(),
                ));
            }
            let dataset_end = self.time.start_ns + self.time.duration_ns;
            if q.end_ns > dataset_end {
                return Err(ConfigError::Invalid(
                    "queries.end_ns must be <= dataset end time".into(),
                ));
            }
            if q.end_ns <= q.start_ns {
                return Err(ConfigError::Invalid(
                    "queries.end_ns must be > queries.start_ns".into(),
                ));
            }
            if let Some(p) = q.sample_period_ns {
                if p <= 0 {
                    return Err(ConfigError::Invalid(
                        "queries.sample_period_ns must be > 0 when set".into(),
                    ));
                }
            }
            if let Some(h) = q.exact_hops {
                if h == 0 {
                    return Err(ConfigError::Invalid(
                        "queries.exact_hops must be >= 1 when set".into(),
                    ));
                }
            }

            let weights = [q.hot_weight, q.cold_weight, q.near_weight, q.far_weight];
            if weights.iter().any(|w| *w < 0.0) {
                return Err(ConfigError::Invalid(
                    "query weights must be >= 0".into(),
                ));
            }
            if weights.iter().copied().sum::<f64>() <= 0.0 {
                return Err(ConfigError::Invalid(
                    "at least one query weight must be > 0".into(),
                ));
            }
            if q.hot_set_size == 0 {
                return Err(ConfigError::Invalid(
                    "queries.hot_set_size must be >= 1".into(),
                ));
            }
            if q.hot_run_min_len == 0 || q.hot_run_max_len == 0 {
                return Err(ConfigError::Invalid(
                    "queries hot run lengths must be >= 1".into(),
                ));
            }
            if q.hot_run_min_len > q.hot_run_max_len {
                return Err(ConfigError::Invalid(
                    "queries.hot_run_min_len must be <= queries.hot_run_max_len".into(),
                ));
            }
            if q.near_hops_max == 0 {
                return Err(ConfigError::Invalid(
                    "queries.near_hops_max must be >= 1".into(),
                ));
            }
            if q.far_hops_min == 0 {
                return Err(ConfigError::Invalid(
                    "queries.far_hops_min must be >= 1".into(),
                ));
            }
        }

        Ok(())
    }
}

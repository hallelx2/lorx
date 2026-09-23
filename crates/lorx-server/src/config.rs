//! Configuration: built-in defaults, then an optional TOML file, then `LORX_*` environment
//! variables, then command-line flags. Later sources win.
//!
//! ```toml
//! listen = "0.0.0.0:4040"
//! data_dir = "/var/lib/lorx"
//! database_url = "postgres://lorx@localhost/lorx"   # default: SQLite inside data_dir
//! public_url = "https://lorx.example.com"
//! otlp_endpoint = "http://localhost:4317"
//! request_timeout_ms = 30000
//! [log]
//! format = "json"                                   # or "pretty"
//! filter = "info,lorx_server=debug"
//! ```
//! Nested keys use a double underscore in the environment: `LORX_LOG__FORMAT=json`.

use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
};

use figment::{
    Figment,
    providers::{Env, Format, Serialized, Toml},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Address the HTTP server binds.
    pub listen: SocketAddr,
    /// Where repositories, the SQLite database and scratch space live.
    pub data_dir: PathBuf,
    /// `sqlite://…` or `postgres://…`. Unset means SQLite at `<data_dir>/lorx.db`.
    pub database_url: Option<String>,
    /// The URL people reach this server at, used in links and emails.
    pub public_url: Option<String>,
    /// OTLP gRPC endpoint for traces. Unset means no export.
    pub otlp_endpoint: Option<String>,
    /// Upper bound for one JSON API request under `/api/v1`, in milliseconds. Git transfers and
    /// event streams are mounted outside `/api/v1` and are exempt.
    pub request_timeout_ms: u64,
    pub log: LogConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LogConfig {
    pub format: LogFormat,
    /// A `tracing` filter directive, e.g. `info,lorx_server=debug`.
    pub filter: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    Pretty,
    Json,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            // bit's default host is http://localhost:4040
            listen: SocketAddr::from(([127, 0, 0, 1], 4040)),
            data_dir: PathBuf::from("data"),
            database_url: None,
            public_url: None,
            otlp_endpoint: None,
            request_timeout_ms: 30_000,
            log: LogConfig::default(),
        }
    }
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            format: LogFormat::Pretty,
            filter: "info".into(),
        }
    }
}

impl Config {
    /// Defaults, then `file` (if given), then `LORX_*` variables.
    pub fn load(file: Option<&Path>) -> Result<Self, Box<figment::Error>> {
        let mut fig = Figment::from(Serialized::defaults(Config::default()));
        if let Some(file) = file {
            fig = fig.merge(Toml::file_exact(file));
        }
        fig.merge(Env::prefixed("LORX_").split("__"))
            .extract()
            .map_err(Box::new)
    }

    /// The database to use: the configured URL, or SQLite inside the data directory.
    pub fn database_url(&self) -> String {
        match &self.database_url {
            Some(url) => url.clone(),
            None => format!(
                "sqlite://{}?mode=rwc",
                self.data_dir.join("lorx.db").display()
            ),
        }
    }
}

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct Config {
    pub repositories: Vec<String>,
}

pub fn load_config(custom_path: Option<String>) -> Result<Config> {
    let config_path = match custom_path {
        Some(p) => std::path::PathBuf::from(p),
        None => {
            let mut p = dirs::config_dir().context("Could not find config directory")?;
            p.push("gitsync");
            p.push("config.yaml");
            p
        }
    };

    let file_contents = std::fs::read_to_string(&config_path)
        .context(format!("Failed to read config file at {:?}", config_path))?;

    let config: Config =
        serde_yaml::from_str(&file_contents).context("Failed to parse YAML config")?;

    Ok(config)
}

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];

    pub fn label(self) -> &'static str {
        match self {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
        }
    }
}

/// When the cursor stays at `edge` for `dwell_ms`, switch `devices` to `channel`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Rule {
    pub edge: Edge,
    pub dwell_ms: u32,
    /// 1-based Easy-Switch channel.
    pub channel: u8,
    /// Device names, as the devices report them.
    pub devices: Vec<String>,
}

impl Default for Rule {
    fn default() -> Self {
        Rule {
            edge: Edge::Right,
            dwell_ms: 300,
            channel: 2,
            devices: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    /// Names for Easy-Switch channels 1, 2 and 3.
    pub computers: Vec<String>,
    pub rules: Vec<Rule>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            enabled: true,
            computers: (1..=3).map(|i| format!("Computer {i}")).collect(),
            rules: Vec::new(),
        }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("edgehop").join("config.json"))
    }

    /// Load the saved config. The flag says whether a saved config existed.
    pub fn load() -> (Config, bool) {
        let saved = Self::path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<Config>(&s).ok());
        match saved {
            Some(mut c) => {
                c.computers.resize_with(3, String::new);
                (c, true)
            }
            None => (Config::default(), false),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path().context("no config folder on this system")?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        fs::write(&path, serde_json::to_string_pretty(self)?)
            .with_context(|| format!("writing {}", path.display()))
    }

    pub fn computer_name(&self, channel: u8) -> String {
        match self.computers.get(channel as usize - 1) {
            Some(name) if !name.trim().is_empty() => name.trim().to_string(),
            _ => format!("Computer {channel}"),
        }
    }
}

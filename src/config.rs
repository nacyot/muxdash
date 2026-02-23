use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryConfig {
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub separator: String,
    pub refresh_interval_ms: u64,
    #[serde(default)]
    pub categories: HashMap<String, CategoryConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            separator: "-".to_string(),
            refresh_interval_ms: 2000,
            categories: HashMap::new(),
        }
    }
}

impl Config {
    pub fn config_dir() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("muxdash"))
    }

    pub fn default_path() -> Option<PathBuf> {
        Self::config_dir().map(|d| d.join("config.toml"))
    }

    pub fn load(path: Option<&str>) -> Self {
        let config_path = match path {
            Some(p) => PathBuf::from(p),
            None => match Self::default_path() {
                Some(p) => p,
                None => return Self::default(),
            },
        };

        match fs::read_to_string(&config_path) {
            Ok(content) => toml::from_str(&content).unwrap_or_else(|e| {
                eprintln!("Warning: failed to parse config: {e}");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn init_default_config() -> Result<PathBuf, String> {
        let dir = Self::config_dir().ok_or("Could not determine config directory")?;
        fs::create_dir_all(&dir).map_err(|e| format!("Failed to create config dir: {e}"))?;

        let path = dir.join("config.toml");
        if path.exists() {
            return Err(format!("Config already exists: {}", path.display()));
        }

        let default_content = r#"# muxdash configuration

# Category separator - session names are split on first occurrence
# e.g. "bookalpi-hello-world" with separator "-" → category "bookalpi"
separator = "-"

# Session list refresh interval in milliseconds
refresh_interval_ms = 2000

# Category definitions (optional, auto-detected if omitted)
# [categories.bookalpi]
# label = "Bookalpi"
#
# [categories.homelab]
# label = "HomeLab"
"#;

        fs::write(&path, default_content)
            .map_err(|e| format!("Failed to write config: {e}"))?;
        Ok(path)
    }

    pub fn category_label(&self, key: &str) -> String {
        self.categories
            .get(key)
            .map(|c| c.label.clone())
            .unwrap_or_else(|| {
                let mut chars = key.chars();
                match chars.next() {
                    None => "Other".to_string(),
                    Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert_eq!(config.separator, "-");
        assert_eq!(config.refresh_interval_ms, 2000);
        assert!(config.categories.is_empty());
    }

    #[test]
    fn test_parse_toml() {
        let toml_str = r#"
separator = "_"
refresh_interval_ms = 1000

[categories.bookalpi]
label = "Bookalpi Projects"

[categories.homelab]
label = "HomeLab"
"#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(config.separator, "_");
        assert_eq!(config.refresh_interval_ms, 1000);
        assert_eq!(config.categories.len(), 2);
        assert_eq!(
            config.categories["bookalpi"].label,
            "Bookalpi Projects"
        );
    }

    #[test]
    fn test_partial_config_uses_defaults() {
        let toml_str = r#"separator = "/""#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(config.separator, "/");
        assert_eq!(config.refresh_interval_ms, 2000); // default
    }

    #[test]
    fn test_category_label_registered() {
        let mut config = Config::default();
        config.categories.insert(
            "bookalpi".to_string(),
            CategoryConfig {
                label: "Bookalpi".to_string(),
            },
        );
        assert_eq!(config.category_label("bookalpi"), "Bookalpi");
    }

    #[test]
    fn test_category_label_unregistered_capitalizes() {
        let config = Config::default();
        assert_eq!(config.category_label("homelab"), "Homelab");
        assert_eq!(config.category_label("vibe"), "Vibe");
    }

    #[test]
    fn test_category_label_empty_key() {
        let config = Config::default();
        assert_eq!(config.category_label(""), "Other");
    }

    #[test]
    fn test_load_missing_file_returns_default() {
        let config = Config::load(Some("/nonexistent/path/config.toml"));
        assert_eq!(config.separator, "-");
    }

    #[test]
    fn test_init_and_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let default_content = r#"separator = "-"
refresh_interval_ms = 2000
"#;
        fs::write(&path, default_content).unwrap();
        let config = Config::load(Some(path.to_str().unwrap()));
        assert_eq!(config.separator, "-");
        assert_eq!(config.refresh_interval_ms, 2000);
    }
}

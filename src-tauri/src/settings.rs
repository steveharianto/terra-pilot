use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            model: "qwen2.5:3b".to_string(),
            api_key: String::new(),
        }
    }
}

pub fn settings_path() -> Result<PathBuf, String> {
    let local = dirs::data_local_dir()
        .ok_or_else(|| "Could not locate %LOCALAPPDATA% directory.".to_string())?;
    Ok(local.join("terra-pilot").join("settings.json"))
}

pub fn load_settings() -> Settings {
    let Ok(path) = settings_path() else {
        return Settings::default();
    };
    let Ok(text) = fs::read_to_string(path) else {
        return Settings::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_settings(mut settings: Settings) -> Result<Settings, String> {
    settings.base_url = settings.base_url.trim().trim_end_matches('/').to_string();
    settings.model = settings.model.trim().to_string();
    settings.api_key = settings.api_key.trim().to_string();

    if settings.base_url.is_empty() {
        return Err("Base URL cannot be empty.".to_string());
    }
    if settings.model.is_empty() {
        return Err("Model name cannot be empty.".to_string());
    }

    let path = settings_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create settings directory: {e}"))?;
    }
    let json = serde_json::to_string_pretty(&settings)
        .map_err(|e| format!("Failed to serialize settings: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write settings: {e}"))?;
    Ok(settings)
}

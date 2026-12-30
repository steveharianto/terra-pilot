use crate::local_llm::{LOCAL_LLM_BASE_URL, LOCAL_MODEL_ID};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const SETTINGS_SCHEMA_VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    #[serde(default)]
    pub schema_version: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_url: LOCAL_LLM_BASE_URL.to_string(),
            model: LOCAL_MODEL_ID.to_string(),
            api_key: String::new(),
            schema_version: SETTINGS_SCHEMA_VERSION,
        }
    }
}

pub fn settings_path() -> Result<PathBuf, String> {
    let local = dirs::data_local_dir()
        .ok_or_else(|| "Could not locate %LOCALAPPDATA% directory.".to_string())?;
    Ok(local.join("terra-pilot").join("settings.json"))
}

pub fn migrate_settings(s: Settings) -> (Settings, bool) {
    let base = s.base_url.trim_end_matches('/');
    let model = s.model.trim();
    let no_key = s.api_key.trim().is_empty();

    if s.schema_version < SETTINGS_SCHEMA_VERSION && no_key {
        let is_v1_ollama = base == "http://127.0.0.1:11434/v1" && model == "qwen2.5:3b";
        let is_v2_builtin =
            base == "http://127.0.0.1:11435/v1" && model == "qwen2.5-3b-instruct";
        if is_v1_ollama || is_v2_builtin {
            return (Settings::default(), true);
        }
    }
    (s, false)
}

pub fn load_settings() -> Settings {
    let Ok(path) = settings_path() else {
        return Settings::default();
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return Settings::default();
    };
    let parsed: Settings = serde_json::from_str(&text).unwrap_or_default();
    let (migrated, changed) = migrate_settings(parsed);
    if changed {
        let _ = save_settings(migrated.clone());
    }
    migrated
}

pub fn save_settings(mut settings: Settings) -> Result<Settings, String> {
    settings.base_url = settings.base_url.trim().trim_end_matches('/').to_string();
    settings.model = settings.model.trim().to_string();
    settings.api_key = settings.api_key.trim().to_string();
    settings.schema_version = SETTINGS_SCHEMA_VERSION;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_v1_default_ollama_to_builtin_local() {
        let old = Settings {
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            model: "qwen2.5:3b".to_string(),
            api_key: String::new(),
            schema_version: 0,
        };
        let (next, changed) = migrate_settings(old);
        assert!(changed);
        assert_eq!(next.base_url, LOCAL_LLM_BASE_URL);
        assert_eq!(next.model, LOCAL_MODEL_ID);
        assert_eq!(next.schema_version, SETTINGS_SCHEMA_VERSION);
    }

    #[test]
    fn migrates_v2_builtin_3b_to_1_5b() {
        let v2 = Settings {
            base_url: "http://127.0.0.1:11435/v1".to_string(),
            model: "qwen2.5-3b-instruct".to_string(),
            api_key: String::new(),
            schema_version: 2,
        };
        let (next, changed) = migrate_settings(v2);
        assert!(changed);
        assert_eq!(next.base_url, LOCAL_LLM_BASE_URL);
        assert_eq!(next.model, LOCAL_MODEL_ID);
        assert_eq!(next.schema_version, SETTINGS_SCHEMA_VERSION);
    }

    #[test]
    fn preserves_custom_openrouter_settings() {
        let custom = Settings {
            base_url: "https://openrouter.ai/api/v1".to_string(),
            model: "openrouter/free".to_string(),
            api_key: "sk-test-key".to_string(),
            schema_version: 0,
        };
        let (next, changed) = migrate_settings(custom);
        assert!(!changed);
        assert_eq!(next.base_url, "https://openrouter.ai/api/v1");
        assert_eq!(next.model, "openrouter/free");
        assert_eq!(next.api_key, "sk-test-key");
    }
}

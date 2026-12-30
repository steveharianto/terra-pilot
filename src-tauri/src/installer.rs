use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

pub const MOD_NAME: &str = "TerraMcpBridge";
pub const MOD_FILE_NAME: &str = "TerraMcpBridge.tmod";
pub const MOD_BYTES: &[u8] = include_bytes!("../resources/TerraMcpBridge.tmod");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInstallStatus {
    pub mods_dir: String,
    pub installed: bool,
    pub enabled: bool,
    pub installed_size: Option<u64>,
    pub bundled_size: u64,
    pub up_to_date: bool,
}

pub fn default_mods_dir() -> Result<PathBuf, String> {
    let docs = dirs::document_dir()
        .ok_or_else(|| "Could not locate your Documents directory.".to_string())?;
    Ok(docs
        .join("My Games")
        .join("Terraria")
        .join("tModLoader")
        .join("Mods"))
}

pub fn merge_enabled_json(existing: Option<&str>, mod_name: &str) -> Result<String, String> {
    let mut list: Vec<String> = match existing {
        Some(raw) if !raw.trim().is_empty() => {
            let trimmed = raw.trim_start_matches('\u{feff}');
            let parsed: Value = serde_json::from_str(trimmed)
                .map_err(|e| format!("Invalid enabled.json format: {e}"))?;
            let arr = parsed
                .as_array()
                .ok_or_else(|| "enabled.json must be a JSON array of mod names.".to_string())?;
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        }
        _ => Vec::new(),
    };

    if !list.iter().any(|m| m.eq_ignore_ascii_case(mod_name)) {
        list.push(mod_name.to_string());
    }

    serde_json::to_string_pretty(&list)
        .map(|mut s| {
            s.push('\n');
            s
        })
        .map_err(|e| format!("Failed to serialize enabled.json: {e}"))
}

fn is_mod_enabled(enabled_path: &PathBuf, mod_name: &str) -> bool {
    let Ok(raw) = fs::read_to_string(enabled_path) else {
        return false;
    };
    let trimmed = raw.trim_start_matches('\u{feff}');
    let Ok(Value::Array(arr)) = serde_json::from_str(trimmed) else {
        return false;
    };
    arr.iter()
        .filter_map(|v| v.as_str())
        .any(|m| m.eq_ignore_ascii_case(mod_name))
}

pub fn get_mod_status() -> Result<ModInstallStatus, String> {
    let dir = default_mods_dir()?;
    let mod_path = dir.join(MOD_FILE_NAME);
    let enabled_path = dir.join("enabled.json");

    let bundled_size = MOD_BYTES.len() as u64;
    let installed_bytes = fs::read(&mod_path).ok();
    let installed = installed_bytes.is_some();
    let installed_size = installed_bytes.as_ref().map(|b| b.len() as u64);
    let up_to_date = installed_bytes
        .as_deref()
        .map(|b| b == MOD_BYTES)
        .unwrap_or(false);
    let enabled = is_mod_enabled(&enabled_path, MOD_NAME);

    Ok(ModInstallStatus {
        mods_dir: dir.display().to_string(),
        installed,
        enabled,
        installed_size,
        bundled_size,
        up_to_date,
    })
}

pub fn install_bridge_mod() -> Result<ModInstallStatus, String> {
    let dir = default_mods_dir()?;
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create Mods directory {}: {e}", dir.display()))?;

    let mod_path = dir.join(MOD_FILE_NAME);
    fs::write(&mod_path, MOD_BYTES)
        .map_err(|e| format!("Failed to write {}: {e}", mod_path.display()))?;

    let enabled_path = dir.join("enabled.json");
    let existing = fs::read_to_string(&enabled_path).ok();
    let merged = merge_enabled_json(existing.as_deref(), MOD_NAME)?;
    fs::write(&enabled_path, merged)
        .map_err(|e| format!("Failed to update {}: {e}", enabled_path.display()))?;

    get_mod_status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_adds_mod_to_empty_or_existing_without_duplicating() {
        let from_empty = merge_enabled_json(None, "TerraMcpBridge").unwrap();
        let parsed: Vec<String> = serde_json::from_str(&from_empty).unwrap();
        assert_eq!(parsed, vec!["TerraMcpBridge"]);

        let existing = r#"["CalamityMod", "MagicStorage"]"#;
        let updated = merge_enabled_json(Some(existing), "TerraMcpBridge").unwrap();
        let parsed2: Vec<String> = serde_json::from_str(&updated).unwrap();
        assert_eq!(parsed2, vec!["CalamityMod", "MagicStorage", "TerraMcpBridge"]);

        let deduped = merge_enabled_json(Some(&updated), "terramcpbridge").unwrap();
        let parsed3: Vec<String> = serde_json::from_str(&deduped).unwrap();
        assert_eq!(parsed3, vec!["CalamityMod", "MagicStorage", "TerraMcpBridge"]);
    }

    #[test]
    fn merge_handles_utf8_bom_and_rejects_bad_json() {
        let with_bom = "\u{feff}[\"CalamityMod\"]";
        let updated = merge_enabled_json(Some(with_bom), "TerraMcpBridge").unwrap();
        let parsed: Vec<String> = serde_json::from_str(&updated).unwrap();
        assert_eq!(parsed, vec!["CalamityMod", "TerraMcpBridge"]);

        assert!(merge_enabled_json(Some("{\"not\":\"array\"}"), "TerraMcpBridge").is_err());
        assert!(merge_enabled_json(Some("{broken"), "TerraMcpBridge").is_err());
    }
}

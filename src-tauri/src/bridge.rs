use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeConfig {
    url: String,
    token: String,
    #[serde(default)]
    world_name: Option<String>,
    #[serde(default)]
    mod_version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub connected: bool,
    pub world_name: Option<String>,
    pub mod_version: Option<String>,
    pub url: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BridgeResponse {
    pub status: u16,
    pub body: Value,
}

fn bridge_config_path() -> Result<PathBuf, String> {
    let local = dirs::data_local_dir()
        .ok_or_else(|| "Could not locate %LOCALAPPDATA% directory.".to_string())?;
    Ok(local.join("terra-mcp").join("bridge.json"))
}

fn load_config() -> Result<BridgeConfig, String> {
    let path = bridge_config_path()?;
    if !path.exists() {
        return Err(
            "tModLoader bridge not running. Install and enable TerraMcpBridge, launch tModLoader, and load a world."
                .to_string(),
        );
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    let cfg: BridgeConfig = serde_json::from_str(&text)
        .map_err(|e| format!("Invalid bridge config at {}: {e}", path.display()))?;

    if !cfg.url.starts_with("http://127.0.0.1:") {
        return Err(format!(
            "Bridge URL must bind to http://127.0.0.1:<port> (got '{}').",
            cfg.url
        ));
    }
    Ok(cfg)
}

fn build_client(timeout_secs: u64) -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {e}"))
}

pub async fn ping() -> BridgeStatus {
    let cfg = match load_config() {
        Ok(c) => c,
        Err(error) => {
            return BridgeStatus {
                connected: false,
                world_name: None,
                mod_version: None,
                url: None,
                error: Some(error),
            };
        }
    };

    let url = cfg.url.clone();
    match request_with_config(&cfg, "GET", "/ping", None, 3).await {
        Ok(resp) if resp.status == 200 => {
            let world_name = resp
                .body
                .get("worldName")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or(cfg.world_name);
            let mod_version = resp
                .body
                .get("modVersion")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or(cfg.mod_version);
            BridgeStatus {
                connected: true,
                world_name,
                mod_version,
                url: Some(url),
                error: None,
            }
        }
        Ok(resp) => BridgeStatus {
            connected: false,
            world_name: None,
            mod_version: None,
            url: Some(url),
            error: Some(format!("Bridge returned HTTP {}", resp.status)),
        },
        Err(error) => BridgeStatus {
            connected: false,
            world_name: None,
            mod_version: None,
            url: Some(url),
            error: Some(error),
        },
    }
}

pub async fn call_bridge(
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<BridgeResponse, String> {
    let cfg = load_config()?;
    request_with_config(&cfg, method, path, body, 15).await
}

async fn request_with_config(
    cfg: &BridgeConfig,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout_secs: u64,
) -> Result<BridgeResponse, String> {
    let client = build_client(timeout_secs)?;
    let full_url = format!("{}{}", cfg.url.trim_end_matches('/'), path);

    let mut req = match method {
        "GET" => client.get(&full_url),
        "POST" => client.post(&full_url),
        other => return Err(format!("Unsupported HTTP method: {other}")),
    };

    req = req.header("X-Terra-Token", &cfg.token);
    if let Some(payload) = body {
        req = req.json(payload);
    }

    let resp = req.send().await.map_err(|e| {
        format!(
            "Could not reach TerraMcpBridge at {} ({e}). Ensure tModLoader is open with a world loaded.",
            cfg.url
        )
    })?;

    let status = resp.status().as_u16();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Failed reading bridge response: {e}"))?;

    let parsed: Value = serde_json::from_str(&text)
        .unwrap_or_else(|_| serde_json::json!({ "raw": text }));

    Ok(BridgeResponse {
        status,
        body: parsed,
    })
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

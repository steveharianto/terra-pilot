pub mod bridge;
pub mod installer;
pub mod llm;
pub mod local_llm;
pub mod router;
pub mod settings;
pub mod tools;

use bridge::{call_bridge, BridgeStatus};
use installer::ModInstallStatus;
use llm::{ChatMessage, ChatResponse};
use local_llm::{LocalLlmManager, LocalLlmStatus};
use serde_json::{json, Value};
use settings::Settings;
use tauri::{AppHandle, Manager, RunEvent, State};

#[tauri::command]
async fn get_bridge_status() -> BridgeStatus {
    bridge::ping().await
}

#[tauri::command]
fn get_mod_status() -> Result<ModInstallStatus, String> {
    installer::get_mod_status()
}

#[tauri::command]
fn install_bridge_mod() -> Result<ModInstallStatus, String> {
    installer::install_bridge_mod()
}

#[tauri::command]
fn get_settings() -> Settings {
    settings::load_settings()
}

#[tauri::command]
fn save_settings(new_settings: Settings) -> Result<Settings, String> {
    settings::save_settings(new_settings)
}

#[tauri::command]
fn get_local_llm_status(app: AppHandle, state: State<'_, LocalLlmManager>) -> LocalLlmStatus {
    state.get_status(&app)
}

#[tauri::command]
async fn ensure_local_llm(
    app: AppHandle,
    state: State<'_, LocalLlmManager>,
) -> Result<LocalLlmStatus, String> {
    state.ensure_ready(app).await
}

#[tauri::command]
fn cancel_local_llm_download(state: State<'_, LocalLlmManager>) {
    state.cancel_download();
}

#[tauri::command]
async fn test_llm_connection(target: Settings) -> Result<String, String> {
    llm::test_connection(&target).await
}

#[tauri::command]
async fn send_chat(messages: Vec<ChatMessage>) -> Result<ChatResponse, String> {
    let current = settings::load_settings();
    llm::run_chat(&current, messages).await
}

/// Only the UI confirmation button invokes this command; LLM calls can never send confirm=true.
#[tauri::command]
async fn confirm_build_arena(payload: Value) -> Result<Value, String> {
    let mut map = payload.as_object().cloned().unwrap_or_default();
    map.remove("force");
    map.insert("confirm".to_string(), Value::Bool(true));
    map.insert("relativeToPlayer".to_string(), Value::Bool(false));

    let resp = call_bridge("POST", "/world/build-arena", Some(&Value::Object(map))).await?;
    if resp.status == 200 {
        Ok(resp.body)
    } else {
        Err(format!(
            "Failed to build arena (HTTP {}): {}",
            resp.status, resp.body
        ))
    }
}

#[tauri::command]
async fn quick_teleport(x: i32, y: i32) -> Result<Value, String> {
    let payload = json!({ "x": x, "y": y, "relativeToPlayer": false });
    let resp = call_bridge("POST", "/player/teleport", Some(&payload)).await?;
    if resp.status == 200 {
        Ok(resp.body)
    } else {
        Err(format!("Teleport failed (HTTP {}): {}", resp.status, resp.body))
    }
}

#[tauri::command]
async fn quick_undo() -> Result<Value, String> {
    let resp = call_bridge("POST", "/world/undo", Some(&json!({}))).await?;
    if resp.status == 200 {
        Ok(resp.body)
    } else {
        Err(format!("Undo failed (HTTP {}): {}", resp.status, resp.body))
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(LocalLlmManager::new())
        .invoke_handler(tauri::generate_handler![
            get_bridge_status,
            get_mod_status,
            install_bridge_mod,
            get_settings,
            save_settings,
            get_local_llm_status,
            ensure_local_llm,
            cancel_local_llm_download,
            test_llm_connection,
            send_chat,
            confirm_build_arena,
            quick_teleport,
            quick_undo,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Terra Pilot");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            app_handle.state::<LocalLlmManager>().shutdown();
        }
    });
}

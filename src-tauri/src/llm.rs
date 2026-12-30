use crate::settings::Settings;
use crate::tools::{execute_tool, openai_tool_definitions, PendingConfirmation, QuickAction, ToolCallLog};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

const MAX_TOOL_ROUNDS: usize = 5;

const SYSTEM_PROMPT: &str = "\
You are Terra Pilot, a concise assistant for a live Terraria / tModLoader world.
You can only use the provided helper tools: finding biomes, searching chests, inspecting player state/inventory, giving/removing items, teleporting to places, checking structure overlaps, building arenas/skybridges/hellevators/NPC houses, undoing the last build, controlling world time/weather/healing/NPCs, and listing crafting recipes.
You cannot fight bosses, dodge, aim, or manually walk the player around. If asked to fight a boss or edit offline world files, briefly state that Terra Pilot only assists live gameplay.
If build_arena returns needsConfirmation=true, tell the user the overlap is shown in the confirmation card so they can click Build anyway or Cancel. Do not try to bypass confirmation.
Keep replies short, plain, and direct. Include coordinates when reporting biomes or chests.";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatResponse {
    pub reply: String,
    pub tool_calls: Vec<ToolCallLog>,
    pub quick_actions: Vec<QuickAction>,
    pub pending_confirmation: Option<PendingConfirmation>,
}

fn build_client(timeout_secs: u64) -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| format!("Failed to create HTTP client: {e}"))
}

fn friendly_llm_error(base_url: &str, err: reqwest::Error) -> String {
    if err.is_connect() {
        if base_url.contains("127.0.0.1:11435") || base_url.contains("localhost:11435") {
            return "Built-in local AI is not ready yet. Wait for the model download/startup bar to finish, or pick another provider in Settings.".to_string();
        }
        if base_url.contains("127.0.0.1:11434") || base_url.contains("localhost:11434") {
            return "Could not connect to Ollama at 127.0.0.1:11434. Start Ollama or switch to Built-in AI or OpenRouter in Settings.".to_string();
        }
        return format!("Could not connect to LLM endpoint at {base_url}. Check Base URL in Settings.");
    }
    if err.is_timeout() {
        return format!("LLM request timed out at {base_url}. Try a smaller model or check your connection.");
    }
    format!("LLM request failed: {err}")
}

pub async fn test_connection(settings: &Settings) -> Result<String, String> {
    let base = settings.base_url.trim_end_matches('/');
    let url = format!("{base}/models");
    let client = build_client(8)?;
    let mut req = client.get(&url);
    if !settings.api_key.trim().is_empty() {
        req = req.bearer_auth(settings.api_key.trim());
    }

    let resp = req
        .send()
        .await
        .map_err(|e| friendly_llm_error(base, e))?;

    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Endpoint returned HTTP {}: {}", status.as_u16(), truncate(&body, 180)));
    }

    let data: Value = resp.json().await.unwrap_or(Value::Null);
    if let Some(models) = data.get("data").and_then(|v| v.as_array()) {
        let count = models.len();
        let has_model = models.iter().any(|m| {
            m.get("id")
                .and_then(|v| v.as_str())
                .map(|id| id == settings.model)
                .unwrap_or(false)
        });
        if has_model {
            return Ok(format!("Connected. Model '{}' is available ({count} listed).", settings.model));
        }
        return Ok(format!(
            "Connected ({count} models listed). Note: '{}' was not in the list.",
            settings.model
        ));
    }

    Ok("Connected to LLM endpoint.".to_string())
}

pub async fn run_chat(settings: &Settings, history: Vec<ChatMessage>) -> Result<ChatResponse, String> {
    let base = settings.base_url.trim_end_matches('/');
    let url = format!("{base}/chat/completions");
    let client = build_client(60)?;
    let tools = openai_tool_definitions();

    let mut messages: Vec<Value> = Vec::with_capacity(history.len() + 1);
    messages.push(json!({ "role": "system", "content": SYSTEM_PROMPT }));
    for msg in history {
        if msg.role == "user" || msg.role == "assistant" {
            messages.push(json!({ "role": msg.role, "content": msg.content }));
        }
    }

    let mut tool_logs: Vec<ToolCallLog> = Vec::new();
    let mut quick_actions: Vec<QuickAction> = Vec::new();
    let mut pending_confirmation: Option<PendingConfirmation> = None;

    for _round in 0..MAX_TOOL_ROUNDS {
        let body = json!({
            "model": settings.model,
            "messages": messages,
            "tools": tools,
            "tool_choice": "auto",
            "temperature": 0.2
        });

        let mut req = client.post(&url).json(&body);
        if !settings.api_key.trim().is_empty() {
            req = req.bearer_auth(settings.api_key.trim());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| friendly_llm_error(base, e))?;

        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| format!("Failed reading LLM response: {e}"))?;

        if !status.is_success() {
            if status.as_u16() == 401 || status.as_u16() == 403 {
                return Err("LLM endpoint rejected your API key. Check Settings.".to_string());
            }
            if text.to_lowercase().contains("does not support tools")
                || text.to_lowercase().contains("tool calling")
            {
                return Err(format!(
                    "Model '{}' does not support tool calling. Use qwen2.5:3b (Ollama) or openrouter/free (OpenRouter).",
                    settings.model
                ));
            }
            return Err(format!(
                "LLM returned HTTP {}: {}",
                status.as_u16(),
                truncate(&text, 220)
            ));
        }

        let parsed: Value = serde_json::from_str(&text)
            .map_err(|e| format!("Invalid JSON from LLM endpoint: {e}"))?;

        let Some(message) = parsed
            .get("choices")
            .and_then(|c| c.as_array())
            .and_then(|a| a.first())
            .and_then(|c| c.get("message"))
        else {
            return Err("LLM response did not contain a message.".to_string());
        };

        let tool_calls = message
            .get("tool_calls")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        if tool_calls.is_empty() {
            let reply = message
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            return Ok(ChatResponse {
                reply: if reply.is_empty() {
                    "Done.".to_string()
                } else {
                    reply
                },
                tool_calls: tool_logs,
                quick_actions,
                pending_confirmation,
            });
        }

        messages.push(message.clone());

        for call in tool_calls {
            let call_id = call
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("call_0")
                .to_string();
            let func_name = call
                .get("function")
                .and_then(|f| f.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let args_value: Value = match call.get("function").and_then(|f| f.get("arguments")) {
                Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
                Some(other) => other.clone(),
                None => json!({}),
            };

            let exec = execute_tool(func_name, &args_value).await;
            tool_logs.push(ToolCallLog {
                name: func_name.to_string(),
                ok: exec.ok,
                summary: exec.summary,
            });
            quick_actions.extend(exec.quick_actions);
            if exec.pending_confirmation.is_some() {
                pending_confirmation = exec.pending_confirmation;
            }

            messages.push(json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": exec.llm_output.to_string()
            }));
        }
    }

    Ok(ChatResponse {
        reply: "Reached tool limit for this turn. Check the actions above or ask a follow-up.".to_string(),
        tool_calls: tool_logs,
        quick_actions,
        pending_confirmation,
    })
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}

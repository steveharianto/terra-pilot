use crate::local_llm::{LOCAL_LLM_BASE_URL, LOCAL_MODEL_ID};
use crate::router::{is_multi_step_prompt, try_fast_route};
use crate::settings::Settings;
use crate::tools::{
    compact_tool_output_for_llm, execute_tool, openai_tool_definitions, PendingConfirmation,
    QuickAction, ToolCallLog,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

const MAX_TOOL_ROUNDS: usize = 5;

const SYSTEM_PROMPT: &str = "\
You are Terra Pilot, a concise helper for a live Terraria / tModLoader world.
Use the provided tools for biomes, chests, player state/inventory, items, teleport, builds, undo, world control, and recipes.
No boss combat AI, player movement, or offline world edits.
If build_arena returns needsConfirmation=true, tell the user to click Build anyway or Cancel in the UI card.
Keep replies brief and include coordinates.";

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

pub fn is_local_url(base_url: &str) -> bool {
    let lower = base_url.to_ascii_lowercase();
    lower.contains("127.0.0.1") || lower.contains("localhost")
}

fn is_builtin_llama_url(base_url: &str) -> bool {
    let lower = base_url.to_ascii_lowercase();
    lower.contains("127.0.0.1:11435") || lower.contains("localhost:11435")
}

pub fn trim_history(history: &[ChatMessage], max_messages: usize) -> Vec<ChatMessage> {
    let filtered: Vec<ChatMessage> = history
        .iter()
        .filter(|m| m.role == "user" || m.role == "assistant")
        .cloned()
        .collect();
    if filtered.len() <= max_messages {
        filtered
    } else {
        filtered[filtered.len() - max_messages..].to_vec()
    }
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
        if is_builtin_llama_url(base_url) {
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

/// Warms the built-in llama-server KV cache with the static system prompt and tool definitions.
pub async fn prewarm_local_prompt() {
    let Ok(client) = build_client(30) else {
        return;
    };
    let url = format!("{}/chat/completions", LOCAL_LLM_BASE_URL.trim_end_matches('/'));
    let body = json!({
        "model": LOCAL_MODEL_ID,
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": "hi" }
        ],
        "tools": openai_tool_definitions(),
        "tool_choice": "auto",
        "max_tokens": 1,
        "cache_prompt": true
    });
    let _ = client.post(&url).json(&body).send().await;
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
        return Err(format!(
            "Endpoint returned HTTP {}: {}",
            status.as_u16(),
            truncate(&body, 180)
        ));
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
            return Ok(format!(
                "Connected. Model '{}' is available ({count} listed).",
                settings.model
            ));
        }
        return Ok(format!(
            "Connected ({count} models listed). Note: '{}' was not in the list.",
            settings.model
        ));
    }

    Ok("Connected to LLM endpoint.".to_string())
}

pub async fn run_chat(settings: &Settings, history: Vec<ChatMessage>) -> Result<ChatResponse, String> {
    // Fast-path: handle common single-intent commands with 0 LLM calls.
    let latest_user = history
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.as_str())
        .unwrap_or("");
    let multi_step = is_multi_step_prompt(latest_user);

    if let Some(route) = try_fast_route(latest_user) {
        let exec = execute_tool(route.tool, &route.args).await;
        let reply = if let Some(direct) = exec.direct_reply {
            direct
        } else if exec.ok {
            exec.summary.clone()
        } else {
            exec.llm_output
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("Command failed.")
                .to_string()
        };
        return Ok(ChatResponse {
            reply,
            tool_calls: vec![ToolCallLog {
                name: route.tool.to_string(),
                ok: exec.ok,
                summary: exec.summary,
            }],
            quick_actions: exec.quick_actions,
            pending_confirmation: exec.pending_confirmation,
        });
    }

    let base = settings.base_url.trim_end_matches('/');
    let url = format!("{base}/chat/completions");
    let client = build_client(180)?;
    let tools = openai_tool_definitions();
    let max_history = if is_local_url(base) { 6 } else { 16 };
    let trimmed = trim_history(&history, max_history);
    let builtin_llama = is_builtin_llama_url(base);

    let mut messages: Vec<Value> = Vec::with_capacity(trimmed.len() + 1);
    messages.push(json!({ "role": "system", "content": SYSTEM_PROMPT }));
    for msg in trimmed {
        messages.push(json!({ "role": msg.role, "content": msg.content }));
    }

    let mut tool_logs: Vec<ToolCallLog> = Vec::new();
    let mut quick_actions: Vec<QuickAction> = Vec::new();
    let mut pending_confirmation: Option<PendingConfirmation> = None;

    for _round in 0..MAX_TOOL_ROUNDS {
        let mut body = json!({
            "model": settings.model,
            "messages": messages,
            "tools": tools,
            "tool_choice": "auto",
            "temperature": 0.2,
            "max_tokens": 256
        });
        if builtin_llama {
            if let Some(obj) = body.as_object_mut() {
                obj.insert("cache_prompt".to_string(), Value::Bool(true));
            }
        }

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

        let call_count = tool_calls.len();
        let mut all_ok = true;
        let mut direct_replies: Vec<String> = Vec::new();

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
            if !exec.ok {
                all_ok = false;
            }
            if let Some(reply) = exec.direct_reply.clone() {
                direct_replies.push(reply);
            }
            tool_logs.push(ToolCallLog {
                name: func_name.to_string(),
                ok: exec.ok,
                summary: exec.summary,
            });
            quick_actions.extend(exec.quick_actions);
            if exec.pending_confirmation.is_some() {
                pending_confirmation = exec.pending_confirmation;
            }

            let compact = compact_tool_output_for_llm(func_name, &exec.llm_output);
            messages.push(json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": compact
            }));
        }

        // Skip Round-2 LLM generation when we already have a deterministic reply or confirmation card.
        if pending_confirmation.is_some()
            || (!multi_step && call_count == 1 && all_ok && !direct_replies.is_empty())
        {
            return Ok(ChatResponse {
                reply: direct_replies.join("\n"),
                tool_calls: tool_logs,
                quick_actions,
                pending_confirmation,
            });
        }
    }

    Ok(ChatResponse {
        reply: "Reached tool limit for this turn. Check the actions above or ask a follow-up."
            .to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_history_keeps_latest_n_user_and_assistant_messages() {
        let history = vec![
            ChatMessage { role: "system".into(), content: "ignore".into() },
            ChatMessage { role: "user".into(), content: "u1".into() },
            ChatMessage { role: "assistant".into(), content: "a1".into() },
            ChatMessage { role: "user".into(), content: "u2".into() },
            ChatMessage { role: "assistant".into(), content: "a2".into() },
            ChatMessage { role: "user".into(), content: "u3".into() },
        ];
        let trimmed = trim_history(&history, 3);
        let contents: Vec<&str> = trimmed.iter().map(|m| m.content.as_str()).collect();
        assert_eq!(contents, vec!["u2", "a2", "u3"]);
    }
}

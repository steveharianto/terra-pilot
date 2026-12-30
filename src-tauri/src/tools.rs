use crate::bridge::{call_bridge, url_encode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

const MAX_COMPACT_OUTPUT_CHARS: usize = 1500;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallLog {
    pub name: String,
    pub ok: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickAction {
    pub label: String,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlapSummary {
    pub total_man_made: i64,
    pub chests: i64,
    pub house_walls: i64,
    pub furniture: i64,
    pub building_blocks: i64,
    pub town_npcs: i64,
    pub sample_types: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingConfirmation {
    pub id: String,
    pub title: String,
    pub message: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub overlap: OverlapSummary,
    pub payload: Value,
}

#[derive(Debug, Clone)]
pub struct ToolExecution {
    pub llm_output: Value,
    pub ok: bool,
    pub summary: String,
    pub direct_reply: Option<String>,
    pub quick_actions: Vec<QuickAction>,
    pub pending_confirmation: Option<PendingConfirmation>,
}

/// Slim static tool schema for fast KV-cached local inference (12 tools; check_overlap is built into build_arena).
pub fn openai_tool_definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "find_biome",
                "description": "Find biome",
                "parameters": {
                    "type": "object",
                    "properties": { "name": { "type": "string" } },
                    "required": ["name"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_chests",
                "description": "Search chests",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "limit": { "type": "integer" }
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "player_state",
                "description": "Player stats",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "player_inventory",
                "description": "Inventory",
                "parameters": {
                    "type": "object",
                    "properties": { "includeBanks": { "type": "boolean" } }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "give_item",
                "description": "Give item",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "item": { "type": "string" },
                        "stack": { "type": "integer" }
                    },
                    "required": ["item"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "remove_item",
                "description": "Remove item",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "item": { "type": "string" },
                        "count": { "type": "integer" }
                    },
                    "required": ["item"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "teleport",
                "description": "Teleport",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "destination": { "type": "string", "enum": ["spawn", "dungeon", "underworld", "left_ocean", "right_ocean"] },
                        "x": { "type": "integer" },
                        "y": { "type": "integer" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "build_arena",
                "description": "Build arena",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "x": { "type": "integer" },
                        "y": { "type": "integer" },
                        "width": { "type": "integer" },
                        "height": { "type": "integer" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "build_structure",
                "description": "Build structure",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": ["skybridge", "hellevator", "npc_houses"] },
                        "x": { "type": "integer" },
                        "y": { "type": "integer" },
                        "length": { "type": "integer" },
                        "count": { "type": "integer" }
                    },
                    "required": ["kind"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "undo_build",
                "description": "Undo build",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "world_control",
                "description": "World control",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "timeOfDay": { "type": "string" },
                        "rain": { "type": "boolean" },
                        "bloodMoon": { "type": "boolean" },
                        "eclipse": { "type": "boolean" },
                        "healPlayer": { "type": "boolean" },
                        "clearEnemies": { "type": "boolean" },
                        "spawnNpc": { "type": "string" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "list_recipes",
                "description": "Recipes",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "limit": { "type": "integer" }
                    }
                }
            }
        }
    ])
}

fn cap_chars(s: String, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}

fn format_item_list(arr: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for item in arr {
        let name = item
            .get("name")
            .or_else(|| item.get("item"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        let stack = item
            .get("stack")
            .or_else(|| item.get("count"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if name.is_empty() || stack <= 0 {
            continue;
        }
        if stack > 1 {
            out.push(format!("{name} x{stack}"));
        } else {
            out.push(name.to_string());
        }
    }
    out
}

pub fn compact_tool_output_for_llm(tool_name: &str, body: &Value) -> String {
    let text = match tool_name {
        "player_inventory" => {
            let mut lines = Vec::new();
            for key in [
                "inventory",
                "armor",
                "accessories",
                "piggyBank",
                "safe",
                "forge",
                "voidVault",
                "items",
            ] {
                if let Some(arr) = body.get(key).and_then(|v| v.as_array()) {
                    let items = format_item_list(arr);
                    if !items.is_empty() {
                        lines.push(format!("{key}: {}", items.join(", ")));
                    }
                }
            }
            if lines.is_empty() {
                body.to_string()
            } else {
                lines.join("\n")
            }
        }
        "search_chests" => {
            let total = body.get("totalMatches").and_then(|v| v.as_i64()).unwrap_or(0);
            let mut lines = vec![format!("totalMatches: {total}")];
            if let Some(chests) = body.get("chests").and_then(|v| v.as_array()) {
                for c in chests.iter().take(5) {
                    let name = c
                        .get("name")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Chest");
                    let x = c.get("x").and_then(|v| v.as_i64()).unwrap_or(0);
                    let y = c.get("y").and_then(|v| v.as_i64()).unwrap_or(0);
                    let dist = c
                        .get("distanceTiles")
                        .and_then(|v| v.as_f64())
                        .map(|d| format!(", {} tiles", d.round() as i64))
                        .unwrap_or_default();
                    let items = c
                        .get("items")
                        .and_then(|v| v.as_array())
                        .map(|arr| format_item_list(arr).into_iter().take(6).collect::<Vec<_>>())
                        .unwrap_or_default();
                    lines.push(format!("- {name} ({x}, {y}{dist}): {}", items.join(", ")));
                }
            }
            lines.join("\n")
        }
        "list_recipes" => {
            let arr = body
                .get("recipes")
                .and_then(|v| v.as_array())
                .or_else(|| body.as_array());
            if let Some(recipes) = arr {
                let mut lines = Vec::new();
                for r in recipes.iter().take(8) {
                    let result = r
                        .get("result")
                        .or_else(|| r.get("item"))
                        .or_else(|| r.get("name"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("Item");
                    let qty = r
                        .get("stack")
                        .or_else(|| r.get("count"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(1);
                    let ings = r
                        .get("ingredients")
                        .or_else(|| r.get("materials"))
                        .and_then(|v| v.as_array())
                        .map(|list| format_item_list(list).join(" + "))
                        .unwrap_or_default();
                    if ings.is_empty() {
                        lines.push(format!("{result} x{qty}"));
                    } else {
                        lines.push(format!("{result} x{qty} = {ings}"));
                    }
                }
                if lines.is_empty() {
                    "No recipes found.".to_string()
                } else {
                    lines.join("\n")
                }
            } else {
                body.to_string()
            }
        }
        "player_state" => {
            if let Some(obj) = body.as_object() {
                let mut picked = Map::new();
                for k in [
                    "name",
                    "x",
                    "y",
                    "hp",
                    "maxHp",
                    "mana",
                    "maxMana",
                    "biome",
                    "worldName",
                ] {
                    if let Some(v) = obj.get(k) {
                        picked.insert(k.to_string(), v.clone());
                    }
                }
                if !picked.is_empty() {
                    Value::Object(picked).to_string()
                } else {
                    body.to_string()
                }
            } else {
                body.to_string()
            }
        }
        _ => body.to_string(),
    };

    cap_chars(text, MAX_COMPACT_OUTPUT_CHARS)
}

/// Ensures LLM-initiated build_arena calls can never bypass the overlap confirmation gate.
pub fn sanitize_arena_args_for_llm(raw_args: &Value) -> Value {
    let mut map = raw_args.as_object().cloned().unwrap_or_default();
    map.remove("confirm");
    map.remove("force");
    map.insert("confirm".to_string(), Value::Bool(false));
    map.insert("force".to_string(), Value::Bool(false));
    Value::Object(map)
}

fn copy_keys(src: &Map<String, Value>, keys: &[&str]) -> Value {
    let mut out = Map::new();
    for key in keys {
        if let Some(val) = src.get(*key) {
            out.insert((*key).to_string(), val.clone());
        }
    }
    Value::Object(out)
}

fn parse_overlap_summary(value: &Value) -> OverlapSummary {
    let sample_types = value
        .get("sampleTypes")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    OverlapSummary {
        total_man_made: value.get("totalManMade").and_then(|v| v.as_i64()).unwrap_or(0),
        chests: value.get("chests").and_then(|v| v.as_i64()).unwrap_or(0),
        house_walls: value.get("houseWalls").and_then(|v| v.as_i64()).unwrap_or(0),
        furniture: value.get("furniture").and_then(|v| v.as_i64()).unwrap_or(0),
        building_blocks: value
            .get("buildingBlocks")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
        town_npcs: value.get("townNpcs").and_then(|v| v.as_i64()).unwrap_or(0),
        sample_types,
    }
}

fn build_resolved_confirm_payload(
    original_sanitized: &Value,
    body: &Value,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Value {
    let mut map = original_sanitized.as_object().cloned().unwrap_or_default();
    map.insert("x".to_string(), json!(x));
    map.insert("y".to_string(), json!(y));
    map.insert("width".to_string(), json!(width));
    map.insert("height".to_string(), json!(height));
    map.insert("relativeToPlayer".to_string(), Value::Bool(false));
    map.remove("force");
    map.insert("confirm".to_string(), Value::Bool(false));

    let _ = body;
    Value::Object(map)
}

fn extract_biome_quick_actions(body: &Value) -> Vec<QuickAction> {
    if !body.get("found").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Vec::new();
    }
    let biome = body
        .get("biome")
        .and_then(|v| v.as_str())
        .unwrap_or("biome");
    let nx = body
        .get("nearestX")
        .or_else(|| body.get("centerX"))
        .and_then(|v| v.as_i64());
    let ny = body
        .get("nearestY")
        .or_else(|| body.get("centerY"))
        .and_then(|v| v.as_i64());
    match (nx, ny) {
        (Some(x), Some(y)) => vec![QuickAction {
            label: format!("Teleport to {biome}"),
            x: x as i32,
            y: y as i32,
        }],
        _ => Vec::new(),
    }
}

fn extract_chest_quick_actions(body: &Value) -> Vec<QuickAction> {
    let Some(chests) = body.get("chests").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    chests
        .iter()
        .take(5)
        .filter_map(|c| {
            let x = c.get("x").and_then(|v| v.as_i64())? as i32;
            let y = c.get("y").and_then(|v| v.as_i64())? as i32;
            let name = c
                .get("name")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Chest");
            Some(QuickAction {
                label: format!("Teleport: {name} ({x}, {y})"),
                x,
                y,
            })
        })
        .collect()
}

fn format_biome_reply(fallback_name: &str, body: &Value) -> String {
    let found = body.get("found").and_then(|v| v.as_bool()).unwrap_or(false);
    let biome = body
        .get("biome")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name);
    if !found {
        return format!("{biome} was not found in this world.");
    }
    let nx = body
        .get("nearestX")
        .or_else(|| body.get("centerX"))
        .and_then(|v| v.as_i64());
    let ny = body
        .get("nearestY")
        .or_else(|| body.get("centerY"))
        .and_then(|v| v.as_i64());
    let dist = body
        .get("distanceTiles")
        .and_then(|v| v.as_f64())
        .map(|d| format!(" (~{} tiles away)", d.round() as i64))
        .unwrap_or_default();
    match (nx, ny) {
        (Some(x), Some(y)) => format!("Found {biome} at ({x}, {y}){dist}."),
        _ => format!("Found {biome}{dist}."),
    }
}

fn format_chest_reply(query: &str, body: &Value) -> String {
    let total = body.get("totalMatches").and_then(|v| v.as_i64()).unwrap_or(0);
    if total == 0 {
        return format!("No chests found containing '{query}'.");
    }
    let mut lines = vec![format!("Found {total} chest match(es) for '{query}':")];
    if let Some(chests) = body.get("chests").and_then(|v| v.as_array()) {
        for c in chests.iter().take(5) {
            let name = c
                .get("name")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Chest");
            let x = c.get("x").and_then(|v| v.as_i64()).unwrap_or(0);
            let y = c.get("y").and_then(|v| v.as_i64()).unwrap_or(0);
            let dist = c
                .get("distanceTiles")
                .and_then(|v| v.as_f64())
                .map(|d| format!(", {} tiles", d.round() as i64))
                .unwrap_or_default();
            let items = c
                .get("items")
                .and_then(|v| v.as_array())
                .map(|arr| format_item_list(arr).into_iter().take(4).collect::<Vec<_>>())
                .unwrap_or_default();
            if items.is_empty() {
                lines.push(format!("- {name} ({x}, {y}{dist})"));
            } else {
                lines.push(format!("- {name} ({x}, {y}{dist}): {}", items.join(", ")));
            }
        }
    }
    lines.join("\n")
}

fn error_execution(tool: &str, msg: String) -> ToolExecution {
    ToolExecution {
        llm_output: json!({ "ok": false, "error": msg }),
        ok: false,
        summary: format!("{tool}: failed"),
        direct_reply: None,
        quick_actions: Vec::new(),
        pending_confirmation: None,
    }
}

pub async fn execute_tool(name: &str, raw_args: &Value) -> ToolExecution {
    let empty = Map::new();
    let args = raw_args.as_object().unwrap_or(&empty);

    match name {
        "find_biome" => {
            let Some(biome) = args
                .get("name")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            else {
                return error_execution(name, "Missing required argument 'name'.".to_string());
            };
            let path = format!("/world/find-biome?name={}", url_encode(biome.trim()));
            match call_bridge("GET", &path, None).await {
                Ok(resp) if resp.status == 200 => {
                    let found = resp.body.get("found").and_then(|v| v.as_bool()).unwrap_or(false);
                    let summary = if found {
                        format!("Found {biome}")
                    } else {
                        format!("{biome} not found")
                    };
                    let direct_reply = Some(format_biome_reply(biome.trim(), &resp.body));
                    ToolExecution {
                        quick_actions: extract_biome_quick_actions(&resp.body),
                        llm_output: resp.body,
                        ok: true,
                        summary,
                        direct_reply,
                        pending_confirmation: None,
                    }
                }
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "search_chests" => {
            let Some(query) = args
                .get("query")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            else {
                return error_execution(name, "Missing required argument 'query'.".to_string());
            };
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(8)
                .clamp(1, 100);
            let path = format!(
                "/world/search-chests?query={}&limit={limit}",
                url_encode(query.trim())
            );
            match call_bridge("GET", &path, None).await {
                Ok(resp) if resp.status == 200 => {
                    let total = resp.body.get("totalMatches").and_then(|v| v.as_i64()).unwrap_or(0);
                    let direct_reply = Some(format_chest_reply(query.trim(), &resp.body));
                    ToolExecution {
                        quick_actions: extract_chest_quick_actions(&resp.body),
                        llm_output: resp.body,
                        ok: true,
                        summary: format!("{total} chest match(es) for '{query}'"),
                        direct_reply,
                        pending_confirmation: None,
                    }
                }
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "player_state" => match call_bridge("GET", "/player/state", None).await {
            Ok(resp) if resp.status == 200 => ToolExecution {
                llm_output: resp.body,
                ok: true,
                summary: "Read player state".to_string(),
                direct_reply: None,
                quick_actions: Vec::new(),
                pending_confirmation: None,
            },
            Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
            Err(e) => error_execution(name, e),
        },
        "player_inventory" => {
            let include_banks = args
                .get("includeBanks")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let path = format!("/player/inventory?includeBanks={include_banks}");
            match call_bridge("GET", &path, None).await {
                Ok(resp) if resp.status == 200 => ToolExecution {
                    llm_output: resp.body,
                    ok: true,
                    summary: "Read player inventory".to_string(),
                    direct_reply: None,
                    quick_actions: Vec::new(),
                    pending_confirmation: None,
                },
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "give_item" => {
            let payload = copy_keys(args, &["item", "stack"]);
            match call_bridge("POST", "/player/give", Some(&payload)).await {
                Ok(resp) if resp.status == 200 => {
                    let resolved_name = resp
                        .body
                        .get("itemName")
                        .or_else(|| resp.body.get("item"))
                        .or_else(|| resp.body.get("name"))
                        .and_then(|v| v.as_str())
                        .or_else(|| args.get("item").and_then(|v| v.as_str()))
                        .unwrap_or("item")
                        .to_string();
                    let stack = resp
                        .body
                        .get("stack")
                        .or_else(|| args.get("stack"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(1);
                    ToolExecution {
                        direct_reply: Some(format!("Gave {stack}x {resolved_name}.")),
                        llm_output: resp.body,
                        ok: true,
                        summary: format!("Gave {stack}x {resolved_name}"),
                        quick_actions: Vec::new(),
                        pending_confirmation: None,
                    }
                }
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "remove_item" => {
            let payload = copy_keys(args, &["item", "slot", "count", "includeBanks"]);
            match call_bridge("POST", "/player/remove", Some(&payload)).await {
                Ok(resp) if resp.status == 200 => {
                    let item = args.get("item").and_then(|v| v.as_str()).unwrap_or("item");
                    ToolExecution {
                        direct_reply: Some(format!("Removed {item}.")),
                        llm_output: resp.body,
                        ok: true,
                        summary: "Removed item".to_string(),
                        quick_actions: Vec::new(),
                        pending_confirmation: None,
                    }
                }
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "teleport" => {
            let payload = copy_keys(args, &["destination", "x", "y", "relativeToPlayer"]);
            match call_bridge("POST", "/player/teleport", Some(&payload)).await {
                Ok(resp) if resp.status == 200 => {
                    let dest_label = args
                        .get("destination")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| {
                            let x = resp
                                .body
                                .get("x")
                                .or_else(|| args.get("x"))
                                .and_then(|v| v.as_i64())
                                .unwrap_or(0);
                            let y = resp
                                .body
                                .get("y")
                                .or_else(|| args.get("y"))
                                .and_then(|v| v.as_i64())
                                .unwrap_or(0);
                            format!("({x}, {y})")
                        });
                    ToolExecution {
                        direct_reply: Some(format!("Teleported to {dest_label}.")),
                        llm_output: resp.body,
                        ok: true,
                        summary: format!("Teleported to {dest_label}"),
                        quick_actions: Vec::new(),
                        pending_confirmation: None,
                    }
                }
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "check_overlap" => {
            let payload = copy_keys(args, &["x", "y", "width", "height", "relativeToPlayer"]);
            match call_bridge("POST", "/world/check-overlap", Some(&payload)).await {
                Ok(resp) if resp.status == 200 => {
                    let has = resp
                        .body
                        .get("hasOverlap")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    ToolExecution {
                        llm_output: resp.body,
                        ok: true,
                        summary: if has {
                            "Overlap detected".to_string()
                        } else {
                            "Area is clear".to_string()
                        },
                        direct_reply: None,
                        quick_actions: Vec::new(),
                        pending_confirmation: None,
                    }
                }
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "build_arena" => {
            let sanitized = sanitize_arena_args_for_llm(raw_args);
            match call_bridge("POST", "/world/build-arena", Some(&sanitized)).await {
                Ok(resp) if resp.status == 200 => {
                    let x = resp.body.get("x").and_then(|v| v.as_i64()).unwrap_or(0);
                    let y = resp.body.get("y").and_then(|v| v.as_i64()).unwrap_or(0);
                    let w = resp
                        .body
                        .get("width")
                        .or_else(|| args.get("width"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(140);
                    let h = resp
                        .body
                        .get("height")
                        .or_else(|| args.get("height"))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(70);
                    ToolExecution {
                        direct_reply: Some(format!("Built arena at ({x}, {y}) ({w}x{h}).")),
                        llm_output: resp.body,
                        ok: true,
                        summary: "Built arena".to_string(),
                        quick_actions: Vec::new(),
                        pending_confirmation: None,
                    }
                }
                Ok(resp)
                    if resp.status == 409
                        && resp
                            .body
                            .get("needsConfirmation")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false) =>
                {
                    let x = resp.body.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let y = resp.body.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let width =
                        resp.body.get("width").and_then(|v| v.as_i64()).unwrap_or(140) as i32;
                    let height =
                        resp.body.get("height").and_then(|v| v.as_i64()).unwrap_or(70) as i32;
                    let overlap = resp
                        .body
                        .get("overlap")
                        .map(parse_overlap_summary)
                        .unwrap_or_else(|| OverlapSummary {
                            total_man_made: 0,
                            chests: 0,
                            house_walls: 0,
                            furniture: 0,
                            building_blocks: 0,
                            town_npcs: 0,
                            sample_types: Vec::new(),
                        });
                    let confirm_payload =
                        build_resolved_confirm_payload(&sanitized, &resp.body, x, y, width, height);
                    let id = format!("arena-{x}-{y}-{width}-{height}");
                    let message = format!(
                        "This {width}x{height} arena at ({x}, {y}) overlaps {} man-made tile(s). Click Build anyway or Cancel below.",
                        overlap.total_man_made
                    );
                    ToolExecution {
                        llm_output: json!({
                            "ok": false,
                            "needsConfirmation": true,
                            "status": "paused_for_user_confirmation",
                            "message": message,
                            "x": x,
                            "y": y,
                            "width": width,
                            "height": height,
                            "overlap": resp.body.get("overlap").cloned().unwrap_or(Value::Null)
                        }),
                        ok: true,
                        summary: format!(
                            "Paused: overlaps {} man-made tile(s)",
                            overlap.total_man_made
                        ),
                        direct_reply: Some(message.clone()),
                        quick_actions: Vec::new(),
                        pending_confirmation: Some(PendingConfirmation {
                            id,
                            title: "Arena Overlap Detected".to_string(),
                            message,
                            x,
                            y,
                            width,
                            height,
                            overlap,
                            payload: confirm_payload,
                        }),
                    }
                }
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "build_structure" => {
            let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            let (endpoint, allowed_keys, label) = match kind {
                "skybridge" => (
                    "/world/build-skybridge",
                    &[
                        "x",
                        "y",
                        "length",
                        "direction",
                        "relativeToPlayer",
                        "material",
                        "clearHeadroom",
                        "addBuffs",
                        "protectChests",
                    ][..],
                    "Built skybridge",
                ),
                "hellevator" => (
                    "/world/dig-hellevator",
                    &[
                        "x",
                        "startY",
                        "endY",
                        "shaftWidth",
                        "relativeToPlayer",
                        "liningTile",
                        "addTorches",
                        "addRope",
                        "protectChests",
                    ][..],
                    "Dug hellevator",
                ),
                "npc_houses" => (
                    "/world/build-npc-houses",
                    &[
                        "x",
                        "y",
                        "count",
                        "relativeToPlayer",
                        "wallTile",
                        "bgWall",
                        "protectChests",
                    ][..],
                    "Built NPC houses",
                ),
                _ => {
                    return error_execution(
                        name,
                        "Unknown structure kind. Use 'skybridge', 'hellevator', or 'npc_houses'."
                            .to_string(),
                    );
                }
            };
            let payload = copy_keys(args, allowed_keys);
            match call_bridge("POST", endpoint, Some(&payload)).await {
                Ok(resp) if resp.status == 200 => ToolExecution {
                    direct_reply: Some(format!("{label}.")),
                    llm_output: resp.body,
                    ok: true,
                    summary: label.to_string(),
                    quick_actions: Vec::new(),
                    pending_confirmation: None,
                },
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "undo_build" => match call_bridge("POST", "/world/undo", Some(&json!({}))).await {
            Ok(resp) if resp.status == 200 => ToolExecution {
                direct_reply: Some("Undid the last build.".to_string()),
                llm_output: resp.body,
                ok: true,
                summary: "Undid last build".to_string(),
                quick_actions: Vec::new(),
                pending_confirmation: None,
            },
            Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
            Err(e) => error_execution(name, e),
        },
        "world_control" => {
            let payload = copy_keys(
                args,
                &[
                    "timeOfDay",
                    "dayTime",
                    "rain",
                    "bloodMoon",
                    "eclipse",
                    "healPlayer",
                    "clearEnemies",
                    "includeBosses",
                    "spawnNpc",
                ],
            );
            match call_bridge("POST", "/world/control", Some(&payload)).await {
                Ok(resp) if resp.status == 200 => ToolExecution {
                    direct_reply: Some("Updated world state.".to_string()),
                    llm_output: resp.body,
                    ok: true,
                    summary: "Updated world state".to_string(),
                    quick_actions: Vec::new(),
                    pending_confirmation: None,
                },
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "list_recipes" => {
            let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let craftable = args
                .get("craftableOnly")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(8)
                .clamp(1, 50);
            let path = format!(
                "/ai/recipes?query={}&craftableOnly={craftable}&limit={limit}",
                url_encode(query.trim())
            );
            match call_bridge("GET", &path, None).await {
                Ok(resp) if resp.status == 200 => ToolExecution {
                    llm_output: resp.body,
                    ok: true,
                    summary: "Listed recipes".to_string(),
                    direct_reply: None,
                    quick_actions: Vec::new(),
                    pending_confirmation: None,
                },
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        other => error_execution(other, format!("Tool '{other}' is not allowed in Terra Pilot.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_combat_and_movement_tools() {
        let defs = openai_tool_definitions();
        let arr = defs.as_array().expect("tools must be an array");
        let names: Vec<&str> = arr
            .iter()
            .filter_map(|t| t["function"]["name"].as_str())
            .collect();

        for forbidden in [
            "ai_action",
            "ai_sequence",
            "ai_navigate",
            "live_ai_action",
            "live_ai_sequence",
            "live_ai_navigate",
        ] {
            assert!(
                !names.contains(&forbidden),
                "forbidden combat/movement tool present: {forbidden}"
            );
        }
        assert!(names.contains(&"find_biome"));
        assert!(names.contains(&"search_chests"));
        assert!(names.contains(&"build_arena"));
        assert!(!names.contains(&"check_overlap"));
    }

    #[test]
    fn tool_definitions_stay_compact() {
        let compact = openai_tool_definitions().to_string();
        assert!(
            compact.len() < 2600,
            "tool definitions too large: {} chars",
            compact.len()
        );
    }

    #[test]
    fn compact_inventory_strips_empty_and_caps_length() {
        let mut items = vec![
            json!({ "name": "", "stack": 0, "id": 0 }),
            json!({ "name": "Terra Blade", "stack": 1, "id": 757 }),
            json!({ "name": "Healing Potion", "stack": 30, "id": 188 }),
        ];
        for i in 0..200 {
            items.push(json!({ "name": format!("VeryLongAccessoryItemNameNumber{i}"), "stack": 2 }));
        }
        let body = json!({ "inventory": items, "safe": [] });
        let out = compact_tool_output_for_llm("player_inventory", &body);
        assert!(out.contains("Terra Blade"));
        assert!(out.contains("Healing Potion x30"));
        assert!(!out.contains("\"id\""));
        assert!(!out.contains("safe:"));
        assert!(out.chars().count() <= MAX_COMPACT_OUTPUT_CHARS);
    }

    #[test]
    fn sanitize_arena_args_strips_confirm_and_force() {
        let input = json!({
            "x": 100,
            "y": 200,
            "width": 140,
            "confirm": true,
            "force": true
        });
        let cleaned = sanitize_arena_args_for_llm(&input);
        assert_eq!(cleaned["confirm"], Value::Bool(false));
        assert_eq!(cleaned["force"], Value::Bool(false));
        assert_eq!(cleaned["x"], json!(100));
        assert_eq!(cleaned["width"], json!(140));
    }

    #[test]
    fn resolved_confirm_payload_disables_relative_offset() {
        let sanitized = json!({
            "relativeToPlayer": true,
            "platformStyle": "Wood",
            "confirm": false,
            "force": true
        });
        let resolved = build_resolved_confirm_payload(&sanitized, &json!({}), 500, 300, 120, 60);
        assert_eq!(resolved["x"], json!(500));
        assert_eq!(resolved["y"], json!(300));
        assert_eq!(resolved["width"], json!(120));
        assert_eq!(resolved["height"], json!(60));
        assert_eq!(resolved["relativeToPlayer"], Value::Bool(false));
        assert_eq!(resolved["confirm"], Value::Bool(false));
        assert!(resolved.get("force").is_none());
        assert_eq!(resolved["platformStyle"], json!("Wood"));
    }
}

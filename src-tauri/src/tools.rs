use crate::bridge::{call_bridge, url_encode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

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
    pub quick_actions: Vec<QuickAction>,
    pub pending_confirmation: Option<PendingConfirmation>,
}

pub fn openai_tool_definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "find_biome",
                "description": "Locate a biome or landmark in the live Terraria/tModLoader world (supports vanilla and Calamity biomes like shimmer, sunken sea, abyss, sulphurous sea, brimstone crag, astral, dungeon, jungle temple, underworld, crimson, corruption, hallow, desert, ice, mushroom, granite, marble).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Biome or landmark name to search for." }
                    },
                    "required": ["name"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_chests",
                "description": "Search all world chests for an item name substring and return matching chest coordinates and distances.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Item name or partial name to search for." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Max chests to return." }
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "player_state",
                "description": "Get the player's current position, HP, mana, biome, buffs, and active world info.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "player_inventory",
                "description": "Inspect the player's inventory and optionally piggy bank/safe/vault.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "includeBanks": { "type": "boolean", "description": "Include piggy bank, safe, defender's forge, and void vault." }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "give_item",
                "description": "Give an item directly to the player in the live world.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "item": { "type": "string", "description": "Exact or partial item name, or item ID." },
                        "stack": { "type": "integer", "minimum": 1, "maximum": 9999, "description": "Stack size (default 1)." }
                    },
                    "required": ["item"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "remove_item",
                "description": "Remove an item from the player's inventory.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "item": { "type": "string", "description": "Item name or ID to remove." },
                        "slot": { "type": "integer", "description": "Optional specific inventory slot." },
                        "count": { "type": "integer", "description": "Amount to remove (0 = all matching)." },
                        "includeBanks": { "type": "boolean", "description": "Also search personal banks." }
                    },
                    "required": ["item"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "teleport",
                "description": "Teleport the player to a named destination or exact tile coordinates.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "destination": {
                            "type": "string",
                            "enum": ["spawn", "dungeon", "underworld", "left_ocean", "right_ocean"],
                            "description": "Named destination."
                        },
                        "x": { "type": "integer", "description": "Target tile X coordinate." },
                        "y": { "type": "integer", "description": "Target tile Y coordinate." },
                        "relativeToPlayer": { "type": "boolean", "description": "Treat x/y as offsets from the player." }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "check_overlap",
                "description": "Check if a rectangular arena area overlaps man-made structures (chests, house walls, furniture, building blocks, town NPCs).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "x": { "type": "integer" },
                        "y": { "type": "integer" },
                        "width": { "type": "integer", "minimum": 20, "maximum": 400 },
                        "height": { "type": "integer", "minimum": 16, "maximum": 200 },
                        "relativeToPlayer": { "type": "boolean" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "build_arena",
                "description": "Build a boss arena. Always checks for overlapping man-made structures first. If an overlap exists, the app shows a confirmation prompt to the user before building.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "x": { "type": "integer", "description": "Center X coordinate (omit to use player X)." },
                        "y": { "type": "integer", "description": "Center Y coordinate (omit to use player Y)." },
                        "width": { "type": "integer", "minimum": 20, "maximum": 400, "description": "Arena width in tiles (default 140)." },
                        "height": { "type": "integer", "minimum": 16, "maximum": 200, "description": "Arena height in tiles (default 70)." },
                        "relativeToPlayer": { "type": "boolean" },
                        "platformSpacing": { "type": "integer", "minimum": 4, "maximum": 40 },
                        "platformStyle": { "type": "string" },
                        "borderTile": { "type": "string" },
                        "clearWalls": { "type": "boolean" },
                        "clearLiquids": { "type": "boolean" },
                        "addBuffs": { "type": "boolean" },
                        "protectChests": { "type": "boolean" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "build_structure",
                "description": "Build a utility structure: skybridge, hellevator, or npc_houses.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "kind": {
                            "type": "string",
                            "enum": ["skybridge", "hellevator", "npc_houses"]
                        },
                        "x": { "type": "integer" },
                        "y": { "type": "integer" },
                        "relativeToPlayer": { "type": "boolean" },
                        "length": { "type": "integer", "description": "Skybridge length (20..1200)." },
                        "direction": { "type": "string", "enum": ["center", "left", "right"], "description": "Skybridge direction." },
                        "material": { "type": "string", "description": "Skybridge tile material." },
                        "clearHeadroom": { "type": "integer", "description": "Skybridge headroom (0..40)." },
                        "startY": { "type": "integer", "description": "Hellevator start Y." },
                        "endY": { "type": "integer", "description": "Hellevator end Y." },
                        "shaftWidth": { "type": "integer", "description": "Hellevator width (2..10)." },
                        "liningTile": { "type": "string", "description": "Hellevator lining tile." },
                        "addTorches": { "type": "boolean" },
                        "addRope": { "type": "boolean" },
                        "count": { "type": "integer", "description": "NPC house count (1..20)." },
                        "wallTile": { "type": "string", "description": "NPC house block material." },
                        "bgWall": { "type": "string", "description": "NPC house background wall." },
                        "addBuffs": { "type": "boolean" },
                        "protectChests": { "type": "boolean" }
                    },
                    "required": ["kind"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "undo_build",
                "description": "Undo the most recent structure build made through the bridge.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "world_control",
                "description": "Adjust time, weather, events, heal the player, clear enemies, or spawn an NPC.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "timeOfDay": { "type": "string", "description": "e.g. dawn, noon, dusk, midnight." },
                        "dayTime": { "type": "boolean" },
                        "rain": { "type": "boolean" },
                        "bloodMoon": { "type": "boolean" },
                        "eclipse": { "type": "boolean" },
                        "healPlayer": { "type": "boolean" },
                        "clearEnemies": { "type": "boolean" },
                        "includeBosses": { "type": "boolean" },
                        "spawnNpc": { "type": "string" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "list_recipes",
                "description": "Look up crafting recipes matching a query.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "craftableOnly": { "type": "boolean" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50 }
                    }
                }
            }
        }
    ])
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

fn build_resolved_confirm_payload(original_sanitized: &Value, body: &Value, x: i32, y: i32, width: i32, height: i32) -> Value {
    let mut map = original_sanitized.as_object().cloned().unwrap_or_default();
    map.insert("x".to_string(), json!(x));
    map.insert("y".to_string(), json!(y));
    map.insert("width".to_string(), json!(width));
    map.insert("height".to_string(), json!(height));
    map.insert("relativeToPlayer".to_string(), Value::Bool(false));
    map.remove("force");
    map.insert("confirm".to_string(), Value::Bool(false));

    // Preserve any resolved coordinates/fields only if missing; body holds exact checked region.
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

fn error_execution(tool: &str, msg: String) -> ToolExecution {
    ToolExecution {
        llm_output: json!({ "ok": false, "error": msg }),
        ok: false,
        summary: format!("{tool}: failed"),
        quick_actions: Vec::new(),
        pending_confirmation: None,
    }
}

pub async fn execute_tool(name: &str, raw_args: &Value) -> ToolExecution {
    let empty = Map::new();
    let args = raw_args.as_object().unwrap_or(&empty);

    match name {
        "find_biome" => {
            let Some(biome) = args.get("name").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else {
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
                    ToolExecution {
                        quick_actions: extract_biome_quick_actions(&resp.body),
                        llm_output: resp.body,
                        ok: true,
                        summary,
                        pending_confirmation: None,
                    }
                }
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "search_chests" => {
            let Some(query) = args.get("query").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else {
                return error_execution(name, "Missing required argument 'query'.".to_string());
            };
            let limit = args
                .get("limit")
                .and_then(|v| v.as_i64())
                .unwrap_or(10)
                .clamp(1, 100);
            let path = format!(
                "/world/search-chests?query={}&limit={limit}",
                url_encode(query.trim())
            );
            match call_bridge("GET", &path, None).await {
                Ok(resp) if resp.status == 200 => {
                    let total = resp.body.get("totalMatches").and_then(|v| v.as_i64()).unwrap_or(0);
                    ToolExecution {
                        quick_actions: extract_chest_quick_actions(&resp.body),
                        llm_output: resp.body,
                        ok: true,
                        summary: format!("{total} chest match(es) for '{query}'"),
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
                    let item = args.get("item").and_then(|v| v.as_str()).unwrap_or("item");
                    let stack = args.get("stack").and_then(|v| v.as_i64()).unwrap_or(1);
                    ToolExecution {
                        llm_output: resp.body,
                        ok: true,
                        summary: format!("Gave {stack}x {item}"),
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
                Ok(resp) if resp.status == 200 => ToolExecution {
                    llm_output: resp.body,
                    ok: true,
                    summary: "Removed item".to_string(),
                    quick_actions: Vec::new(),
                    pending_confirmation: None,
                },
                Ok(resp) => error_execution(name, format!("HTTP {}: {}", resp.status, resp.body)),
                Err(e) => error_execution(name, e),
            }
        }
        "teleport" => {
            let payload = copy_keys(args, &["destination", "x", "y", "relativeToPlayer"]);
            match call_bridge("POST", "/player/teleport", Some(&payload)).await {
                Ok(resp) if resp.status == 200 => {
                    let dest = args
                        .get("destination")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "coordinates".to_string());
                    ToolExecution {
                        llm_output: resp.body,
                        ok: true,
                        summary: format!("Teleported to {dest}"),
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
                    let has = resp.body.get("hasOverlap").and_then(|v| v.as_bool()).unwrap_or(false);
                    ToolExecution {
                        llm_output: resp.body,
                        ok: true,
                        summary: if has {
                            "Overlap detected".to_string()
                        } else {
                            "Area is clear".to_string()
                        },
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
                Ok(resp) if resp.status == 200 => ToolExecution {
                    llm_output: resp.body,
                    ok: true,
                    summary: "Built arena".to_string(),
                    quick_actions: Vec::new(),
                    pending_confirmation: None,
                },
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
                    let width = resp.body.get("width").and_then(|v| v.as_i64()).unwrap_or(140) as i32;
                    let height = resp.body.get("height").and_then(|v| v.as_i64()).unwrap_or(70) as i32;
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
                        "This {width}x{height} arena at ({x}, {y}) overlaps {} man-made tile(s). Waiting for your confirmation in the UI before building.",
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
                        summary: format!("Paused: overlaps {} man-made tile(s)", overlap.total_man_made),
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
                        "Unknown structure kind. Use 'skybridge', 'hellevator', or 'npc_houses'.".to_string(),
                    );
                }
            };
            let payload = copy_keys(args, allowed_keys);
            match call_bridge("POST", endpoint, Some(&payload)).await {
                Ok(resp) if resp.status == 200 => ToolExecution {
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
                .unwrap_or(20)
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

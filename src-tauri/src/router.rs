use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct FastRoute {
    pub tool: &'static str,
    pub args: Value,
}

pub fn is_multi_step_prompt(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    lower.contains(" and ")
        || lower.contains(" then ")
        || lower.contains(" after ")
        || lower.contains("; ")
        || lower.contains(" & ")
}

fn clean_input(raw: &str) -> String {
    raw.trim()
        .trim_end_matches(|c| matches!(c, '?' | '!' | '.'))
        .trim()
        .to_string()
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let plen = prefix.len();
    if s.len() >= plen && s.is_char_boundary(plen) && s[..plen].eq_ignore_ascii_case(prefix) {
        Some(&s[plen..])
    } else {
        None
    }
}

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let slen = suffix.len();
    if s.len() >= slen {
        let start = s.len() - slen;
        if s.is_char_boundary(start) && s[start..].eq_ignore_ascii_case(suffix) {
            return Some(&s[..start]);
        }
    }
    None
}

fn word_count(s: &str) -> usize {
    s.split_whitespace().count()
}

fn strip_leading_article(s: &str) -> &str {
    let t = s.trim();
    if let Some(rest) = strip_prefix_ci(t, "the ") {
        rest.trim()
    } else if let Some(rest) = strip_prefix_ci(t, "a ") {
        rest.trim()
    } else {
        t
    }
}

pub fn try_fast_route(raw: &str) -> Option<FastRoute> {
    let cleaned = clean_input(raw);
    if cleaned.is_empty() || is_multi_step_prompt(&cleaned) {
        return None;
    }

    let lower = cleaned.to_ascii_lowercase();

    // Undo
    if matches!(lower.as_str(), "undo" | "undo build" | "undo last build") {
        return Some(FastRoute {
            tool: "undo_build",
            args: json!({}),
        });
    }

    // Build arena here
    if matches!(
        lower.as_str(),
        "build arena"
            | "build an arena"
            | "build arena here"
            | "build an arena here"
            | "make arena"
            | "make an arena"
            | "make arena here"
            | "make an arena here"
            | "make me an arena"
            | "make me an arena here"
    ) {
        return Some(FastRoute {
            tool: "build_arena",
            args: json!({}),
        });
    }

    // Search chests
    for prefix in [
        "search chests for ",
        "search chest for ",
        "check chests for ",
        "chests with ",
        "chest with ",
        "find in chests ",
    ] {
        if let Some(rest) = strip_prefix_ci(&cleaned, prefix) {
            let query = rest.trim();
            if !query.is_empty() {
                return Some(FastRoute {
                    tool: "search_chests",
                    args: json!({ "query": query }),
                });
            }
        }
    }

    if let Some(rest) = strip_prefix_ci(&cleaned, "find ") {
        if let Some(q) = strip_suffix_ci(rest.trim(), " in chests")
            .or_else(|| strip_suffix_ci(rest.trim(), " in chest"))
        {
            let query = q.trim();
            if !query.is_empty() {
                return Some(FastRoute {
                    tool: "search_chests",
                    args: json!({ "query": query }),
                });
            }
        }
    }

    // Teleport
    for prefix in [
        "teleport me to ",
        "teleport to ",
        "tp me to ",
        "tp to ",
        "teleport ",
        "tp ",
    ] {
        if let Some(rest) = strip_prefix_ci(&cleaned, prefix) {
            let target = strip_leading_article(rest).trim();
            let t_lower = target.to_ascii_lowercase();
            let named = match t_lower.as_str() {
                "spawn" => Some("spawn"),
                "dungeon" => Some("dungeon"),
                "underworld" | "hell" => Some("underworld"),
                "left ocean" | "left_ocean" => Some("left_ocean"),
                "right ocean" | "right_ocean" => Some("right_ocean"),
                _ => None,
            };
            if let Some(dest) = named {
                return Some(FastRoute {
                    tool: "teleport",
                    args: json!({ "destination": dest }),
                });
            }

            let coord_parts: Vec<&str> = target
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|p| !p.is_empty())
                .collect();
            if coord_parts.len() == 2 {
                if let (Ok(x), Ok(y)) = (coord_parts[0].parse::<i32>(), coord_parts[1].parse::<i32>())
                {
                    return Some(FastRoute {
                        tool: "teleport",
                        args: json!({ "x": x, "y": y, "relativeToPlayer": false }),
                    });
                }
            }
        }
    }

    // Give item
    for prefix in ["give me ", "give "] {
        if let Some(rest) = strip_prefix_ci(&cleaned, prefix) {
            let body = rest.trim();
            if body.is_empty() {
                continue;
            }
            let mut parts = body.splitn(2, char::is_whitespace);
            if let (Some(first), Some(after)) = (parts.next(), parts.next()) {
                if let Ok(n) = first.parse::<u32>() {
                    let item = after.trim();
                    if (1..=9999).contains(&n) && !item.is_empty() {
                        return Some(FastRoute {
                            tool: "give_item",
                            args: json!({ "item": item, "stack": n }),
                        });
                    }
                }
            }
            let wc = word_count(body);
            if (1..=5).contains(&wc) {
                return Some(FastRoute {
                    tool: "give_item",
                    args: json!({ "item": body, "stack": 1 }),
                });
            }
        }
    }

    // Find biome
    for prefix in ["find ", "where is ", "where's ", "wheres ", "locate "] {
        if let Some(rest) = strip_prefix_ci(&cleaned, prefix) {
            let rest_lower = rest.trim().to_ascii_lowercase();
            if rest_lower.starts_with("my ")
                || rest_lower.contains("chest")
                || rest_lower.contains("item")
                || rest_lower.contains("inventory")
                || rest_lower.contains("recipe")
            {
                continue;
            }
            let biome = strip_leading_article(rest);
            let wc = word_count(biome);
            if (1..=4).contains(&wc) {
                return Some(FastRoute {
                    tool: "find_biome",
                    args: json!({ "name": biome }),
                });
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_all_quick_chips() {
        assert_eq!(
            try_fast_route("Find Shimmer"),
            Some(FastRoute {
                tool: "find_biome",
                args: json!({ "name": "Shimmer" })
            })
        );
        assert_eq!(
            try_fast_route("Where is Sunken Sea?"),
            Some(FastRoute {
                tool: "find_biome",
                args: json!({ "name": "Sunken Sea" })
            })
        );
        assert_eq!(
            try_fast_route("Search chests for potions"),
            Some(FastRoute {
                tool: "search_chests",
                args: json!({ "query": "potions" })
            })
        );
        assert_eq!(
            try_fast_route("Build an arena here"),
            Some(FastRoute {
                tool: "build_arena",
                args: json!({})
            })
        );
    }

    #[test]
    fn matches_give_tp_and_undo() {
        assert_eq!(
            try_fast_route("give me 30 healing potions"),
            Some(FastRoute {
                tool: "give_item",
                args: json!({ "item": "healing potions", "stack": 30 })
            })
        );
        assert_eq!(
            try_fast_route("tp to underworld"),
            Some(FastRoute {
                tool: "teleport",
                args: json!({ "destination": "underworld" })
            })
        );
        assert_eq!(
            try_fast_route("tp 1200, 450"),
            Some(FastRoute {
                tool: "teleport",
                args: json!({ "x": 1200, "y": 450, "relativeToPlayer": false })
            })
        );
        assert_eq!(
            try_fast_route("undo"),
            Some(FastRoute {
                tool: "undo_build",
                args: json!({})
            })
        );
    }

    #[test]
    fn rejects_multistep_and_open_ended_prompts() {
        assert!(try_fast_route("find shimmer and build an arena there").is_none());
        assert!(try_fast_route("what potions are in my inventory?").is_none());
        assert!(try_fast_route("how do I craft a zenith?").is_none());
        assert!(is_multi_step_prompt("find shimmer then tp there"));
    }
}

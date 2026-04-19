//! Read Claude Code settings.json and surface the list of hooks that apply to
//! tool calls. Used to tell the reader: "the raw Bash commands in the
//! transcript are what Claude *intended*; they were intercepted by these
//! hooks before execution".

use anyhow::Result;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct HookContext {
    pub pre_tool_bash: Vec<String>,
    pub pre_tool_other: Vec<(String, String)>, // (matcher, command)
    pub post_tool: Vec<(String, String)>,
    pub stop: Vec<String>,
    pub session_start: Vec<String>,
    pub user_prompt_submit: Vec<String>,
    pub settings_path: Option<PathBuf>,
}

impl HookContext {
    pub fn has_any(&self) -> bool {
        !self.pre_tool_bash.is_empty()
            || !self.pre_tool_other.is_empty()
            || !self.post_tool.is_empty()
            || !self.stop.is_empty()
            || !self.session_start.is_empty()
            || !self.user_prompt_submit.is_empty()
    }
}

#[derive(Debug, Deserialize)]
struct RawSettings {
    #[serde(default)]
    hooks: Option<RawHooks>,
}

#[derive(Debug, Deserialize, Default)]
struct RawHooks {
    #[serde(default, rename = "PreToolUse")]
    pre_tool_use: Vec<RawBlock>,
    #[serde(default, rename = "PostToolUse")]
    post_tool_use: Vec<RawBlock>,
    #[serde(default, rename = "Stop")]
    stop: Vec<RawBlock>,
    #[serde(default, rename = "SessionStart")]
    session_start: Vec<RawBlock>,
    #[serde(default, rename = "UserPromptSubmit")]
    user_prompt_submit: Vec<RawBlock>,
}

#[derive(Debug, Deserialize)]
struct RawBlock {
    #[serde(default)]
    matcher: Option<String>,
    #[serde(default)]
    hooks: Vec<RawHook>,
}

#[derive(Debug, Deserialize)]
struct RawHook {
    #[serde(default)]
    #[serde(rename = "type")]
    _ty: Option<String>,
    #[serde(default)]
    command: Option<String>,
}

pub fn load() -> Result<HookContext> {
    let mut ctx = HookContext::default();
    for path in candidate_settings_paths() {
        if !path.is_file() {
            continue;
        }
        if ctx.settings_path.is_none() {
            ctx.settings_path = Some(path.clone());
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(_) => continue,
        };
        let raw: RawSettings = match serde_json::from_str(&text) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let Some(hooks) = raw.hooks else { continue };

        absorb_pre_tool(&hooks.pre_tool_use, &mut ctx);
        absorb_list(&hooks.post_tool_use, |m, c| ctx.post_tool.push((m, c)));
        absorb_flat(&hooks.stop, &mut ctx.stop);
        absorb_flat(&hooks.session_start, &mut ctx.session_start);
        absorb_flat(&hooks.user_prompt_submit, &mut ctx.user_prompt_submit);
    }
    Ok(ctx)
}

fn candidate_settings_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(home) = dirs::home_dir() {
        paths.push(home.join(".claude").join("settings.json"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        paths.push(cwd.join(".claude").join("settings.json"));
        paths.push(cwd.join(".claude").join("settings.local.json"));
    }
    paths
}

fn absorb_pre_tool(blocks: &[RawBlock], ctx: &mut HookContext) {
    for block in blocks {
        let matcher = block.matcher.clone().unwrap_or_default();
        for hook in &block.hooks {
            let Some(cmd) = hook.command.clone() else {
                continue;
            };
            if matcher == "Bash" || matcher == "" {
                ctx.pre_tool_bash.push(cmd);
            } else {
                ctx.pre_tool_other.push((matcher.clone(), cmd));
            }
        }
    }
}

fn absorb_list(blocks: &[RawBlock], mut push: impl FnMut(String, String)) {
    for block in blocks {
        let matcher = block.matcher.clone().unwrap_or_default();
        for hook in &block.hooks {
            if let Some(cmd) = hook.command.clone() {
                push(matcher.clone(), cmd);
            }
        }
    }
}

fn absorb_flat(blocks: &[RawBlock], dst: &mut Vec<String>) {
    for block in blocks {
        for hook in &block.hooks {
            if let Some(cmd) = hook.command.clone() {
                dst.push(cmd);
            }
        }
    }
}

/// Shorten a full command line to a recognizable handle for the banner.
/// "/Users/me/.claude/hooks/memory-checkpoint.py" → "memory-checkpoint.py"
/// "rtk hook claude"                               → "rtk hook claude"
/// "node \"/Users/.../gsd-context-monitor.js\""    → "gsd-context-monitor.js"
pub fn short_label(command: &str) -> String {
    let trimmed = command.trim();
    // handle `node "..path.."` / `python3 "..path.."` / `bash "..path.."`
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let candidate = if tokens
        .first()
        .map(|t| matches!(*t, "node" | "python" | "python3" | "bash" | "sh"))
        .unwrap_or(false)
    {
        tokens.get(1).copied().unwrap_or(trimmed)
    } else {
        tokens.first().copied().unwrap_or(trimmed)
    };
    let cleaned = candidate.trim_matches(|c| c == '"' || c == '\'');
    let base = cleaned.rsplit('/').next().unwrap_or(cleaned).to_string();
    if base.len() < 3 {
        // e.g. "rtk" — show more tokens
        tokens.iter().take(3).copied().collect::<Vec<_>>().join(" ")
    } else {
        base
    }
}

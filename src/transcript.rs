//! Parse Claude Code session transcripts (JSONL) into structured tool calls.

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ToolCall {
    pub timestamp: Option<DateTime<Utc>>,
    pub name: String,
    pub input: Value,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub path: PathBuf,
    pub session_id: Option<String>,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub calls: Vec<ToolCall>,
    pub started_at: Option<DateTime<Utc>>,
    pub ended_at: Option<DateTime<Utc>>,
}

impl Session {
    pub fn duration(&self) -> Option<chrono::Duration> {
        match (self.started_at, self.ended_at) {
            (Some(s), Some(e)) => Some(e - s),
            _ => None,
        }
    }
}

#[derive(Deserialize)]
struct RawEntry {
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    #[serde(rename = "sessionId")]
    session_id: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    #[serde(rename = "gitBranch")]
    git_branch: Option<String>,
    #[serde(default)]
    message: Option<Value>,
}

pub fn load(path: &Path) -> Result<Session> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let reader = BufReader::new(file);

    let mut session = Session {
        path: path.to_path_buf(),
        session_id: None,
        cwd: None,
        git_branch: None,
        calls: Vec::new(),
        started_at: None,
        ended_at: None,
    };

    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => continue,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let raw: RawEntry = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(_) => continue,
        };

        if session.session_id.is_none() {
            session.session_id = raw.session_id.clone();
        }
        if session.cwd.is_none() {
            session.cwd = raw.cwd.clone();
        }
        if session.git_branch.is_none() {
            session.git_branch = raw.git_branch.clone();
        }

        let ts = raw
            .timestamp
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|t| t.with_timezone(&Utc));

        if let Some(t) = ts {
            if session.started_at.map_or(true, |s| t < s) {
                session.started_at = Some(t);
            }
            if session.ended_at.map_or(true, |e| t > e) {
                session.ended_at = Some(t);
            }
        }

        let Some(msg) = raw.message else { continue };
        let Some(content) = msg.get("content") else {
            continue;
        };
        let Some(blocks) = content.as_array() else {
            continue;
        };

        for block in blocks {
            let Some(kind) = block.get("type").and_then(|v| v.as_str()) else {
                continue;
            };
            if kind != "tool_use" {
                continue;
            }
            let name = block
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
                .to_string();
            let input = block.get("input").cloned().unwrap_or(Value::Null);
            session.calls.push(ToolCall {
                timestamp: ts,
                name,
                input,
            });
        }
    }

    Ok(session)
}

/// Locate the most recent transcript under `~/.claude/projects/` for the given cwd.
pub fn latest_for_cwd(cwd: &Path) -> Result<Option<PathBuf>> {
    let base = dirs::home_dir()
        .context("no home dir")?
        .join(".claude")
        .join("projects");

    let encoded = encode_cwd(cwd);
    let project_dir = base.join(&encoded);
    if !project_dir.is_dir() {
        return Ok(None);
    }
    latest_jsonl(&project_dir)
}

pub fn all_for_cwd(cwd: &Path) -> Result<Vec<PathBuf>> {
    let base = dirs::home_dir()
        .context("no home dir")?
        .join(".claude")
        .join("projects");
    let encoded = encode_cwd(cwd);
    let project_dir = base.join(&encoded);
    if !project_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut entries: Vec<_> = std::fs::read_dir(&project_dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("jsonl"))
        .collect();
    entries.sort_by_key(|e| std::cmp::Reverse(e.metadata().and_then(|m| m.modified()).ok()));
    Ok(entries.into_iter().map(|e| e.path()).collect())
}

fn encode_cwd(cwd: &Path) -> String {
    // Claude Code encodes "/Users/vladimir/Documents/myprojects/prompts"
    // as "-Users-vladimir-Documents-myprojects-prompts"
    let s = cwd.to_string_lossy().replace('/', "-");
    s
}

fn latest_jsonl(dir: &Path) -> Result<Option<PathBuf>> {
    let entries = std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?;
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if let Ok(mtime) = meta.modified() {
                match &best {
                    None => best = Some((mtime, path)),
                    Some((prev, _)) if mtime > *prev => best = Some((mtime, path)),
                    _ => {}
                }
            }
        }
    }
    Ok(best.map(|(_, p)| p))
}

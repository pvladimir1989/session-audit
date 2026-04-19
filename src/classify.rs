//! Classify tool calls into categories. Bash commands are further split by
//! user-configurable regex groups loaded from `~/.config/session_audit.toml`.

use anyhow::Result;
use regex::Regex;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::transcript::ToolCall;

/// Top-level category of a tool call used for coloring and aggregation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    SemanticSearch, // mcp__code-search__search_code
    McpOther,       // other mcp__* servers
    AstIndex,       // Bash: ast-index *
    Grep,           // builtin Grep tool
    Bash(BashKind),
    Read,
    Write,
    Edit,
    TaskMgmt, // TaskCreate/Update/List/Get/Output/Stop
    ToolSearch,
    Monitor,
    Agent,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BashKind {
    /// Matched a named group from config (index into Config.bash_groups).
    Group(usize),
    Other,
}

#[derive(Debug, Clone)]
pub struct Classification {
    pub category: Category,
    /// Human-readable label, e.g. "semantic", "bash.git", "bash.qdrant", "Read".
    pub label: String,
}

pub struct Classifier {
    bash_groups: Vec<(String, Regex)>,
}

impl Classifier {
    pub fn new(config: &Config) -> Result<Self> {
        let mut bash_groups = Vec::new();
        for (name, pattern) in &config.bash_groups {
            let re = Regex::new(pattern)
                .map_err(|e| anyhow::anyhow!("bad regex for bash group `{}`: {}", name, e))?;
            bash_groups.push((name.clone(), re));
        }
        Ok(Self { bash_groups })
    }

    pub fn classify(&self, call: &ToolCall) -> Classification {
        let name = call.name.as_str();

        if let Some(rest) = name.strip_prefix("mcp__") {
            let category = if rest == "code-search__search_code" {
                Category::SemanticSearch
            } else {
                Category::McpOther
            };
            let label = if matches!(category, Category::SemanticSearch) {
                "semantic".to_string()
            } else {
                format!("mcp.{}", rest.split("__").next().unwrap_or(rest))
            };
            return Classification { category, label };
        }

        match name {
            "Grep" => Classification {
                category: Category::Grep,
                label: "grep".into(),
            },
            "Read" => Classification {
                category: Category::Read,
                label: "Read".into(),
            },
            "Write" => Classification {
                category: Category::Write,
                label: "Write".into(),
            },
            "Edit" => Classification {
                category: Category::Edit,
                label: "Edit".into(),
            },
            "Agent" => Classification {
                category: Category::Agent,
                label: "Agent".into(),
            },
            "ToolSearch" => Classification {
                category: Category::ToolSearch,
                label: "ToolSearch".into(),
            },
            "Monitor" => Classification {
                category: Category::Monitor,
                label: "Monitor".into(),
            },
            "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" | "TaskOutput" | "TaskStop" => {
                Classification {
                    category: Category::TaskMgmt,
                    label: "Task*".into(),
                }
            }
            "Bash" => self.classify_bash(call),
            _ => Classification {
                category: Category::Other,
                label: name.to_string(),
            },
        }
    }

    fn classify_bash(&self, call: &ToolCall) -> Classification {
        let cmd = call
            .input
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        // ast-index is still a Bash invocation but classified separately
        if cmd.trim_start().starts_with("ast-index") {
            return Classification {
                category: Category::AstIndex,
                label: "ast-index".into(),
            };
        }

        for (idx, (name, re)) in self.bash_groups.iter().enumerate() {
            if re.is_match(cmd) {
                return Classification {
                    category: Category::Bash(BashKind::Group(idx)),
                    label: format!("bash.{}", name),
                };
            }
        }
        Classification {
            category: Category::Bash(BashKind::Other),
            label: "bash.other".into(),
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    /// Map of group name → regex that matches Bash command.
    pub bash_groups: BTreeMap<String, String>,
    /// Seconds per bucket in timeline/heatmap views.
    pub time_bucket_secs: u64,
    /// Default tab on TUI start. One of summary/timeline/heatmap/flow/diff.
    pub default_tab: String,
}

impl Default for Config {
    fn default() -> Self {
        let mut bash_groups = BTreeMap::new();
        bash_groups.insert("git".into(), "^\\s*git\\b".into());
        bash_groups.insert("qdrant".into(), "curl\\b.*localhost:6333".into());
        bash_groups.insert("ollama".into(), "curl\\b.*localhost:11434".into());
        bash_groups.insert("index".into(), "python3?\\b.*indexer\\.py".into());
        bash_groups.insert("search_cli".into(), "python3?\\b.*search\\.py".into());
        bash_groups.insert("k8s".into(), "^\\s*(kubectl|k9s|helm|microk8s)\\b".into());
        bash_groups.insert("rtk".into(), "^\\s*rtk\\b".into());
        bash_groups.insert("ssh".into(), "^\\s*ssh\\b".into());
        bash_groups.insert(
            "fs".into(),
            "^\\s*(ls|cat|head|tail|mkdir|cp|mv|rm)\\b".into(),
        );
        bash_groups.insert("uv".into(), "^\\s*(uv|uvx)\\b".into());
        bash_groups.insert("docker".into(), "^\\s*(docker|docker-compose)\\b".into());

        Self {
            bash_groups,
            time_bucket_secs: 60,
            default_tab: "summary".into(),
        }
    }
}

pub fn default_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("session_audit.toml"))
}

pub fn load_config() -> Result<Config> {
    let Some(path) = default_config_path() else {
        return Ok(Config::default());
    };
    if !path.exists() {
        return Ok(Config::default());
    }
    let text = std::fs::read_to_string(&path)?;
    let cfg: Config = toml::from_str(&text)?;
    Ok(cfg)
}

//! session_audit — audit Claude Code session transcripts.

mod bucket;
mod classify;
mod context;
mod diff;
mod integrations;
mod rtk;
mod summary;
mod transcript;
mod tui;

use anyhow::{Context, Result};
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "session_audit",
    version,
    about = "Audit Claude Code session transcripts (tool usage, search patterns)."
)]
struct Cli {
    /// Path to a specific .jsonl transcript. If omitted, uses latest in current project.
    transcript: Option<PathBuf>,

    /// Show all sessions in the current project, not just the latest.
    #[arg(long)]
    all: bool,

    /// Print only search-related information (skip full tool counts).
    #[arg(long)]
    search_only: bool,

    /// Explicit summary mode (static text output, default).
    #[arg(long)]
    summary: bool,

    /// Launch interactive TUI (ratatui) with tabs for Summary / Timeline / Heatmap / Flow.
    #[arg(long)]
    tui: bool,

    /// Compare current transcript (A) with another (B) — prints side-by-side summary.
    #[arg(long, value_name = "B.jsonl")]
    compare: Option<PathBuf>,

    /// Open config file in $EDITOR and exit.
    #[arg(long)]
    edit_config: bool,

    /// Print the resolved config path and exit.
    #[arg(long)]
    show_config: bool,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    if cli.show_config {
        match classify::default_config_path() {
            Some(p) => println!("{}", p.display()),
            None => println!("(no config dir resolvable)"),
        }
        return Ok(());
    }

    if cli.edit_config {
        return edit_config();
    }

    let config = classify::load_config().context("loading config")?;
    let classifier = classify::Classifier::new(&config)?;

    let paths = resolve_paths(&cli)?;
    if paths.is_empty() {
        anyhow::bail!(
            "no transcripts found. Tried: {}",
            dirs::home_dir()
                .map(|h| h.join(".claude").join("projects").display().to_string())
                .unwrap_or_default()
        );
    }

    let _ = cli.summary;

    if let Some(other) = &cli.compare {
        if paths.len() > 1 {
            anyhow::bail!("--compare supports a single base session; don't use with --all");
        }
        let path_a = paths.into_iter().next().unwrap();
        let a = transcript::load(&path_a)?;
        let b = transcript::load(other)?;
        diff::render(&a, &b, &classifier);
        return Ok(());
    }

    if cli.tui {
        if paths.len() > 1 {
            anyhow::bail!("--tui supports a single session; don't use with --all");
        }
        let path = paths.into_iter().next().unwrap();
        let session = transcript::load(&path)?;
        return tui::run(&session, &classifier, &config);
    }

    for path in paths {
        let session = transcript::load(&path)?;
        summary::render(
            &session,
            &classifier,
            &summary::Options {
                search_only: cli.search_only,
                show_header: true,
            },
        );
    }

    Ok(())
}

fn resolve_paths(cli: &Cli) -> Result<Vec<PathBuf>> {
    if let Some(path) = &cli.transcript {
        return Ok(vec![path.clone()]);
    }
    let cwd = std::env::current_dir()?;
    if cli.all {
        transcript::all_for_cwd(&cwd)
    } else {
        Ok(transcript::latest_for_cwd(&cwd)?.into_iter().collect())
    }
}

fn edit_config() -> Result<()> {
    let Some(path) = classify::default_config_path() else {
        anyhow::bail!("no config dir");
    };
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, default_config_toml())?;
    }
    let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_string());
    let status = std::process::Command::new(editor).arg(&path).status()?;
    if !status.success() {
        anyhow::bail!("editor exited with {:?}", status.code());
    }
    Ok(())
}

fn default_config_toml() -> &'static str {
    r#"# session_audit config — ~/.config/session_audit.toml
# Bash commands are classified into groups by regex. Order-insensitive.
# Add your own — just invent a name and a regex that matches the command.

time_bucket_secs = 60
default_tab = "summary"

[bash_groups]
git = "^\\s*git\\b"
qdrant = "curl\\b.*localhost:6333"
ollama = "curl\\b.*localhost:11434"
index = "python3?\\b.*indexer\\.py"
search_cli = "python3?\\b.*search\\.py"
k8s = "^\\s*(kubectl|k9s|helm|microk8s)\\b"
rtk = "^\\s*rtk\\b"
ssh = "^\\s*ssh\\b"
fs = "^\\s*(ls|cat|head|tail|mkdir|cp|mv|rm)\\b"
uv = "^\\s*(uv|uvx)\\b"
docker = "^\\s*(docker|docker-compose)\\b"
"#
}

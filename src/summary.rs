//! Non-interactive summary view — what we print when user runs `session_audit --summary`.

use colored::Colorize;
use std::collections::BTreeMap;

use crate::classify::{Category, Classification, Classifier};
use crate::context::{self, HookContext};
use crate::integrations;
use crate::transcript::{Session, ToolCall};

pub struct Options {
    pub search_only: bool,
    pub show_header: bool,
}

pub fn render(session: &Session, classifier: &Classifier, opts: &Options) {
    if opts.show_header {
        print_header(session);
    }

    let hooks = context::load().unwrap_or_default();

    if !opts.search_only {
        print_hook_banner(&hooks);
    }

    let classified: Vec<(Classification, &ToolCall)> = session
        .calls
        .iter()
        .map(|c| (classifier.classify(c), c))
        .collect();

    if !opts.search_only {
        print_tool_counts(&classified, &hooks);
    }

    print_search_breakdown(&classified);

    if !opts.search_only {
        print_bash_breakdown(&classified);
    }

    print_search_calls(&classified);
    print_warnings(&classified);

    if !opts.search_only {
        print_integration_reports(&hooks);
    }
}

fn print_hook_banner(hooks: &HookContext) {
    if !hooks.has_any() {
        return;
    }
    println!(
        "{}",
        "Active hooks (commands in transcript are 'intent'; hooks may rewrite or post-process):"
            .bold()
    );
    let rows: Vec<(String, Vec<String>)> = vec![
        (
            "PreToolUse:Bash".into(),
            hooks
                .pre_tool_bash
                .iter()
                .map(|s| context::short_label(s))
                .collect(),
        ),
        (
            "PreToolUse:other".into(),
            hooks
                .pre_tool_other
                .iter()
                .map(|(m, c)| format!("{}→{}", m, context::short_label(c)))
                .collect(),
        ),
        (
            "PostToolUse".into(),
            hooks
                .post_tool
                .iter()
                .map(|(m, c)| format!("{}→{}", m, context::short_label(c)))
                .collect(),
        ),
        (
            "Stop".into(),
            hooks.stop.iter().map(|s| context::short_label(s)).collect(),
        ),
        (
            "SessionStart".into(),
            hooks
                .session_start
                .iter()
                .map(|s| context::short_label(s))
                .collect(),
        ),
        (
            "UserPromptSubmit".into(),
            hooks
                .user_prompt_submit
                .iter()
                .map(|s| context::short_label(s))
                .collect(),
        ),
    ];
    for (label, items) in rows {
        if items.is_empty() {
            continue;
        }
        let deduped = dedupe_preserve_order(items);
        println!("  {:<18}  {}", label.cyan(), deduped.join(", "));
    }
    if let Some(p) = &hooks.settings_path {
        println!(
            "  {}  {}",
            "source:".dimmed(),
            p.display().to_string().dimmed()
        );
    }
    println!();
}

fn print_integration_reports(hooks: &HookContext) {
    let all = integrations::all_integrations();
    let active = integrations::active(&all, hooks);
    for it in &active {
        if let Some(report) = it.report() {
            println!(
                "{}",
                format!("{} impact ({})", report.name, report.description).bold()
            );
            for line in report.lines {
                println!("  {}", line);
            }
            println!();
        }
    }
}

fn dedupe_preserve_order(items: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        if seen.insert(it.clone()) {
            out.push(it);
        }
    }
    out
}

#[allow(dead_code)]
fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let head: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{}…", head)
    }
}

fn print_header(session: &Session) {
    let file = session
        .path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| session.path.to_string_lossy().to_string());
    println!();
    println!("{}", format!("=== {} ===", file).bold());

    let mut meta = Vec::new();
    if let Some(sid) = &session.session_id {
        meta.push(format!("session={}", &sid[..sid.len().min(8)]));
    }
    if let Some(cwd) = &session.cwd {
        meta.push(format!("cwd={}", cwd));
    }
    if let Some(br) = &session.git_branch {
        meta.push(format!("branch={}", br));
    }
    if let Some(dur) = session.duration() {
        meta.push(format!("duration={}", format_duration(dur)));
    }
    meta.push(format!("calls={}", session.calls.len()));
    if !meta.is_empty() {
        println!("  {}", meta.join("  ").dimmed());
    }
    println!();
}

fn print_tool_counts(classified: &[(Classification, &ToolCall)], hooks: &HookContext) {
    let mut by_name: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_full_name: BTreeMap<String, usize> = BTreeMap::new();
    for (cls, call) in classified {
        *by_name.entry(cls.label.clone()).or_default() += 1;
        *by_full_name.entry(call.name.clone()).or_default() += 1;
    }

    println!("{}", "All tool calls (raw count · name):".bold());
    let mut rows: Vec<_> = by_full_name.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1));

    let bash_hook_tags: Vec<String> = dedupe_preserve_order(
        hooks
            .pre_tool_bash
            .iter()
            .map(|c| context::short_label(c))
            .collect(),
    );

    for (name, count) in &rows {
        let suffix = if name.starts_with("mcp__") {
            "  ←  MCP".green().to_string()
        } else if name == "Bash" && !bash_hook_tags.is_empty() {
            format!(
                "  ←  intercepted by {} hook(s): {}",
                bash_hook_tags.len(),
                bash_hook_tags.join(", ")
            )
            .magenta()
            .to_string()
        } else {
            String::new()
        };
        println!("  {:>4}  {}{}", count, name, suffix);
    }
    println!();
}

fn print_bash_breakdown(classified: &[(Classification, &ToolCall)]) {
    let mut by_group: BTreeMap<String, usize> = BTreeMap::new();
    for (cls, _) in classified {
        if matches!(cls.category, Category::Bash(_)) || matches!(cls.category, Category::AstIndex) {
            *by_group.entry(cls.label.clone()).or_default() += 1;
        }
    }
    if by_group.is_empty() {
        return;
    }
    println!("{}", "Bash groups:".bold());
    let total: usize = by_group.values().sum();
    let mut rows: Vec<_> = by_group.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1));
    for (name, count) in rows {
        let pct = 100.0 * count as f64 / total.max(1) as f64;
        println!("  {:>4} ({:5.1}%)  {}", count, pct, name);
    }
    println!();
}

fn print_search_breakdown(classified: &[(Classification, &ToolCall)]) {
    let mut sem = 0usize;
    let mut astidx = 0usize;
    let mut grep = 0usize;
    for (cls, _) in classified {
        match cls.category {
            Category::SemanticSearch => sem += 1,
            Category::AstIndex => astidx += 1,
            Category::Grep => grep += 1,
            _ => {}
        }
    }
    let total = sem + astidx + grep;
    let denom = total.max(1) as f64;

    println!("{}", "Search-call breakdown:".bold());
    println!(
        "  {:10}  {:3}  ({:5.1}%)",
        "semantic".green(),
        sem,
        100.0 * sem as f64 / denom
    );
    println!(
        "  {:10}  {:3}  ({:5.1}%)",
        "ast-index".cyan(),
        astidx,
        100.0 * astidx as f64 / denom
    );
    println!(
        "  {:10}  {:3}  ({:5.1}%)",
        "grep".yellow(),
        grep,
        100.0 * grep as f64 / denom
    );
    println!();
}

fn print_search_calls(classified: &[(Classification, &ToolCall)]) {
    let mut rows: Vec<(String, String, Option<chrono::DateTime<chrono::Utc>>)> = Vec::new();
    for (cls, call) in classified {
        match cls.category {
            Category::SemanticSearch => {
                let q = call
                    .input
                    .get("query")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?");
                let coll = call
                    .input
                    .get("collection")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?");
                rows.push((
                    "semantic".into(),
                    format!("[{}] {}", coll, q),
                    call.timestamp,
                ));
            }
            Category::AstIndex => {
                let cmd = call
                    .input
                    .get("command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?");
                rows.push((
                    "ast-index".into(),
                    cmd.chars().take(160).collect(),
                    call.timestamp,
                ));
            }
            Category::Grep => {
                let pat = call
                    .input
                    .get("pattern")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?");
                rows.push(("grep".into(), pat.to_string(), call.timestamp));
            }
            _ => {}
        }
    }
    if rows.is_empty() {
        return;
    }
    println!("{}", "Search calls (in order):".bold());
    for (kind, detail, ts) in rows {
        let icon = match kind.as_str() {
            "semantic" => "🧠",
            "ast-index" => "🌳",
            _ => "🔍",
        };
        let ts_str = ts
            .map(|t| t.format("%H:%M:%S").to_string())
            .unwrap_or_else(|| "--:--:--".into());
        let colored_kind = match kind.as_str() {
            "semantic" => kind.green(),
            "ast-index" => kind.cyan(),
            _ => kind.yellow(),
        };
        let shortened: String = detail.chars().take(140).collect();
        println!(
            "  {} [{}] {:10}  {}",
            icon,
            ts_str.dimmed(),
            colored_kind,
            shortened
        );
    }
    println!();
}

fn print_warnings(classified: &[(Classification, &ToolCall)]) {
    let (mut sem, mut grep, mut astidx) = (0usize, 0usize, 0usize);
    let mut has_mcp_of_any_kind = false;
    for (cls, _) in classified {
        match cls.category {
            Category::SemanticSearch => sem += 1,
            Category::Grep => grep += 1,
            Category::AstIndex => astidx += 1,
            _ => {}
        }
        if matches!(cls.category, Category::SemanticSearch | Category::McpOther) {
            has_mcp_of_any_kind = true;
        }
    }

    let mut warnings = Vec::new();
    if grep > 10 && sem == 0 {
        warnings.push(
            "Много grep при нуле semantic — возможно MCP code-search не подключён или модель забывает его звать."
                .to_string(),
        );
    }
    if astidx == 0 && grep > 5 {
        warnings.push("Ни одного ast-index — плагин может быть не активен в проекте.".to_string());
    }
    if sem == 0 && grep == 0 && astidx == 0 && !has_mcp_of_any_kind {
        // purely non-search session — not a warning
    }

    for w in warnings {
        println!("{}  {}", "⚠".red(), w.red());
    }
}

fn format_duration(d: chrono::Duration) -> String {
    let total = d.num_seconds().max(0);
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{}h {}m", h, m)
    } else if m > 0 {
        format!("{}m {}s", m, s)
    } else {
        format!("{}s", s)
    }
}

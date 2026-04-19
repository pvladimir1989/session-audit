//! Side-by-side diff of two sessions. Plain-text output, suited to pipes.

use std::collections::BTreeMap;

use colored::Colorize;

use crate::classify::{Category, Classifier};
use crate::transcript::Session;

pub fn render(a: &Session, b: &Session, classifier: &Classifier) {
    let label_a = session_short_label(a);
    let label_b = session_short_label(b);

    println!();
    println!(
        "{}",
        format!("=== diff  A: {}   vs   B: {} ===", label_a, label_b).bold()
    );
    println!();

    render_meta_row(a, b);
    render_tool_counts(a, b);
    render_search_summary(a, b, classifier);
}

fn session_short_label(s: &Session) -> String {
    let file = s
        .path
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let id = s
        .session_id
        .as_deref()
        .map(|x| &x[..x.len().min(8)])
        .unwrap_or("?");
    format!("{} ({})", id, file)
}

fn render_meta_row(a: &Session, b: &Session) {
    let dur_a = a
        .duration()
        .map(format_duration)
        .unwrap_or_else(|| "?".into());
    let dur_b = b
        .duration()
        .map(format_duration)
        .unwrap_or_else(|| "?".into());

    println!("{}", "Metadata:".bold());
    two_col(
        "calls",
        &a.calls.len().to_string(),
        &b.calls.len().to_string(),
    );
    two_col("duration", &dur_a, &dur_b);
    two_col(
        "branch",
        a.git_branch.as_deref().unwrap_or("?"),
        b.git_branch.as_deref().unwrap_or("?"),
    );
    println!();
}

fn render_tool_counts(a: &Session, b: &Session) {
    let mut ca: BTreeMap<String, usize> = BTreeMap::new();
    let mut cb: BTreeMap<String, usize> = BTreeMap::new();
    for c in &a.calls {
        *ca.entry(c.name.clone()).or_default() += 1;
    }
    for c in &b.calls {
        *cb.entry(c.name.clone()).or_default() += 1;
    }

    // union of keys
    let mut keys: Vec<String> = ca.keys().chain(cb.keys()).cloned().collect();
    keys.sort();
    keys.dedup();
    keys.sort_by(|k1, k2| {
        let total = |k: &String| ca.get(k).copied().unwrap_or(0) + cb.get(k).copied().unwrap_or(0);
        total(k2).cmp(&total(k1))
    });

    println!("{}", "Tool counts:".bold());
    println!("  {:<32}  {:>5}   {:>5}   {}", "tool", "A", "B", "Δ");
    for k in keys {
        let va = ca.get(&k).copied().unwrap_or(0);
        let vb = cb.get(&k).copied().unwrap_or(0);
        let diff = vb as i64 - va as i64;
        let diff_str = match diff.cmp(&0) {
            std::cmp::Ordering::Greater => format!("+{}", diff).green().to_string(),
            std::cmp::Ordering::Less => format!("{}", diff).red().to_string(),
            _ => "0".dimmed().to_string(),
        };
        let mcp = if k.starts_with("mcp__") {
            "  ← MCP"
        } else {
            ""
        };
        println!(
            "  {:<32}  {:>5}   {:>5}   {:>10}{}",
            k, va, vb, diff_str, mcp
        );
    }
    println!();
}

fn render_search_summary(a: &Session, b: &Session, classifier: &Classifier) {
    let counts = |s: &Session| -> (usize, usize, usize) {
        let mut sem = 0usize;
        let mut ai = 0usize;
        let mut gr = 0usize;
        for call in &s.calls {
            match classifier.classify(call).category {
                Category::SemanticSearch => sem += 1,
                Category::AstIndex => ai += 1,
                Category::Grep => gr += 1,
                _ => {}
            }
        }
        (sem, ai, gr)
    };
    let (sa, ai_a, ga) = counts(a);
    let (sb, ai_b, gb) = counts(b);

    println!("{}", "Search:".bold());
    two_col_colored("semantic".green(), &sa.to_string(), &sb.to_string());
    two_col_colored("ast-index".cyan(), &ai_a.to_string(), &ai_b.to_string());
    two_col_colored("grep".yellow(), &ga.to_string(), &gb.to_string());
    println!();
}

fn two_col(label: &str, a: &str, b: &str) {
    println!("  {:<12}  A: {:<24}  B: {:<24}", label, a, b);
}
fn two_col_colored(label: colored::ColoredString, a: &str, b: &str) {
    println!("  {:<12}  A: {:<24}  B: {:<24}", label, a, b);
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

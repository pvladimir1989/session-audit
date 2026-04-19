//! Integration with RTK (Rust Token Killer). Parses `rtk gain --history --project`
//! to surface: (a) overall token-saving impact of this project scope and
//! (b) per-command-template savings, so each Bash call in the transcript can
//! be annotated with "RTK saved X%".
//!
//! Silently degrades when RTK is missing or emits unexpected output.

use std::collections::HashMap;
use std::process::Command;

#[derive(Debug, Clone, Default)]
pub struct RtkImpact {
    pub available: bool,
    pub total_commands: u64,
    pub total_saved: u64,
    pub avg_pct: f64,
    pub top: Vec<RtkTopEntry>,
    /// template prefix (as RTK prints it, possibly truncated to 25 chars) → entry
    template_index: HashMap<String, RtkTopEntry>,
}

#[derive(Debug, Clone)]
pub struct RtkTopEntry {
    pub template: String, // e.g. "rtk ls -la /Users/vla..."
    pub count: u32,
    pub saved_tokens: u64,
    pub avg_pct: f64,
    pub avg_time_ms: u64,
}

impl RtkImpact {
    /// Best-effort match of a transcript command to an RTK template.
    /// RTK's "By Command" table prints the rewritten form (prefixed `rtk `) and
    /// truncates to 25 chars with `...`. We strip the `rtk ` prefix and do
    /// prefix-match: the transcript command starting with the template's
    /// non-truncated portion.
    pub fn lookup(&self, raw_cmd: &str) -> Option<&RtkTopEntry> {
        let needle = raw_cmd.trim();
        // Try increasingly shorter prefixes: some templates are truncated (end with ...).
        for (tmpl_key, entry) in &self.template_index {
            if tmpl_key.is_empty() {
                continue;
            }
            if needle.starts_with(tmpl_key) {
                return Some(entry);
            }
        }
        None
    }
}

pub fn load() -> RtkImpact {
    let Some(output) = run_rtk() else {
        return RtkImpact::default();
    };

    let mut impact = RtkImpact {
        available: true,
        ..Default::default()
    };

    parse_summary(&output, &mut impact);
    parse_by_command(&output, &mut impact);

    impact
}

fn run_rtk() -> Option<String> {
    let out = Command::new("rtk")
        .args(["gain", "--history", "--project"])
        .env("NO_COLOR", "1")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn parse_summary(text: &str, impact: &mut RtkImpact) {
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Total commands:") {
            if let Ok(n) = rest.trim().replace(',', "").parse::<u64>() {
                impact.total_commands = n;
            }
        } else if let Some(rest) = line.strip_prefix("Tokens saved:") {
            // "408.8K (96.9%)"
            let rest = rest.trim();
            if let Some((num, pct)) = rest.split_once('(') {
                impact.total_saved = parse_k_number(num.trim());
                impact.avg_pct = pct
                    .trim_end_matches([')', '%', ' '])
                    .parse::<f64>()
                    .unwrap_or(0.0);
            }
        }
    }
}

fn parse_by_command(text: &str, impact: &mut RtkImpact) {
    let mut in_table = false;
    let mut passed_sep = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("By Command") {
            in_table = true;
            passed_sep = false;
            continue;
        }
        if !in_table {
            continue;
        }
        if trimmed.starts_with("──") {
            passed_sep = !passed_sep;
            if !passed_sep {
                // second ruler — end of table
                break;
            }
            continue;
        }
        if trimmed.starts_with("#") || trimmed.is_empty() {
            continue;
        }
        if let Some(entry) = parse_by_command_row(trimmed) {
            let key = template_match_key(&entry.template);
            impact.template_index.insert(key, entry.clone());
            impact.top.push(entry);
        }
    }
}

/// Row format:
///  " 1.  rtk:toml ps aux               5  193.9K   97.7%    75ms  ██████████"
/// Columns are space-separated but command may contain spaces. We split from
/// the right: last 4 columns are count | saved | pct | time | bar, separated
/// by 2+ spaces.
fn parse_by_command_row(line: &str) -> Option<RtkTopEntry> {
    // drop trailing "Impact" bar (any block chars + remaining spaces)
    let line = strip_trailing_bar(line);
    // leading "  N. " — strip it
    let line =
        line.trim_start_matches(|c: char| c.is_whitespace() || c.is_ascii_digit() || c == '.');

    // tokenize right side: time, pct, saved, count (reversed)
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 5 {
        return None;
    }
    let time_ms_tok = tokens[tokens.len() - 1];
    let pct_tok = tokens[tokens.len() - 2];
    let saved_tok = tokens[tokens.len() - 3];
    let count_tok = tokens[tokens.len() - 4];

    let avg_time_ms = parse_time_ms(time_ms_tok)?;
    let avg_pct = pct_tok.trim_end_matches('%').parse::<f64>().ok()?;
    let saved = parse_k_number(saved_tok);
    let count = count_tok.parse::<u32>().ok()?;

    let template = tokens[..tokens.len() - 4].join(" ").trim().to_string();

    Some(RtkTopEntry {
        template,
        count,
        saved_tokens: saved,
        avg_pct,
        avg_time_ms,
    })
}

fn strip_trailing_bar(line: &str) -> String {
    let bar_chars = ['█', '▓', '▒', '░'];
    line.chars()
        .rev()
        .skip_while(|c| bar_chars.contains(c) || c.is_whitespace())
        .collect::<String>()
        .chars()
        .rev()
        .collect()
}

fn parse_time_ms(tok: &str) -> Option<u64> {
    let tok = tok.trim();
    if let Some(rest) = tok.strip_suffix("ms") {
        return rest.parse::<u64>().ok();
    }
    if let Some(rest) = tok.strip_suffix("s") {
        let secs = rest.parse::<f64>().ok()?;
        return Some((secs * 1000.0) as u64);
    }
    None
}

fn parse_k_number(s: &str) -> u64 {
    // "193.9K" | "408K" | "9.5K" | "193" | "1.2M" | "408,787"
    let s = s.trim().replace(',', "");
    let (num_part, mult) = if let Some(rest) = s.strip_suffix('K') {
        (rest, 1_000.0)
    } else if let Some(rest) = s.strip_suffix('M') {
        (rest, 1_000_000.0)
    } else {
        (s.as_str(), 1.0)
    };
    num_part
        .parse::<f64>()
        .map(|n| (n * mult) as u64)
        .unwrap_or(0)
}

/// Extract the non-truncated prefix of a template to use as a matching key.
/// "rtk ls -la /Users/vla..."  → "ls -la /Users/vla"
/// "rtk:toml ps aux"           → "ps aux"
/// "rtk read"                  → "read"
fn template_match_key(template: &str) -> String {
    let tmpl = template.trim();
    let tmpl = tmpl
        .strip_prefix("rtk:toml ")
        .or_else(|| tmpl.strip_prefix("rtk:yaml "))
        .or_else(|| tmpl.strip_prefix("rtk "))
        .unwrap_or(tmpl);
    tmpl.trim_end_matches('.').to_string()
}

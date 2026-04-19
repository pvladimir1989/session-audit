//! TUI Summary tab — tool count bars + search breakdown + search call log.

use std::collections::BTreeMap;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, Paragraph};
use ratatui::Frame;

use crate::classify::{Category, Classification, Classifier};
use crate::context::{self, HookContext};
use crate::integrations;
use crate::transcript::{Session, ToolCall};

pub fn render(f: &mut Frame, area: Rect, session: &Session, classifier: &Classifier, scroll: u16) {
    let hooks = context::load().unwrap_or_default();

    let has_banner = hooks.has_any();
    let banner_h = if has_banner { 6u16 } else { 0 };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(banner_h),
            Constraint::Percentage(40),
            Constraint::Percentage(25),
            Constraint::Min(0),
        ])
        .split(area);

    let classified: Vec<(Classification, &ToolCall)> = session
        .calls
        .iter()
        .map(|c| (classifier.classify(c), c))
        .collect();

    if has_banner {
        draw_hook_banner(f, chunks[0], &hooks);
    }
    draw_tool_counts(f, chunks[1], session, &hooks);
    draw_search_breakdown(f, chunks[2], &classified);
    draw_search_log(f, chunks[3], &classified, scroll);
}

fn draw_hook_banner(f: &mut Frame, area: Rect, hooks: &HookContext) {
    let mut lines: Vec<Line> = Vec::new();

    let bash_tags = dedupe(
        hooks
            .pre_tool_bash
            .iter()
            .map(|c| context::short_label(c))
            .collect(),
    );
    if !bash_tags.is_empty() {
        lines.push(Line::from(vec![
            Span::styled(
                "Bash  ",
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("→ "),
            Span::styled(
                bash_tags.join(", "),
                Style::default().fg(Color::LightMagenta),
            ),
            Span::raw("  (PreToolUse:Bash hooks — they may rewrite commands)"),
        ]));
    }

    // Other hooks as one more line, if any
    let mut other: Vec<String> = Vec::new();
    for (m, c) in &hooks.pre_tool_other {
        other.push(format!("{}→{}", m, context::short_label(c)));
    }
    for (m, c) in &hooks.post_tool {
        other.push(format!("post:{}→{}", m, context::short_label(c)));
    }
    for c in &hooks.stop {
        other.push(format!("stop→{}", context::short_label(c)));
    }
    let other = dedupe(other);
    if !other.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("Other ", Style::default().fg(Color::Cyan)),
            Span::raw("→ "),
            Span::styled(other.join(", "), Style::default().fg(Color::DarkGray)),
        ]));
    }

    // Known integrations row (RTK, future X, Y...)
    let all = integrations::all_integrations();
    let active = integrations::active(&all, hooks);
    if !active.is_empty() {
        let mut spans: Vec<Span> = vec![Span::styled("Known ", Style::default().fg(Color::Green))];
        spans.push(Span::raw("→ "));
        for (i, it) in active.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(", "));
            }
            let label = if let Some(r) = it.report() {
                format!(
                    "{} (active, {})",
                    it.name(),
                    r.lines.first().cloned().unwrap_or_default()
                )
            } else {
                format!("{} (active, no stats)", it.name())
            };
            spans.push(Span::styled(label, Style::default().fg(Color::Green)));
        }
        lines.push(Line::from(spans));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Hook context (what happens around every tool call) ");
    let para = Paragraph::new(lines).block(block);
    f.render_widget(para, area);
}

fn dedupe(items: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        if seen.insert(it.clone()) {
            out.push(it);
        }
    }
    out
}

fn draw_tool_counts(f: &mut Frame, area: Rect, session: &Session, hooks: &HookContext) {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for c in &session.calls {
        *counts.entry(c.name.clone()).or_default() += 1;
    }
    let mut rows: Vec<_> = counts.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1));

    let max = rows.first().map(|(_, v)| *v).unwrap_or(1).max(1);

    let bash_hook_tags = dedupe(
        hooks
            .pre_tool_bash
            .iter()
            .map(|c| context::short_label(c))
            .collect(),
    );
    let bash_marker_text = if !bash_hook_tags.is_empty() {
        format!(" ← via {}", bash_hook_tags.join(", "))
    } else {
        String::new()
    };
    let mcp_marker_text = " ← MCP".to_string();

    // Fixed columns: count(6) + label(30) + marker(max of both markers) + gap(2)
    // Bar takes whatever is left — and is drawn LAST, so markers stay visible.
    let name_col = 30usize;
    let marker_col = bash_marker_text
        .chars()
        .count()
        .max(mcp_marker_text.chars().count())
        .max(10);
    let gap = 2usize;
    let fixed = 6 + name_col + marker_col + gap;
    let usable_width = (area.width as usize).saturating_sub(fixed + 2); // -2 for block borders

    let items: Vec<ListItem> = rows
        .iter()
        .map(|(name, count)| {
            let bar_len = ((*count as f64 / max as f64) * usable_width as f64) as usize;
            let bar: String = "█".repeat(bar_len.max(1));
            let is_mcp = name.starts_with("mcp__");
            let is_semantic = name == "mcp__code-search__search_code";
            let bar_color = if is_semantic {
                Color::Green
            } else if is_mcp {
                Color::LightGreen
            } else if name == "Grep" {
                Color::Yellow
            } else if name == "Bash" {
                Color::White
            } else if name == "Edit" || name == "Write" || name == "Read" {
                Color::Blue
            } else {
                Color::DarkGray
            };
            let (marker, marker_style) = if is_mcp {
                (
                    mcp_marker_text.clone(),
                    Style::default().fg(Color::LightGreen),
                )
            } else if name == "Bash" && !bash_marker_text.is_empty() {
                (
                    bash_marker_text.clone(),
                    Style::default().fg(Color::Magenta),
                )
            } else {
                (String::new(), Style::default())
            };

            // Pad the label column to name_col chars and marker to marker_col chars
            // so the bar always starts at the same x across rows.
            let name_padded: String = {
                let mut s = name.clone();
                if s.chars().count() > name_col {
                    s = s.chars().take(name_col - 1).collect::<String>() + "…";
                }
                format!("{:<w$}", s, w = name_col)
            };
            let marker_padded: String = format!("{:<w$}", marker, w = marker_col);

            ListItem::new(Line::from(vec![
                Span::styled(format!("{:>4}  ", count), Style::default().fg(Color::Cyan)),
                Span::raw(name_padded),
                Span::styled(marker_padded, marker_style),
                Span::raw("  "),
                Span::styled(bar, Style::default().fg(bar_color)),
            ]))
        })
        .collect();

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Tool call counts ");
    let list = List::new(items).block(block);
    f.render_widget(list, area);
}

fn draw_search_breakdown(f: &mut Frame, area: Rect, classified: &[(Classification, &ToolCall)]) {
    let (mut sem, mut astidx, mut grep) = (0usize, 0usize, 0usize);
    for (cls, _) in classified {
        match cls.category {
            Category::SemanticSearch => sem += 1,
            Category::AstIndex => astidx += 1,
            Category::Grep => grep += 1,
            _ => {}
        }
    }
    let total = (sem + astidx + grep).max(1);
    let width = area.width.saturating_sub(30) as usize;

    let bar = |count: usize, color: Color, label: &str| -> Line<'static> {
        let pct = count as f64 / total as f64;
        let n = ((pct * width as f64) as usize).max(if count > 0 { 1 } else { 0 });
        Line::from(vec![
            Span::styled(
                format!("{:>10}  ", label.to_string()),
                Style::default().fg(color),
            ),
            Span::styled(format!("{:>3}  ", count), Style::default().fg(Color::Cyan)),
            Span::styled("█".repeat(n), Style::default().fg(color)),
            Span::raw(format!("  {:5.1}%", 100.0 * pct)),
        ])
    };

    let items = vec![
        ListItem::new(bar(sem, Color::Green, "semantic")),
        ListItem::new(bar(astidx, Color::Cyan, "ast-index")),
        ListItem::new(bar(grep, Color::Yellow, "grep")),
    ];

    let mut warning: Option<Line<'static>> = None;
    if grep > 10 && sem == 0 {
        warning = Some(Line::from(vec![Span::styled(
            "⚠ Много grep, ноль semantic — MCP, возможно, не подключён",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )]));
    }
    let mut items_final = items;
    if let Some(w) = warning {
        items_final.push(ListItem::new(w));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Search breakdown ");
    let list = List::new(items_final).block(block);
    f.render_widget(list, area);
}

fn draw_search_log(
    f: &mut Frame,
    area: Rect,
    classified: &[(Classification, &ToolCall)],
    scroll: u16,
) {
    let mut lines: Vec<Line> = Vec::new();
    for (cls, call) in classified {
        let (icon, label_color, detail) = match cls.category {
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
                ("🧠", Color::Green, format!("[{}] {}", coll, q))
            }
            Category::AstIndex => {
                let cmd = call
                    .input
                    .get("command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?");
                ("🌳", Color::Cyan, cmd.chars().take(160).collect())
            }
            Category::Grep => {
                let pat = call
                    .input
                    .get("pattern")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?");
                ("🔍", Color::Yellow, pat.to_string())
            }
            _ => continue,
        };
        let ts = call
            .timestamp
            .map(|t| t.format("%H:%M:%S").to_string())
            .unwrap_or_else(|| "--:--:--".into());
        let shortened: String = detail.chars().take(200).collect();
        lines.push(Line::from(vec![
            Span::raw(format!("{} ", icon)),
            Span::styled(format!("[{}] ", ts), Style::default().fg(Color::DarkGray)),
            Span::styled(
                format!("{:10} ", cls.label),
                Style::default().fg(label_color),
            ),
            Span::raw(shortened),
        ]));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Search calls (scroll: ↑↓/jk) ");
    let para = Paragraph::new(lines).block(block).scroll((scroll, 0));
    f.render_widget(para, area);
}

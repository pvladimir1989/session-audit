//! TUI Flow tab — horizontal ribbon of tool calls + transition edge list.

use std::collections::BTreeMap;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, ListItem, Paragraph, Row, Table};
use ratatui::Frame;

use crate::classify::{BashKind, Category, Classification, Classifier};
use crate::transcript::{Session, ToolCall};

pub struct FlowState {
    pub cursor: usize,
    pub ribbon_offset: usize,
}

pub fn render(
    f: &mut Frame,
    area: Rect,
    session: &Session,
    classifier: &Classifier,
    state: &FlowState,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // ribbon overview
            Constraint::Min(8),    // sequence list (the actual flow)
            Constraint::Length(9), // transitions table
        ])
        .split(area);

    let classified: Vec<(Classification, &ToolCall)> = session
        .calls
        .iter()
        .map(|c| (classifier.classify(c), c))
        .collect();

    draw_ribbon(f, chunks[0], &classified, state);
    draw_sequence(f, chunks[1], &classified, state);
    draw_transitions(f, chunks[2], &classified);
}

fn draw_ribbon(
    f: &mut Frame,
    area: Rect,
    classified: &[(Classification, &ToolCall)],
    state: &FlowState,
) {
    if classified.is_empty() {
        let block = Block::default().borders(Borders::ALL).title(" Flow ");
        f.render_widget(block, area);
        return;
    }

    let cell_width = 2u16;
    let inner_width = area.width.saturating_sub(2) as usize;
    let visible = (inner_width / cell_width as usize).max(1);

    let total = classified.len();
    let cursor = state.cursor.min(total - 1);
    let offset = center_offset(cursor, visible, total, state.ribbon_offset);

    let mut spans: Vec<Span<'static>> = Vec::with_capacity(visible);
    for i in 0..visible {
        let idx = offset + i;
        if idx >= total {
            break;
        }
        let (cls, _) = &classified[idx];
        let color = category_color(cls.category);
        let glyph: &str = if idx == cursor { "█▌" } else { "▌▏" };
        spans.push(Span::styled(
            glyph.to_string(),
            Style::default().fg(color).add_modifier(if idx == cursor {
                Modifier::BOLD
            } else {
                Modifier::empty()
            }),
        ));
    }

    let cursor_label = format!(
        " Flow — call {}/{}  [←/→ move · Home/End jump] ",
        cursor + 1,
        total
    );
    let block = Block::default().borders(Borders::ALL).title(cursor_label);
    let para = Paragraph::new(Line::from(spans)).block(block);
    f.render_widget(para, area);
}

fn draw_sequence(
    f: &mut Frame,
    area: Rect,
    classified: &[(Classification, &ToolCall)],
    state: &FlowState,
) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Sequence — step-by-step tool calls (cursor highlighted) ");

    if classified.is_empty() {
        f.render_widget(block, area);
        return;
    }

    let total = classified.len();
    let cursor = state.cursor.min(total - 1);

    // Inner height minus borders.
    let visible_rows = area.height.saturating_sub(2) as usize;
    if visible_rows == 0 {
        f.render_widget(block, area);
        return;
    }

    // Window the cursor near the middle, clamp to [0, total).
    let half = visible_rows / 2;
    let start = cursor
        .saturating_sub(half)
        .min(total.saturating_sub(visible_rows).max(0));
    let end = (start + visible_rows).min(total);

    let name_width: usize = 18;
    let preview_budget: usize =
        area.width.saturating_sub((name_width as u16) + 14 + 3 + 2) as usize; // timestamp + marker + borders

    let lines: Vec<Line> = (start..end)
        .map(|idx| {
            let (cls, call) = &classified[idx];
            let is_cursor = idx == cursor;
            let ts = call
                .timestamp
                .map(|t| t.format("%H:%M:%S").to_string())
                .unwrap_or_else(|| "--:--:--".into());

            // Short preview text by tool name
            let preview = one_line_preview(call);
            let preview_trimmed: String = preview.chars().take(preview_budget.max(10)).collect();

            let arrow = if is_cursor { "▶ " } else { "  " };
            let n_col = format!("{:>4}", idx + 1);
            let tool_name: String = call.name.chars().take(name_width).collect();
            let tool_padded = format!("{:<w$}", tool_name, w = name_width);

            let color = category_color(cls.category);
            let base_style = Style::default().fg(color);
            let row_style = if is_cursor {
                Style::default()
                    .fg(Color::Black)
                    .bg(color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };

            Line::from(vec![
                Span::styled(
                    arrow.to_string(),
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(n_col, row_style),
                Span::styled(" ".to_string(), row_style),
                Span::styled(
                    format!("{}", ts),
                    if is_cursor {
                        row_style
                    } else {
                        Style::default().fg(Color::DarkGray)
                    },
                ),
                Span::styled(
                    format!(" {} ", category_icon(cls.category)),
                    if is_cursor { row_style } else { base_style },
                ),
                Span::styled(
                    tool_padded,
                    if is_cursor {
                        row_style
                    } else {
                        base_style.add_modifier(Modifier::BOLD)
                    },
                ),
                Span::styled(" │ ".to_string(), Style::default().fg(Color::DarkGray)),
                Span::styled(
                    preview_trimmed,
                    if is_cursor {
                        row_style
                    } else {
                        Style::default().fg(Color::White)
                    },
                ),
            ])
        })
        .collect();

    // Scroll indicator in the title
    let title = format!(
        " Sequence  {}/{}  (↑↓/jk — step, ←→/hl — step, Shift=×10, Home/End) ",
        cursor + 1,
        total
    );
    let block = Block::default().borders(Borders::ALL).title(title);

    let para = Paragraph::new(lines).block(block);
    f.render_widget(para, area);
}

fn one_line_preview(call: &ToolCall) -> String {
    let get = |k: &str| {
        call.input
            .get(k)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let raw = match call.name.as_str() {
        "Bash" => get("command").unwrap_or_default(),
        "Read" | "Write" => get("file_path").unwrap_or_default(),
        "Edit" => {
            let fp = get("file_path").unwrap_or_default();
            let old = get("old_string").unwrap_or_default();
            format!(
                "{}  « {} »",
                fp,
                old.lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(60)
                    .collect::<String>()
            )
        }
        "Grep" => format!("/{}/", get("pattern").unwrap_or_default()),
        "Glob" => get("pattern").unwrap_or_default(),
        n if n.starts_with("mcp__code-search__") => {
            let q = get("query").unwrap_or_default();
            let coll = get("collection").unwrap_or_default();
            format!("[{}] {}", coll, q)
        }
        "TaskCreate" | "TaskUpdate" => get("subject")
            .or_else(|| get("description"))
            .unwrap_or_default(),
        _ => serde_json::to_string(&call.input).unwrap_or_default(),
    };
    raw.replace('\n', " ⏎ ")
}

fn category_icon(c: Category) -> char {
    match c {
        Category::SemanticSearch => '🧠',
        Category::McpOther => '⚙',
        Category::AstIndex => '🌳',
        Category::Grep => '🔍',
        Category::Read => '📖',
        Category::Write => '✍',
        Category::Edit => '✎',
        Category::Bash(_) => '▶',
        Category::TaskMgmt => '☐',
        Category::ToolSearch => '❓',
        Category::Monitor => '👁',
        Category::Agent => '🤖',
        Category::Other => '·',
    }
}

fn draw_transitions(f: &mut Frame, area: Rect, classified: &[(Classification, &ToolCall)]) {
    // Count tool→tool transitions by label.
    let mut edges: BTreeMap<(String, String), usize> = BTreeMap::new();
    for pair in classified.windows(2) {
        let a = pair[0].0.label.clone();
        let b = pair[1].0.label.clone();
        *edges.entry((a, b)).or_default() += 1;
    }
    let mut rows: Vec<((String, String), usize)> = edges.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1));
    let rows = rows.into_iter().take(30);

    let header = Row::new(vec![
        Cell::from("FROM").style(Style::default().fg(Color::DarkGray)),
        Cell::from("→").style(Style::default().fg(Color::DarkGray)),
        Cell::from("TO").style(Style::default().fg(Color::DarkGray)),
        Cell::from("COUNT").style(Style::default().fg(Color::DarkGray)),
    ]);

    let table_rows: Vec<Row> = rows
        .map(|((from, to), count)| {
            Row::new(vec![
                Cell::from(from).style(Style::default().fg(Color::White)),
                Cell::from("→").style(Style::default().fg(Color::DarkGray)),
                Cell::from(to).style(Style::default().fg(Color::White)),
                Cell::from(format!("{}", count)).style(Style::default().fg(Color::Cyan)),
            ])
        })
        .collect();

    let table = Table::new(
        table_rows,
        [
            Constraint::Length(18),
            Constraint::Length(3),
            Constraint::Length(18),
            Constraint::Length(8),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Transitions (top 30) "),
    );
    f.render_widget(table, area);
}

fn center_offset(cursor: usize, visible: usize, total: usize, requested: usize) -> usize {
    // If user has scrolled manually (requested > 0) honor it but clamp.
    if requested > 0 {
        return requested.min(total.saturating_sub(1));
    }
    let half = visible / 2;
    cursor
        .saturating_sub(half)
        .min(total.saturating_sub(visible.max(1)))
}

pub fn category_color(c: Category) -> Color {
    match c {
        Category::SemanticSearch => Color::Green,
        Category::McpOther => Color::LightGreen,
        Category::AstIndex => Color::Cyan,
        Category::Grep => Color::Yellow,
        Category::Read => Color::Blue,
        Category::Write | Category::Edit => Color::LightBlue,
        Category::Bash(BashKind::Group(_)) => Color::Magenta,
        Category::Bash(BashKind::Other) => Color::White,
        Category::TaskMgmt => Color::DarkGray,
        Category::ToolSearch => Color::Gray,
        Category::Monitor => Color::LightMagenta,
        Category::Agent => Color::LightCyan,
        Category::Other => Color::DarkGray,
    }
}

/// Allow `Vec<ListItem>`-style legends to share the mapping without exposing
/// category internals; kept here for future Legend widget.
#[allow(dead_code)]
pub fn legend() -> Vec<ListItem<'static>> {
    let entries: [(Category, &str); 7] = [
        (Category::SemanticSearch, "semantic (MCP)"),
        (Category::AstIndex, "ast-index"),
        (Category::Grep, "grep"),
        (Category::Read, "Read"),
        (Category::Edit, "Edit/Write"),
        (Category::Bash(BashKind::Group(0)), "Bash (grouped)"),
        (Category::Bash(BashKind::Other), "Bash (other)"),
    ];
    entries
        .iter()
        .map(|(c, label)| {
            ListItem::new(Line::from(vec![
                Span::styled("██ ", Style::default().fg(category_color(*c))),
                Span::raw(label.to_string()),
            ]))
        })
        .collect()
}

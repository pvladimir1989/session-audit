//! TUI Heatmap tab — matrix of category × time bucket with density colors.

use std::collections::BTreeMap;

use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Row, Table};
use ratatui::Frame;

use crate::bucket::TimeBucket;
use crate::classify::{BashKind, Category};

pub fn render(f: &mut Frame, area: Rect, buckets: &[TimeBucket], bucket_secs: u64, _scroll: u16) {
    if buckets.is_empty() {
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Heatmap (no timestamps) ");
        f.render_widget(block, area);
        return;
    }

    // Aggregate per-category totals per bucket (stable order of categories).
    let mut matrix: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, bucket) in buckets.iter().enumerate() {
        for (cat, count) in &bucket.counts {
            let label = category_label(*cat);
            let row = matrix
                .entry(label)
                .or_insert_with(|| vec![0; buckets.len()]);
            row[i] += *count;
        }
    }

    // Sort rows by total (descending) so busy categories stay on top.
    let mut rows: Vec<(String, Vec<usize>)> = matrix.into_iter().collect();
    rows.sort_by(|a, b| b.1.iter().sum::<usize>().cmp(&a.1.iter().sum::<usize>()));

    let max_count = rows
        .iter()
        .flat_map(|(_, v)| v.iter().copied())
        .max()
        .unwrap_or(1)
        .max(1);

    // Build header with time labels every N columns to avoid clutter.
    let cell_width = 3u16;
    let label_col_width = 14u16;
    let available = area.width.saturating_sub(label_col_width + 2);
    let visible_cols = (available / cell_width) as usize;
    let shown = visible_cols.min(buckets.len());
    let start_idx = buckets.len().saturating_sub(shown);

    let mut header_cells: Vec<Cell> = vec![Cell::from("")];
    for i in start_idx..start_idx + shown {
        let label = if (i - start_idx) % 4 == 0 {
            buckets[i].start.format("%H:%M").to_string()
        } else {
            String::new()
        };
        header_cells.push(Cell::from(label).style(Style::default().fg(Color::DarkGray)));
    }

    let mut table_rows: Vec<Row> = Vec::new();
    for (label, counts) in &rows {
        let mut cells: Vec<Cell> = Vec::with_capacity(shown + 1);
        cells.push(Cell::from(Line::from(Span::styled(
            label.clone(),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ))));
        for i in start_idx..start_idx + shown {
            let c = counts[i];
            let cell = if c == 0 {
                Cell::from("·").style(Style::default().fg(Color::DarkGray))
            } else {
                let intensity = (c as f64 / max_count as f64).min(1.0);
                let glyph = density_glyph(intensity);
                let color = density_color(intensity);
                Cell::from(glyph.to_string()).style(Style::default().fg(color))
            };
            cells.push(cell);
        }
        table_rows.push(Row::new(cells));
    }

    let mut widths: Vec<Constraint> = Vec::with_capacity(shown + 1);
    widths.push(Constraint::Length(label_col_width));
    for _ in 0..shown {
        widths.push(Constraint::Length(cell_width));
    }

    let title = format!(
        " Heatmap — {} buckets × {} categories · {}s/bucket ",
        shown,
        rows.len(),
        bucket_secs
    );
    let table = Table::new(table_rows, widths)
        .header(Row::new(header_cells))
        .block(Block::default().borders(Borders::ALL).title(title));
    f.render_widget(table, area);
}

fn density_glyph(intensity: f64) -> char {
    // Unicode block partials for a 5-step ramp.
    match intensity {
        x if x > 0.80 => '█',
        x if x > 0.60 => '▇',
        x if x > 0.40 => '▅',
        x if x > 0.20 => '▃',
        x if x > 0.0 => '▁',
        _ => '·',
    }
}

fn density_color(intensity: f64) -> Color {
    match intensity {
        x if x > 0.80 => Color::LightRed,
        x if x > 0.60 => Color::Red,
        x if x > 0.40 => Color::LightYellow,
        x if x > 0.20 => Color::Yellow,
        _ => Color::Green,
    }
}

fn category_label(c: Category) -> String {
    match c {
        Category::SemanticSearch => "semantic".into(),
        Category::McpOther => "mcp.other".into(),
        Category::AstIndex => "ast-index".into(),
        Category::Grep => "grep".into(),
        Category::Bash(BashKind::Group(_)) => "bash.group".into(),
        Category::Bash(BashKind::Other) => "bash.other".into(),
        Category::Read => "Read".into(),
        Category::Write => "Write".into(),
        Category::Edit => "Edit".into(),
        Category::TaskMgmt => "Task*".into(),
        Category::ToolSearch => "ToolSearch".into(),
        Category::Monitor => "Monitor".into(),
        Category::Agent => "Agent".into(),
        Category::Other => "Other".into(),
    }
}

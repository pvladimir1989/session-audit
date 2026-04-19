//! TUI Timeline tab — BarChart of tool calls per time bucket.

use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::{BarChart, Block, Borders};
use ratatui::Frame;

use crate::bucket::TimeBucket;

pub fn render(f: &mut Frame, area: Rect, buckets: &[TimeBucket], bucket_secs: u64) {
    if buckets.is_empty() {
        let block = Block::default()
            .borders(Borders::ALL)
            .title(" Timeline (no timestamps) ");
        f.render_widget(block, area);
        return;
    }

    // BarChart uses owned Strings via labels — keep them alive for the frame.
    let labels: Vec<String> = buckets
        .iter()
        .map(|b| b.start.format("%H:%M").to_string())
        .collect();

    let data: Vec<(&str, u64)> = buckets
        .iter()
        .zip(labels.iter())
        .map(|(b, lbl)| (lbl.as_str(), b.total as u64))
        .collect();

    let title = format!(
        " Timeline — {} buckets, {}s each ",
        buckets.len(),
        bucket_secs
    );
    let block = Block::default().borders(Borders::ALL).title(title);

    let chart = BarChart::default()
        .block(block)
        .bar_width(3)
        .bar_gap(1)
        .bar_style(Style::default().fg(Color::Cyan))
        .value_style(Style::default().fg(Color::White).bg(Color::Cyan))
        .label_style(Style::default().fg(Color::DarkGray))
        .data(&data);

    f.render_widget(chart, area);
}

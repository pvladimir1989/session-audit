//! Interactive TUI — run with `session_audit --tui`.

mod flow;
mod heatmap;
mod summary;
mod timeline;

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Tabs};
use ratatui::{Frame, Terminal};
use std::io;
use std::time::Duration;

use crate::bucket::{bucket_by_time, TimeBucket};
use crate::classify::{Classifier, Config};
use crate::transcript::Session;
use flow::FlowState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Summary,
    Timeline,
    Heatmap,
    Flow,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Summary, Tab::Timeline, Tab::Heatmap, Tab::Flow];

    fn title(self) -> &'static str {
        match self {
            Tab::Summary => "Summary",
            Tab::Timeline => "Timeline",
            Tab::Heatmap => "Heatmap",
            Tab::Flow => "Flow",
        }
    }

    fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

struct App<'a> {
    session: &'a Session,
    classifier: &'a Classifier,
    buckets: Vec<TimeBucket>,
    bucket_secs: u64,
    tab: Tab,
    summary_scroll: u16,
    heatmap_scroll: u16,
    flow: FlowState,
}

impl<'a> App<'a> {
    fn new(session: &'a Session, classifier: &'a Classifier, config: &Config) -> Self {
        let buckets = bucket_by_time(session, classifier, config.time_bucket_secs);
        let tab = match config.default_tab.as_str() {
            "timeline" => Tab::Timeline,
            "heatmap" => Tab::Heatmap,
            "flow" => Tab::Flow,
            _ => Tab::Summary,
        };
        Self {
            session,
            classifier,
            buckets,
            bucket_secs: config.time_bucket_secs,
            tab,
            summary_scroll: 0,
            heatmap_scroll: 0,
            flow: FlowState {
                cursor: 0,
                ribbon_offset: 0,
            },
        }
    }

    fn move_cursor(&mut self, delta: i64) {
        let total = self.session.calls.len() as i64;
        if total == 0 {
            return;
        }
        let c = self.flow.cursor as i64 + delta;
        let clamped = c.clamp(0, total - 1);
        self.flow.cursor = clamped as usize;
        self.flow.ribbon_offset = 0; // reset manual offset — auto-center on cursor
    }

    fn next_tab(&mut self) {
        let idx = self.tab.index();
        self.tab = Tab::ALL[(idx + 1) % Tab::ALL.len()];
    }
    fn prev_tab(&mut self) {
        let idx = self.tab.index();
        self.tab = Tab::ALL[(idx + Tab::ALL.len() - 1) % Tab::ALL.len()];
    }

    fn scroll_down(&mut self) {
        match self.tab {
            Tab::Summary => self.summary_scroll = self.summary_scroll.saturating_add(1),
            Tab::Heatmap => self.heatmap_scroll = self.heatmap_scroll.saturating_add(1),
            _ => {}
        }
    }
    fn scroll_up(&mut self) {
        match self.tab {
            Tab::Summary => self.summary_scroll = self.summary_scroll.saturating_sub(1),
            Tab::Heatmap => self.heatmap_scroll = self.heatmap_scroll.saturating_sub(1),
            _ => {}
        }
    }
}

pub fn run(session: &Session, classifier: &Classifier, config: &Config) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    // No EnableMouseCapture: we don't use mouse events, and leaving it off
    // lets the terminal handle text selection / copy the normal way.
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(session, classifier, config);
    let res = event_loop(&mut terminal, &mut app);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    res
}

fn event_loop<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    app: &mut App,
) -> Result<()> {
    loop {
        terminal.draw(|f| draw(f, app))?;
        if event::poll(Duration::from_millis(200))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                let on_flow = app.tab == Tab::Flow;
                let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                    KeyCode::Tab => app.next_tab(),
                    KeyCode::BackTab => app.prev_tab(),
                    KeyCode::Char('1') => app.tab = Tab::Summary,
                    KeyCode::Char('2') => app.tab = Tab::Timeline,
                    KeyCode::Char('3') => app.tab = Tab::Heatmap,
                    KeyCode::Char('4') => app.tab = Tab::Flow,
                    // Left/Right: move cursor on Flow, switch tab elsewhere
                    KeyCode::Right | KeyCode::Char('l') if on_flow => {
                        app.move_cursor(if shift { 10 } else { 1 })
                    }
                    KeyCode::Left | KeyCode::Char('h') if on_flow => {
                        app.move_cursor(if shift { -10 } else { -1 })
                    }
                    KeyCode::Right | KeyCode::Char('l') => app.next_tab(),
                    KeyCode::Left | KeyCode::Char('h') => app.prev_tab(),
                    KeyCode::Home if on_flow => app.move_cursor(i64::MIN / 2),
                    KeyCode::End if on_flow => app.move_cursor(i64::MAX / 2),
                    KeyCode::Down | KeyCode::Char('j') => app.scroll_down(),
                    KeyCode::Up | KeyCode::Char('k') => app.scroll_up(),
                    KeyCode::PageDown if on_flow => app.move_cursor(50),
                    KeyCode::PageUp if on_flow => app.move_cursor(-50),
                    KeyCode::PageDown => {
                        for _ in 0..10 {
                            app.scroll_down();
                        }
                    }
                    KeyCode::PageUp => {
                        for _ in 0..10 {
                            app.scroll_up();
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn draw(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // header
            Constraint::Length(3), // tabs
            Constraint::Min(0),    // content
            Constraint::Length(1), // footer
        ])
        .split(f.area());

    draw_header(f, chunks[0], app);
    draw_tabs(f, chunks[1], app);
    match app.tab {
        Tab::Summary => summary::render(
            f,
            chunks[2],
            app.session,
            app.classifier,
            app.summary_scroll,
        ),
        Tab::Timeline => timeline::render(f, chunks[2], &app.buckets, app.bucket_secs),
        Tab::Heatmap => heatmap::render(
            f,
            chunks[2],
            &app.buckets,
            app.bucket_secs,
            app.heatmap_scroll,
        ),
        Tab::Flow => flow::render(f, chunks[2], app.session, app.classifier, &app.flow),
    }
    draw_footer(f, chunks[3]);
}

fn draw_header(f: &mut Frame, area: Rect, app: &App) {
    let file = app
        .session
        .path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let sid = app
        .session
        .session_id
        .as_deref()
        .map(|s| &s[..s.len().min(8)])
        .unwrap_or("?");
    let duration = app
        .session
        .duration()
        .map(format_duration)
        .unwrap_or_else(|| "?".into());
    let branch = app.session.git_branch.as_deref().unwrap_or("?");
    let cwd = app.session.cwd.as_deref().unwrap_or("?");

    let line = Line::from(vec![
        Span::styled(
            "session_audit",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(sid, Style::default().fg(Color::Yellow)),
        Span::raw("  "),
        Span::raw(format!(
            "{} calls · {} · {}",
            app.session.calls.len(),
            duration,
            branch
        )),
        Span::raw("  "),
        Span::styled(cwd, Style::default().fg(Color::DarkGray)),
    ]);

    let block = Block::default().borders(Borders::BOTTOM).title(file);
    let para = Paragraph::new(line).block(block);
    f.render_widget(para, area);
}

fn draw_tabs(f: &mut Frame, area: Rect, app: &App) {
    let titles: Vec<Line> = Tab::ALL
        .iter()
        .enumerate()
        .map(|(i, t)| Line::from(format!("[{}] {}", i + 1, t.title())))
        .collect();
    let tabs = Tabs::new(titles)
        .select(app.tab.index())
        .block(Block::default().borders(Borders::BOTTOM))
        .style(Style::default().fg(Color::Gray))
        .highlight_style(
            Style::default()
                .fg(Color::LightGreen)
                .add_modifier(Modifier::BOLD),
        );
    f.render_widget(tabs, area);
}

fn draw_footer(f: &mut Frame, area: Rect) {
    let line = Line::from(vec![Span::styled(
        "Tab next · 1-4 jump · ↑↓/jk scroll · ←→/hl nav (Flow: cursor, Shift=×10) · Home/End · q quit",
        Style::default().fg(Color::DarkGray),
    )]);
    f.render_widget(Paragraph::new(line), area);
}

pub fn format_duration(d: chrono::Duration) -> String {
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

//! Pluggable integrations for Bash-intercepting tools.
//!
//! Anything registered here becomes a known integration: when its companion
//! hook command is present in `settings.json`, session_audit can surface an
//! impact section (stats, top savers, etc.) by querying the tool's own logs.
//!
//! Adding a new integration = implementing the [`Integration`] trait and
//! registering it in [`all_integrations`]. The tool itself does not need to
//! know about session_audit.
//!
//! Tools without an integration are still visible in the generic hook banner,
//! but without per-tool stats.

use crate::context::HookContext;
use crate::rtk::{self, RtkImpact};

pub struct IntegrationReport {
    pub name: &'static str,
    pub description: &'static str,
    pub lines: Vec<String>,
}

pub trait Integration: Sync {
    /// Human-readable name, used in banners.
    fn name(&self) -> &'static str;

    /// Returns true if any hook in `ctx` appears to be this integration's
    /// companion (matched by substring of the hook command line).
    fn is_active(&self, ctx: &HookContext) -> bool;

    /// Try to produce an impact report. Returns `None` when the tool is not
    /// installed, or the stats are empty. A returned `Some` will be rendered
    /// in the summary.
    fn report(&self) -> Option<IntegrationReport>;
}

pub fn all_integrations() -> Vec<Box<dyn Integration>> {
    vec![Box::new(RtkIntegration)]
}

pub fn active<'a>(all: &'a [Box<dyn Integration>], ctx: &HookContext) -> Vec<&'a dyn Integration> {
    all.iter()
        .map(|b| b.as_ref())
        .filter(|it| it.is_active(ctx))
        .collect()
}

// ─── RTK integration ──────────────────────────────────────────────────────

pub struct RtkIntegration;

impl Integration for RtkIntegration {
    fn name(&self) -> &'static str {
        "RTK"
    }

    fn is_active(&self, ctx: &HookContext) -> bool {
        ctx.pre_tool_bash
            .iter()
            .any(|cmd| cmd.contains("rtk hook") || cmd.contains("rtk "))
    }

    fn report(&self) -> Option<IntegrationReport> {
        let impact = rtk::load();
        if !impact.available || impact.total_commands == 0 {
            return None;
        }
        let mut lines = Vec::new();
        lines.push(format!(
            "commands:    {} intercepted (project scope)",
            impact.total_commands
        ));
        lines.push(format!(
            "saved:       {} tokens  ({:.1}% avg efficiency)",
            fmt_number(impact.total_saved),
            impact.avg_pct
        ));
        if !impact.top.is_empty() {
            lines.push(String::from("top savers:"));
            for entry in impact.top.iter().take(5) {
                lines.push(format!(
                    "  {:<32}  ×{:<3}  {} saved  ({:.1}%)",
                    truncate(&entry.template, 32),
                    entry.count,
                    fmt_number(entry.saved_tokens),
                    entry.avg_pct
                ));
            }
        }
        Some(IntegrationReport {
            name: self.name(),
            description: "Rust Token Killer — rewrites verbose shell output before Claude sees it.",
            lines,
        })
    }
}

impl RtkIntegration {
    /// Expose impact for per-row annotation when the integration is available.
    pub fn impact() -> RtkImpact {
        rtk::load()
    }
}

fn fmt_number(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        format!("{}", n)
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let head: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{}…", head)
    }
}

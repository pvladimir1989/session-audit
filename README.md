# session_audit

**Audit Claude Code session transcripts — see which tools were used, when,
in what order, and through which hooks.**

A small Rust CLI + TUI that reads the `.jsonl` transcripts Claude Code writes
for every session and turns them into something readable: tool counts, search
patterns, a timeline, a heatmap, and a step-by-step flow of every call Claude
made. It also understands which [PreToolUse / PostToolUse hooks](https://docs.claude.com/en/docs/claude-code/hooks)
you have configured and flags when a Bash command was silently rewritten by
one of them (e.g. [RTK](https://github.com/reachingforthejack/rtk) — Rust
Token Killer).

---

## Why you might want this

Claude Code tells you, in a given session, roughly what it did — but not
in a form you can grep, compare, or visualise. Once you want to answer
questions like:

- Did Claude actually use my MCP server, or did it fall back to `grep`?
- When in this 3-hour session was the real work happening?
- What exactly did it run, step by step?
- My command got rewritten by a hook — how much did that hook save me?
- Two sessions ended in different places: what did they do differently?

…you need something that parses the transcript. `session_audit` is that
something, with both a plain-text mode for piping and a ratatui-based TUI
for browsing.

---

## Screenshots

Static summary (non-TUI, good for piping to `less`):

```
=== 2c32617d-....jsonl ===
  session=2c32617d  cwd=/Users/me/myapp  branch=main  duration=3h 9m  calls=224

Active hooks (commands in transcript are 'intent'; hooks may rewrite or post-process):
  PreToolUse:Bash     rtk, find-glob-hint.py
  PreToolUse:other    Write|Edit→gsd-prompt-guard.js
  PostToolUse         Bash|Edit|Write|...→gsd-context-monitor.js
  Stop                terminal-notifier, memory-checkpoint.py
  source:  /Users/me/.claude/settings.json

All tool calls (raw count · name):
   107  Bash  ←  intercepted by 2 hook(s): rtk, find-glob-hint.py
    28  TaskUpdate
    26  Edit
     2  mcp__code-search__search_code  ←  MCP

Search-call breakdown:
  semantic    2  (100.0%)
  ast-index   0  (  0.0%)
  grep        0  (  0.0%)

Bash groups:
    55 (51.4%)  bash.other
    22 (20.6%)  bash.fs
    15 (14.0%)  bash.index

Search calls (in order):
  🧠 [15:26:57] semantic    [fastseekjob] publish event to message broker
  🧠 [15:27:28] semantic    [fastseekjob] publish NATS event JetStream subject

RTK impact (Rust Token Killer — rewrites verbose shell output before Claude sees it.)
  commands:    166 intercepted (project scope)
  saved:       405.7K tokens  (97.0% avg efficiency)
  top savers:
    ps aux                           ×5    193.9K saved  (97.7%)
    read                             ×16   160.1K saved  (28.1%)
```

TUI (run `session_audit --tui`) has four tabs — **Summary**, **Timeline**,
**Heatmap**, **Flow**. Flow shows every call as a vertical list with a
cursor you can move step by step, plus an overview ribbon on top and a
transition frequency table below.

---

## Requirements

- Rust **1.75 or newer** (check with `rustc --version`). If missing,
  install via [rustup.rs](https://rustup.rs/):
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  ```
- An actively-used Claude Code installation — i.e. you already have
  transcripts under `~/.claude/projects/*/*.jsonl`.
- Linux / macOS / Windows (should build on any platform cargo supports;
  mouse/selection behaviour tested on macOS and Linux).

## Install

```bash
git clone https://github.com/pvladimir1989/session-audit
cd session-audit
cargo install --path . --root ~/.local
```

Make sure `~/.local/bin` is on your `PATH`. If not, add this to your
shell rc file (`~/.zshrc`, `~/.bashrc`, etc.):

```bash
export PATH="$HOME/.local/bin:$PATH"
```

Reload the shell (`source ~/.zshrc`) and verify:

```bash
session_audit --version
```

### Optional: shell aliases

Once in your rc:

```bash
alias audit-claude='session_audit'          # quick summary
alias audit-tui='session_audit --tui'       # interactive
alias audit-search='session_audit --search-only'
```

## Quick start

```bash
cd ~/path/to/any/project-you-used-claude-in
session_audit
```

That's it — you get a summary of the **latest** Claude Code session in the
current project.

Other common invocations:

```bash
session_audit --tui           # interactive four-tab browser
session_audit --search-only   # just the search-call breakdown
session_audit --all           # every session in this project, oldest to newest
session_audit A.jsonl --compare B.jsonl   # side-by-side diff of two sessions
session_audit --edit-config   # create & edit ~/.config/session_audit.toml
```

---

## Features in detail

### Tool classification

Every tool call is bucketed into a category:

| Category | Source |
|----------|--------|
| `semantic` | `mcp__code-search__search_code` (or any MCP tool called "search_code") |
| `mcp.<server>` | other `mcp__*` tools |
| `ast-index` | Bash commands starting with `ast-index …` |
| `grep` | built-in Grep tool |
| `Read` / `Write` / `Edit` | built-ins |
| `bash.<group>` | Bash commands matched by a regex group in your config |
| `bash.other` | everything else |
| `Task*`, `Monitor`, `Agent`, … | respective tools |

### Hook context awareness

At startup `session_audit` reads:

- `~/.claude/settings.json` (user-global)
- `./.claude/settings.json` (project-local)
- `./.claude/settings.local.json` (your private overrides)

…and extracts every PreToolUse, PostToolUse, Stop, SessionStart, and
UserPromptSubmit hook, showing them in a banner. On the `Bash` row in the
tool counts you also get a compact `← via <hook1>, <hook2>` annotation.
This tells the reader something crucial: **the raw command text in the
transcript is Claude's intent; the hooks may have rewritten it before it
was actually executed.**

### Integrations — known hook plugins

Generic hook awareness is free, but for some hooks we can go further and
pull in actual stats from the hook's own logs. The `Integration` trait
lets you plug one in without touching the rest of the pipeline.

Built-in integrations:

- **RTK** (Rust Token Killer) — if RTK's `rtk hook claude` is in your
  PreToolUse:Bash list, `session_audit` runs `rtk gain --history --project`,
  parses it, and prints an "Impact" section with total commands intercepted,
  tokens saved, average efficiency, and top savers.

### TUI key bindings

| Key | Action |
|-----|--------|
| `1` `2` `3` `4` | Jump to Summary / Timeline / Heatmap / Flow |
| `Tab` / `Shift+Tab` | Next / previous tab |
| `↑` `↓` / `j` `k` | Scroll (search log on Summary, rows on Heatmap) |
| `←` `→` / `h` `l` | **On Flow:** move the call cursor by one; elsewhere switch tab |
| `Shift+←/→` | On Flow: move by 10 calls |
| `PageUp` / `PageDown` | On Flow: move by 50 calls; elsewhere scroll |
| `Home` / `End` | On Flow: jump to start / end |
| `q` or `Esc` | Quit |

Mouse capture is intentionally **not** enabled, so you can select and
copy text with your terminal's normal selection (⌥+drag on most
terminals if a standard drag doesn't work).

### Compare two sessions

```bash
session_audit A.jsonl --compare B.jsonl
```

Prints the two sessions side by side with per-tool counts and deltas
(`+N` green for more calls, `-N` red for fewer), plus search-call counts.

### Configuration

`session_audit` looks for a TOML file at `~/.config/session_audit.toml`
(or the platform equivalent). Create and edit it with:

```bash
session_audit --edit-config
```

Default:

```toml
time_bucket_secs = 60              # granularity of Timeline / Heatmap
default_tab = "summary"            # summary / timeline / heatmap / flow

[bash_groups]                      # regex → group name
git        = "^\\s*git\\b"
qdrant     = "curl\\b.*localhost:6333"
ollama     = "curl\\b.*localhost:11434"
index      = "python3?\\b.*indexer\\.py"
search_cli = "python3?\\b.*search\\.py"
k8s        = "^\\s*(kubectl|k9s|helm|microk8s)\\b"
rtk        = "^\\s*rtk\\b"
ssh        = "^\\s*ssh\\b"
fs         = "^\\s*(ls|cat|head|tail|mkdir|cp|mv|rm)\\b"
uv         = "^\\s*(uv|uvx)\\b"
docker     = "^\\s*(docker|docker-compose)\\b"
```

Add a group = add one line. It will appear in the Bash breakdown as `bash.<name>`.

---

## How it works

Transcripts are JSONL files where each line is one event. The relevant
events look like:

```json
{
  "timestamp": "2026-04-19T12:45:47.677Z",
  "sessionId": "...",
  "cwd": "...",
  "gitBranch": "...",
  "message": {
    "role": "assistant",
    "content": [
      {
        "type": "tool_use",
        "name": "Bash",
        "input": { "command": "...", "description": "..." }
      }
    ]
  }
}
```

`session_audit` walks every line, pulls `tool_use` blocks, classifies each
call, and renders the requested view. In parallel it reads `settings.json`
to know which hooks are active, and each registered `Integration` gets a
chance to check if its companion hook is present and emit a report.

---

## Extending — adding a new Bash-interceptor integration

Any tool that transparently rewrites or wraps Bash commands via a
PreToolUse hook can plug in:

1. Add a `struct MyToolIntegration;` in `src/integrations.rs`.
2. Implement the three-method trait:
   ```rust
   impl Integration for MyToolIntegration {
       fn name(&self) -> &'static str { "MyTool" }

       fn is_active(&self, ctx: &HookContext) -> bool {
           ctx.pre_tool_bash.iter().any(|c| c.contains("my-tool hook"))
       }

       fn report(&self) -> Option<IntegrationReport> {
           // call `my-tool stats` or parse its log file
           // return Some(IntegrationReport { ... }) or None
       }
   }
   ```
3. Add `Box::new(MyToolIntegration)` to `all_integrations()`.

That's it — nothing else in the audit pipeline changes. Unknown hooks
stay visible in the generic hook banner; they just don't get a dedicated
impact section.

---

## Repository layout

```
src/
├── main.rs          # clap CLI, dispatches to summary / tui / diff
├── transcript.rs    # JSONL parser → Vec<ToolCall>
├── classify.rs      # category classifier + config loader
├── bucket.rs        # time-bucketing for Timeline / Heatmap
├── context.rs       # reads settings.json — HookContext
├── integrations.rs  # Integration trait + RTK impl
├── rtk.rs           # RTK-specific parser (rtk gain --history)
├── summary.rs       # static text view
├── diff.rs          # side-by-side summary of two sessions
└── tui/
    ├── mod.rs       # app loop, keyboard handling, layout
    ├── summary.rs   # Summary tab widgets (includes hook banner)
    ├── timeline.rs  # Timeline tab (BarChart)
    ├── heatmap.rs   # Heatmap tab (Table of density glyphs)
    └── flow.rs      # Flow tab (ribbon + sequence list + transitions)
```

---

## Troubleshooting

**`no transcripts found`** — you're running from a project directory
Claude Code has never seen. Either `cd` into such a project, or pass a
path explicitly:

```bash
ls ~/.claude/projects/                                  # list known projects
session_audit ~/.claude/projects/<encoded-path>/<uuid>.jsonl
```

**Tool names in transcript differ from reality (e.g. I ran `git status` but
transcript shows something else).** You probably have a PreToolUse:Bash
hook that rewrites commands (RTK is one such). `session_audit`'s banner
will tell you. The stored command is Claude's intent; the hook rewrites
it at execution time without changing the transcript.

**Can't select text in the TUI.** We don't enable mouse capture, so most
terminals allow regular selection. If your terminal is stubborn (iTerm
has its own quirks), try **Option/Alt + drag** — that works universally
on top of TUI apps.

**TUI looks cramped on small windows.** Drop unused tabs via a narrower
terminal; the Summary tab adapts least well, Timeline/Heatmap/Flow scale.

**`rtk gain` not found — do I need RTK?** No. The RTK integration
degrades silently if RTK isn't installed. The hook banner still shows
whatever hooks are active; you just won't see the RTK Impact section.

---

## Limitations

- Reads tool *invocations*, not tool *results*. You see what Claude
  **did**, not what it **got back**.
- Parallel tool calls within a single assistant turn share one timestamp;
  Timeline/Heatmap treat them as simultaneous, which is accurate.
- Flow "Diff" is currently CLI-only (`--compare`); a fifth TUI tab is
  future work.
- The Claude Code transcript format is not a public contract; a future
  version could change fields. Tested against the layout as of early 2026.

---

## Contributing

Issues and PRs welcome. If you're adding an integration for another
Bash-interceptor, keep it in a dedicated module under `src/` and wire
it in via `integrations::all_integrations()` — see the RTK implementation
for the pattern.

## License

MIT.

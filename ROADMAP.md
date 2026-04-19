# Roadmap

Planned and possible improvements for `session_audit`.
Not a commitment — just a parking lot so nothing gets forgotten.

Last edited: 2026-04-19 (added Token & result analysis section).

---

## Near-term — obvious follow-ups

### Use what we already wrote

- **`RtkImpact::lookup()`** is implemented and indexed but currently unused.
  Wire it into the **Flow** tab: for each Bash call, do a template-prefix
  match against the RTK By-Command table and append a small `[rtk -XX%]`
  badge next to the command preview.
- **`RtkTopEntry::avg_time_ms`** — we parse it and keep it; show it either
  on hover in Flow or in the RTK impact section.
- Drop the `#[allow(dead_code)]` `truncate` helper (or actually use it).

### Diff as a TUI tab (the 5th one)

Right now `--compare A.jsonl B.jsonl` is CLI-only. Promote it to Flow's
sibling tab:

- `5` switches to Diff. Empty state if no second session selected.
- `o` opens a session picker (list of JSONL in same project dir, FZF-style).
- Side-by-side tool-count table with deltas (already implemented in
  `src/diff.rs` — extract the rendering into something reusable).

### Auto-discover integrations from config

Move the hardcoded list from `integrations::all_integrations()` into a
section of `session_audit.toml`:

```toml
[[integrations.rtk]]
match_hook = "rtk hook"          # substring match against PreToolUse:Bash cmd
stats_command = ["rtk", "gain", "--history", "--project"]
parser = "rtk"                   # built-in parser name
```

Fallback: keep a built-in RTK impl, but let users declare additional
tools without recompiling.

---

## Token & result analysis

Claude Code transcripts already carry both per-turn token counts (`usage`
field on every assistant message: `input_tokens`, `output_tokens`,
`cache_creation_input_tokens`, `cache_read_input_tokens`) and the full
text of every tool result (`tool_result` blocks on user-role messages,
correlated to tool_use blocks via `tool_use_id`). We currently ignore
both. Exposing them unlocks real optimisation feedback: which calls cost
the most context, where the cache is or isn't helping, which Reads
became dead weight.

### Phase 1 — surface what's free

- Parse `message.usage` from assistant turns → aggregate into
  `Session { total_input, total_output, total_cache_read,
  total_cache_created }`.
- Summary line: "Total context: X in / Y out · cache hit Z%".
- Parse `tool_result` blocks, correlate by `tool_use_id`, attach to
  each `ToolCall` as `result_chars: usize` + `result_preview: String`
  (first 500 chars, stored only).
- Flow sequence row gains a column: `│ out: 2.3KB (~600 tok)` using
  the `chars/4` heuristic for approximate tokens.

### Phase 2 — per-call attribution

- For each tool call in assistant-turn N, compute the input-token
  delta between turn N and turn N+1. That delta is the "ingress cost"
  of whatever tool results were returned during turn N. If N had
  multiple tool_use blocks, split the delta in proportion to each
  result's `result_chars`.
- Summary section **"Heavy results"** — top-10 tool calls by
  attributed cost (sorted by delta or by raw result size).
- Flow tab: bind `r` to expand the selected call's full result
  preview in the detail pane (currently the detail pane only shows
  the input).

### Phase 3 — visual signals & accuracy

- New Timeline overlay — context size over time. Shows where the
  session "inhaled" a big file and how input_tokens evolved.
- Cache-hit-rate section: `cache_read / (input_tokens + cache_read)`
  with colour bands (green >70%, yellow 40-70%, red <40%).
- **Wasted read** heuristic: flag Read calls whose file path never
  appears in subsequent Edits, Greps, or other Reads in the same
  session. False positives possible — present as hint, not verdict.
- Optional `tiktoken-rs` integration for accurate token counts;
  gated behind a `--accurate-tokens` flag (adds ~5 MB to the binary).

### Constraints & risks

- `usage` schema is not a public contract. Parse defensively with
  `#[serde(default)]` on every field.
- Full tool results can contain secrets (read of `.env`, cat of
  credentials file). Adding a warning to the README — *"don't share
  session_audit output verbatim from sessions with sensitive data"*
  — is mandatory before Phase 1 ships.
- Memory budget: in a pathological session (100× `cat` on megabyte
  files) storing full results could exceed 500 MB. Phase 1 stores
  only previews plus size; raw results are read on-demand in Phase 2
  when the user hits `r`.
- Token heuristic (`chars/4`) is ±15% for English code and prose but
  diverges on CJK and very dense binaries. Worst case users see
  "600 tok" when it's really 900 — acceptable for a relative
  comparison, not for exact billing. Phase 3 makes this accurate.

---

## Mid-term — new features

- **`--export html out.html`** — self-contained HTML report with the
  same sections as `--summary`, plus embedded Chart.js (or just SVG) for
  timeline & heatmap. Useful for sharing with teammates.
- **`--format json`** — machine-readable output for scripting
  (`jq '.search_calls | map(.query)'` etc.). Should mirror the text
  summary 1:1.
- **Time filters** — `--since 1h`, `--before 2026-05-01T14:00` — to zoom
  into a part of a long session.
- **Recommendations section**. Heuristic-based lines like:
  - "24 grep calls for exact symbol names — `ast-index symbol` is faster"
  - "No semantic search used — was your MCP registered?"
  - "Lots of `Bash` in the `fs` group — try `Glob` instead"

  Config-driven, so users can add their own rules.
- **Multi-session overview** — `session_audit --summary-all --days 7`
  walks every transcript under `~/.claude/projects/` and prints aggregate
  tool usage for the last N days. Gives a weekly retrospective.

---

## Polish / infra

- **Screenshots** in `docs/`: PNG of Summary, Timeline, Heatmap, Flow
  tabs. Link from README's Screenshots section so people see the TUI
  before installing.
- **CHANGELOG.md** once v0.2 happens.
- **GitHub Actions CI**: `cargo build`, `cargo clippy -- -D warnings`,
  `cargo test` on Linux + macOS + Windows. No release automation yet.
- **Integration tests** — fixture `.jsonl` files in `tests/fixtures/`
  covering edge cases (no timestamps, tool_use without input, malformed
  lines, huge transcripts).
- **`cargo publish`** to crates.io once the API / feature surface
  stabilises. Already has license + repository fields in `Cargo.toml`.

---

## Advanced / speculative

- **Live mode** — watch an in-progress session's JSONL and update the TUI
  in real time. Useful to catch issues (e.g. "Claude is grep-thrashing
  again") without waiting for the session to end. Would need
  `notify` crate + tail loop.
- **Cross-session trend** — "compare this week vs last week": how many
  semantic searches on average, what percentage of Bash goes through
  RTK, etc. Could feed a personal dashboard.
- **Anomaly detection** — flag sessions that look very different from
  your baseline (e.g. zero `Read` calls but lots of `Bash` — uncharacteristic).
  Needs a history store.
- **Generic hook-output log integrations** — many tools write rotating
  logs with timestamps. A generic log-parser integration that matches
  lines by timestamp to transcript calls would let any tool plug in
  without writing Rust.
- **Transcript-search** — `session_audit find "pattern"` across all
  sessions in a project: "when did I last edit fastseekjob/handler.go?".
- **Export single Flow step** — copy the full tool input/output for one
  selected call to clipboard (`y` in Flow tab).

---

## How to pick up any of these

All modules are small and cohesive. For a new contributor:

1. Follow the `Integration` trait example (`src/integrations.rs` + `src/rtk.rs`)
   to plug in another hook tool.
2. For a new TUI tab, mirror the structure of `src/tui/heatmap.rs` —
   a render fn that takes `&Session` + whatever state it needs, slotted
   into `src/tui/mod.rs`'s `draw` match.
3. For a new output format, add a new variant to `main.rs` CLI flags and
   a new module that consumes `Session` + `Classifier`.

Nothing here touches the transcript parser (`src/transcript.rs`) or the
classifier (`src/classify.rs`) — those are stable.

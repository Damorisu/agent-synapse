# agent-synapse

A terminal view of how coding agents hand work to each other: what Claude Code asked a Codex or Antigravity (`agy`) worker to do, what the worker ran, what came back, what it committed, and whether Claude checked the result.

It is built to sit in a split pane under [tokendex](https://github.com/Damorisu/tokendex) (93 × 37 cells, light theme) and to stay readable while a long instruction or log scrolls past.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/jobs-dark.png">
  <img src="docs/images/jobs-light.png" alt="Jobs view">
</picture>

## Status

Real hand-offs are recorded by a small hook in `orch` (the script that launches Codex and agy workers in Ghostty split panes) and shown live: instructions, results, logs, screenshots and the commits each worker made. Codex workers are linked to their session logs, so the thread lists every command (exit code, duration), file edit, image the worker opened and the tokens it used. The Claude Code session that delegated the work is linked too: the user's request, Claude's stated decision before delegating, whether Claude actually opened the result and screenshots, and Claude's report back. The commits view reads each recorded project's repository and labels every commit with the job and worker that made it, or marks it as made outside any job. agy conversation linking comes next, once agy workers have been recorded; see [`docs/SPEC.md`](docs/SPEC.md) (Korean).

## Features

The demo previews the full design below. Real records currently include worker instructions, log tails, results, screenshots and commit hashes; the commits view, command steps, tokens and Claude conversation linking are planned.

- **Jobs**: one line per job (state, start, project › job, workers, duration, tokens). Running jobs stay on top with each worker's latest command, updated live.
- **Flow summary**: for the selected job, five lines show the request, the instruction, the result, the evidence (commits, commands and failures, screenshots) and whether Claude checked it. Missing records are written out, never left blank.
- **Thread**: the whole hand-off as a conversation: user request → Claude's decision (with the quota stage) → instruction → worker commands → result with evidence → screenshot → Claude's check → report.
- **Commits**: each commit labelled with the job and worker that made it; commits made outside any job are marked.
- **Scrolling**: three lines of context around the selection, line-by-line movement inside long items, expand/collapse without the view jumping, a `↓ new` badge instead of yanking you to the bottom, jumps between key items (`n`/`N`), and a scrollbar on the panel border.

## Install

Requires Rust 1.88+.

```bash
cargo install --git https://github.com/Damorisu/agent-synapse
```

## Usage

Run `synapse` for the live view, `synapse --demo` to try it with synthetic data, or `synapse show last` to print the latest job as Markdown.

Records live in `~/.agent-synapse` (`AGENT_SYNAPSE_HOME`): `journal/*.jsonl` events and `archive/` copies of each instruction, result, log and screenshot, kept after `orch close` deletes `.runs/`. synapse only reads them.

| Option | Description |
| --- | --- |
| `--demo` | Use synthetic data only |
| `--here` | Only the project in the current folder |
| `--follow` | Open the thread of every new job as it starts |
| `--no-mouse` | Keep the terminal's own mouse selection (no wheel scrolling) |
| `--once` | Print one frame as plain text and exit |
| `--screenshot <FILE.svg>` | Save one frame as SVG and exit |
| `--size <WxH>` | Frame size for `--once` / `--screenshot` (default `COLUMNS`/`LINES` or `93x37`) |
| `--view <jobs\|thread\|commits>` | Initial view |
| `--job <ID\|NAME>` | Job to select or open |
| `--theme <light\|dark>` | SVG colours for `--screenshot` (default `light`) |
| `--json` | Print all jobs as JSON and exit |
| `show [--demo] [JOB\|NAME\|last]` | Print one job's thread as Markdown, with the original file of every item |
| `doctor` | Check the `orch` hook, the record folder and the linked Codex and Claude logs |
| `import [--dry-run]` | Add past Codex `exec` sessions (from before the hook) as imported jobs, marked `~` |
| `prune --older-than <N>d [--shots-only] [--dry-run]` | Delete old archive copies (the event journal is kept) |

| Key | Action |
| --- | --- |
| `j` / `k`, `↓` / `↑` | Next / previous item (line by line inside long items) |
| `Space` / `b`, `Ctrl-d` / `Ctrl-u` | Page / half page |
| `g` / `G` | First / last (last follows new items) |
| `Enter` | Open a job's thread, expand or collapse an item |
| `n` / `N`, `{` / `}` | Next / previous key item, instruction |
| `v` | Show the raw text of instructions and results |
| `o` / `y` / `Y` | Open the selected item's original file, copy its path, copy the whole thread as Markdown |
| `l` | Show the worker's log (line numbers, `F` follows the end) |
| `/` | Search jobs by name, instruction, result, conversation or worker step; `Esc` clears |
| `Tab` | Jobs ↔ commits |
| `p` / `a` / `s` | Project / agent / state filter |
| `F` | Follow new jobs |
| `Esc` | Back |
| `?` / `q` | Help / quit |

## Screenshots

All screenshots use synthetic `--demo` data.

### Thread

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/thread-dark.png">
  <img src="docs/images/thread-light.png" alt="Thread view">
</picture>

### Commits

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/commits-dark.png">
  <img src="docs/images/commits-light.png" alt="Commits view">
</picture>

# lazytk

A keyboard-first terminal UI for [`tk`](https://github.com/wedow/ticket) Markdown tickets, inspired by lazygit and lazydocker. Browse a shared ticket store while teammates or autonomous agents work on it. No daemon, database, or alternate ticket format.

## Install

Requires Rust 1.80+ and `tk` on your PATH (either upstream or an ownership/locking wrapper).

```sh
cargo install --locked --git https://github.com/johtok/lazytk
cd my-project
lazytk
```

Or clone and use `cargo install --locked --path .`. From any subdirectory, lazytk finds the nearest ancestor `.tickets/`. Explicit settings override discovery:

```sh
lazytk --dir /path/to/project/.tickets --actor agent-1 --tk-bin /usr/local/bin/tk
# alternatively: TICKETS_DIR=... TASK_ACTOR=... lazytk
```

## Interface

The left side shows the ticket store and actor, ticket queues, related tickets, and optional command log. The right side displays Markdown details, a cycle-safe dependency tree, or the raw file. Ready means open, unclaimed, and all prerequisites closed. Missing prerequisite files count as blockers. A malformed file raises a warning while other tickets remain usable. External edits are automatically picked up by a debounced filesystem watcher. Select rows and tabs with your mouse, and use the scroll wheel in lists or the inspector.

| Key | Action |
| --- | --- |
| `1`–`5`, `h` / `l`, `Tab` / `Shift-Tab` | Focus store, tickets, relations, log, inspector |
| `j` / `k`, arrows, `g` / `G`, PgUp/PgDn | Move or scroll, jump to ends |
| `[` / `]` | Queue or inspector tabs |
| `+` / `_` | Zoom left/right, or return to split |
| `/` | Live fuzzy search (Esc restores previous query) |
| `f` | Filter by status, type, priority, tag, owner (`@me`) |
| `s` | Cycle sort: priority, created, ID, status |
| `n` | Create with title, type, priority, tags, parent, description, design, acceptance, assignee, external reference |
| `c` | Claim or start |
| `x` | Close with evidence (optional upstream) |
| `r` | Release with reason (optional upstream) |
| `o` | Reopen |
| `a` | Add note |
| `d` / `D` | Add/remove prerequisite via fuzzy picker |
| `L` / `u` | Link/unlink (if advertised by tk) |
| `Enter` | Jump to related ticket / inspect ticket |
| `e` | Open editor (see safety below) |
| `A` | Change actor |
| `@` | Toggle command log |
| `R` | Reload store |
| `?` | Help |
| `q` / `Ctrl-C` | Quit |

Forms: Tab/Shift-Tab move between fields, Ctrl-U clears a field, Alt-Enter inserts a newline (multiline terminal paste is supported), Enter advances or submits on the last field. Esc cancels. Set actor to the identity you actually own before modifying a shared ticket.

## tk compatibility and safety

- `tk --help` is inspected once at startup. `claim` or `TASK_ACTOR` indicates an ownership-aware wrapper. All mutations invoke the selected binary, passing `TICKETS_DIR` and `TASK_ACTOR` explicitly. The wrapper is the final authority on lock acquisition, ownership and state transitions; errors are displayed and recorded in the command log. No direct ticket writes or `tk super` bypass.
- Upstream compatibility: `start`, `close`, `status ID open` for release/reopen; optional evidence/reason is appended as a note before the state transition. This is a two-command operation, not atomic. Upstream does not provide ownership locks; use the wrapper for shared-agent work. Both flavors use `dep`/`undep`; `link`/`unlink` are enabled if their commands appear in help.
- `e`: direct external editing conflicts with the lock contract. If a `tk edit` command is advertised, lazytk invokes it with the terminal suspended; otherwise it opens an isolated temporary Markdown copy in `$VISUAL`/`$EDITOR` (default `vi`). Changes to that copy are discarded, not written to the ticket. Use the supported mutation actions for persistent changes.
- Commands run as argv, never interpreted by a shell. The command log reports exit code, stdout, stderr. `TASK_ACTOR` defaults to `$USER` if unset; the TUI prompts if no identity is available. The process does not overwrite your shell environment.

## Architecture

- `model/`: YAML frontmatter, Markdown, store snapshot, dependency graph traversal, fuzzy filters, stable ordering.
- `tk/`: command construction, capability detection, runner and command log; exclusive mutation boundary.
- `watch/`: notify watcher with 120 ms event coalescing.
- `app/`: selection, modals, key and mouse dispatch, refresh.
- `ui/`: multi-pane ratatui rendering, colors, Markdown and dependency views.
- `main.rs` / `cli.rs`: terminal lifecycle and discovery.

The inspector and filters never invoke `tk` per frame. Ticket data is read from `.tickets/*.md` and is reloaded on changes. Dependencies are resolved by ID, including detection of cyclic and missing edges. The runner refreshes the snapshot after each command, whether the command succeeds or fails.

## Development

```sh
cargo fmt --check
cargo clippy --locked -- -D warnings
cargo test --locked
```

Tests exercise parser resilience, dependency computation, command argument and environment propagation for both modes using a mock Bash `tk`, read-only UI rendering at multiple terminal sizes, and filesystem watching. CI runs on the MSRV and stable Rust.

MIT licensed; independently developed, not affiliated with lazygit, lazydocker or tk.

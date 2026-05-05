# BMAD Tracker

A local-first project tracker for the [BMAD Method](https://github.com/bmadcode/BMAD-METHOD). It reads your `epics.md` file, renders a drag-and-drop board in the browser, and writes changes back to the same file -- so AI agents and humans edit the same source of truth.

## Quick start

```
cargo run -- path/to/epics.md
```

Open http://127.0.0.1:3456. Set a custom port with `PORT=8080`.

## Features

- **Backlog + Icebox** -- drag stories into the Backlog to prioritize them, or leave them in the Icebox.
- **Status toggles** -- click the badge to cycle Todo / In Progress / Done. Filter by status with the segmented control.
- **Epic filter** -- dropdown shows all epics with their status; select one to scope the board.
- **Inline editing** -- double-click a title to rename; double-click a description to edit the raw markdown.
- **Optimistic concurrency** -- the server hashes the file on every read; a `PUT` is rejected with 409 if the file changed underneath. External edits (by agents or editors) are picked up automatically via 2-second polling.
- **Auto-save** -- every action saves within 500ms. Manual save via Cmd/Ctrl+S also works.

## Priority keys

Stories in the Backlog carry an alphanumeric priority key in their header:

```
### [~] (Pn) Story 1.1: Fix Mobile Layout
```

Keys use base-36 characters (`0-9`, `a-z`). When you drag a story between two others, the tracker computes a midpoint key so that **only one line changes** in the file. Stories without a `(Pkey)` marker live in the Icebox.

## File format

BMAD Tracker expects the standard BMAD `epics.md` structure:

- A `## Epic List` section containing `### [status] Epic N: Title` entries
- Per-epic sections (`## Epic N: Title`) containing `### [status] Story N.M: Title` entries

The tracker preserves all other content in the file verbatim.

## License

MIT

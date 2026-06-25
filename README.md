# BMAD Tracker

A local-first project tracker for the [BMAD Method](https://github.com/bmadcode/BMAD-METHOD). It reads your `epics.md` file, renders a drag-and-drop board in the browser, and writes changes back to the same file -- so AI agents and humans edit the same source of truth.

## Quick start

A single project:

```
cargo run -- path/to/epics.md
```

Multiple projects — pass a `projects.txt` where each line is the path to an `epics.md` file:

```
cargo run -- path/to/projects.txt
```

With no argument, the tracker looks for `projects.txt` in the current directory:

```
cargo run
```

Open http://127.0.0.1:3456. Set a custom port with `PORT=8080`.

### `projects.txt` format

One `epics.md` path per line. Relative paths are resolved against the `projects.txt` file's own directory; `~/` expands to your home directory. Blank lines and lines starting with `#` are ignored, and any path that can't be resolved is skipped with a warning.

```
# my projects
frontend/epics.md
backend/epics.md
~/work/infra/epics.md
```

Each project shows up in the left sidebar; click one to switch. A project is named after its file stem, except a generically-named `epics.md` is named after its parent directory.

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

`[status]` is one of `[ ]` (Todo), `[~]` (In Progress), or `[x]` (Done).

The tracker preserves all other content in the file verbatim.

### Status markers are optional

A header may omit the `[status]` marker entirely:

```
### Epic 1: Graph-Area Bootstrap Skill
### Story 1.1: Build the importer
```

Such entries are read as **Todo**. The first time you save a change through
the tracker, missing markers are normalized — `### Epic 1: …` becomes
`### [ ] Epic 1: …` — since the marker is how status is stored. This is a
one-line-per-entry change; nothing else in the file is touched.

A marker that is present but unrecognized (e.g. `[?]`) is treated as an error
rather than silently defaulting, so typos surface instead of being masked.

## License

MIT

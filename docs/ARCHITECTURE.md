# Architecture

One library crate (`src/lib.rs`) and a small executable (`src/main.rs`). Dependencies point
downwards only:

```
ui            pages, widgets, charts, typing screen
 |
snapshot      everything the pages show for one profile, loaded at once
 |
db            SQLite repository, migrations, backup, worker thread
 |
training      text generator, adaptive selection, planner
analytics     per-key statistics, error patterns, weakness scoring
progress, achievements
 |
core          typing engine and metrics
keyboard, content, session, config
```

`core`, `analytics` and `training` know neither egui nor SQLite.

## Typing engine

`core::engine::Engine` is a state machine over grapheme clusters, normalized to NFC. It never reads
a clock. Every call receives the time, which makes tests deterministic and lets the interface pass
the moment an event arrived instead of the moment it was drawn.

It records a list of events and keeps the state of each position. Backspace undoes the last action
from a stack, so skipped words and extra characters are restored exactly. Everything shown or stored
later (metrics, charts, statistics, error patterns) is computed from these events.

## Threads

| Thread | Work |
|---|---|
| Main | Window, input, drawing. Never waits for the disk, except in the system file dialogs and when reading or writing settings files of a few kB |
| Database | Owns the only connection and runs jobs in order |
| Audio | Exists only while sound is on |

The interface sends closures to the database thread and receives `Msg` values through a channel. A
message wakes the interface with `request_repaint`. After each change the thread loads a new
`Snapshot`, which the pages share through an `Arc`.

## Drawing

egui redraws only after input or when something asked for it. While idle there are no frames. During
a test the interface asks for a frame every 250 ms for the live numbers, at the exact end of a timed
test, and continuously only while the cursor or the text is moving.

The typing screen splits the text into lines once and lays out only the visible ones. Appending text
to a timed test splits only the lines from the cursor on.

## Storage

`migrations/` holds numbered SQL files that run in one transaction each. The database records the
versions it has. A file from a newer version is refused, not changed.

- `sessions`, `session_metrics`, `session_data` are the source of truth.
- Aggregates per character, key, bigram and trigram, confusions, error patterns, records and daily
  activity are derived. Saving a session updates them in the same transaction. Deleting sessions
  rebuilds them, so the result equals never having typed the session. A test checks this.

The database uses write-ahead logging. A file that is not a database is renamed and a new one is
started. If the database cannot be opened for another reason, the application says so and continues
with a temporary one. Settings are written to a temporary file first and then renamed.

Backups are validated completely before the import starts, and the import is one transaction that
creates a new profile.

## Adding things

- **A word list or code sample:** edit the files in `assets/`. They are compiled in.
- **A layout:** `keyboard::builtin`, or in the settings without code.
- **A setting:** add a field with a default in `config/settings.rs`. Old files stay readable.
- **A table:** add a migration file and list it in `db/mod.rs`. Never change an existing one.

# Keywright

A typing trainer that runs natively and offline. It measures how you type, finds the keys and
combinations that slow you down, explains why it thinks so, and builds practice text around them.

Written in Rust with [egui](https://github.com/emilk/egui) and SQLite. No browser engine, no
account, no network access, no telemetry.

## Install on Windows

Windows 10 or 11, 64-bit. The files are attached to each run of the
[release workflow](../../actions/workflows/release.yml), and to the
[releases](../../releases) once a version is tagged.

- **Installer:** `Keywright-1.0.0-setup.exe`. Installs for the current user without administrator
  rights.
- **Portable:** `Keywright-1.0.0-portable.zip`. Unpack it anywhere and start `keywright.exe`. The
  file `portable.txt` makes it store everything in the `data` folder beside the program.

The files are not signed, so Windows SmartScreen may warn at the first start. `SHA256SUMS.txt`
holds their checksums.

**Uninstall** through *Settings > Apps*. Your history is kept in `%APPDATA%\Keywright`. Delete that
folder to remove it as well. The portable version is removed by deleting its folder.

## Use

Press *Start recommended* on the dashboard, or choose something yourself:

| Page | What it is for |
|---|---|
| Typing tests | Comparable tests by time or word count, each with its own record |
| Practice | Free, accuracy, speed, endurance and burst practice, 12 programming languages, drills, your own texts |
| Adaptive training | Text built around your weak spots, a daily plan, and the reasons behind it |
| Keyboard analytics | Heatmaps, key and combination details, fingers, confused keys, error patterns |
| Progress, History | Filters, charts, records, every stored session |

Default shortcuts, all of which can be changed in the settings:

| Keys | Action |
|---|---|
| Tab, then Enter | Repeat the same text |
| Ctrl+Enter | New text |
| Esc | Leave the test |
| Ctrl+1 … Ctrl+5 | Dashboard, practice, adaptive training, analytics, history |
| Ctrl+Comma | Settings |
| Ctrl+B | Show or hide the sidebar |
| F11 | Fullscreen |

While the clock runs, only restart, leave and fullscreen respond. When the window loses the focus,
the test pauses. Paused tests are saved but do not count for records.

### Your data

Everything is in one folder: `%APPDATA%\Keywright\data` on Windows, `~/.local/share/keywright` on
Linux, `~/Library/Application Support/Keywright` on macOS, or `data` beside the portable program.

| File | Content |
|---|---|
| `keywright.db` | SQLite database with all profiles |
| `settings-N.toml` | Settings of profile N, readable and editable |
| `app.toml` | Last profile and window size |
| `keywright.log` | Warnings and errors, at most about 1 MB |

*Settings > Profiles and data* makes a JSON backup of a profile, imports one as a new profile, and
exports the history and key statistics as CSV. Single keystrokes are only stored after you turn that
on. Text typed with *Type without saving* is never written to disk.

Environment variables: `KEYWRIGHT_DATA` sets the data folder. `KEYWRIGHT_LOG=info` also logs the
start-up time.

## Build

Needs Rust 1.95 or newer. On Linux also `libasound2-dev` (Debian and Ubuntu).

```
cargo run --release          # start
cargo test                   # unit, integration and interface tests
cargo bench                  # timings, about a minute
```

The Windows packages need [Inno Setup 6](https://jrsoftware.org/isinfo.php) and
[cargo-about](https://github.com/EmbarkStudios/cargo-about):

```
cargo build --release
cargo about generate about.hbs -o THIRD_PARTY.html
pwsh installer/package.ps1   # writes dist/
```

GitHub Actions does the same on every push to `main`, and also tests on Windows, installs, starts
and uninstalls the result, and checks dependencies for known vulnerabilities and licenses. Pushing
a tag such as `v1.0.0` publishes a release.

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [How the numbers and the adaptive training work](docs/ALGORITHMS.md)
- [Measured performance](docs/BENCHMARKS.md)
- [Known limitations](docs/KNOWN_LIMITATIONS.md)

## License

[MIT](LICENSE). The word lists, sentences, paragraphs, code samples and icon in `assets/` were made
for this project and share that license. `THIRD_PARTY.html`, included in the packages, lists the
licenses of all libraries and bundled fonts.

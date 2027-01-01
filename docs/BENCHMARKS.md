# Measured performance

Measured on 1 January 2027 with the Windows release build of version 1.0.0 from GitHub Actions.

- Intel Core i5-14400F, 15.8 GB RAM, NVIDIA GeForce RTX 5060, 1920 pixels wide at 143 Hz
- Windows 11 Pro 10.0.26300, other programs open as in normal use

These are single runs on one computer. Expect other numbers elsewhere, above all for memory, which
depends on the graphics driver.

## Targets

| | Target | Measured | |
|---|---:|---:|---|
| Executable | < 20 MB | 13.2 MB | met |
| Start until the first page is ready | < 1 s | 0.23 to 0.24 s | met |
| Memory, idle | < 40 MB | 50.4 MB | **missed** |
| Memory, typing | < 80 MB | 50.6 MB | met |
| Processor, idle | about 0 | 0 in 12 of 12 seconds | met |
| Processor, typing about 100 WPM | | 2.4% of one core | |
| Processing a key press | < 5 ms | 0.06 ms, at most 1.6 ms | met |
| Frames per second | 60 | see below | computing time met |

**Memory** is the private working set, which Task Manager shows, with 1,000 stored sessions. The
complete working set, including libraries shared with other programs, is 87 MB. An empty window
made with the same libraries (`examples/empty_window.rs`) already needs 35.6 MB on this computer,
so Keywright itself adds about 15 MB. Getting below 40 MB would need a different way of drawing.

**Start-up** counts from the start of the program to the first page with its data. Both runs had the
file in the disk cache. A start right after booting was not measured.

**Key press** is a whole typing frame: input, engine, layout and tessellation. **Frames** below leave
out the graphics card and the display, and 16.7 ms are available for each at 60 frames per second.
The delay from the physical key to the changed pixel was not measured.

## Operations

`cargo bench`, with a database of 10,000 sessions of 30 seconds to a minute each:

| Operation | Runs | Median ms | 99% ms | Max ms |
|---|---:|---:|---:|---:|
| Engine: one key press | 11145 | 0.0004 | 0.0005 | 0.2343 |
| Metrics of a 300-word session | 200 | 0.0682 | 0.2477 | 0.6629 |
| Key statistics of a 300-word session | 200 | 0.6899 | 2.1117 | 5.9141 |
| Generate 50 words | 200 | 0.0053 | 0.0359 | 0.0603 |
| Store a session, 0 to 10,000 in the database | 10000 | 2.2763 | 21.2431 | 87.3391 |
| Load a profile with 10,000 sessions | 20 | 58.7509 | 94.4369 | 145.4865 |
| Choose adaptive targets | 200 | 0.0695 | 0.1584 | 0.4437 |
| Open one session | 100 | 0.0883 | 0.3289 | 0.5614 |
| Delete a session and rebuild all statistics | 1 | 1458.8757 | 1458.8757 | 1458.8757 |
| Frame: dashboard, 10,000 sessions | 100 | 0.3114 | 0.9923 | 1.0434 |
| Frame: keyboard analytics | 100 | 0.7659 | 1.7733 | 2.2691 |
| Frame: progress, 10,000 sessions | 100 | 5.0728 | 8.9224 | 9.0888 |
| Frame: history, 10,000 sessions | 100 | 4.0911 | 6.0379 | 6.0543 |
| Frame: typing, one key per frame | 1500 | 0.0598 | 0.1550 | 1.6051 |

The database then has a size of 117 MB. Storing and loading run on a separate thread. The slowest
operation is deleting a session, which recalculates all statistics of the profile in 1.5 s.

## Repeat the measurements

```
cargo bench
cargo build --release --examples
pwsh installer/measure.ps1 target/release/keywright.exe target/release/examples/demo_data.exe
pwsh installer/measure.ps1 target/release/examples/empty_window.exe
```

`measure.ps1` posts simulated keys to the window. Do not touch the window meanwhile.

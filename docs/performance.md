# Performance

Measured on an Apple M3 Pro with 18 GB of memory, macOS 27, release build, version 0.1.0. Repeat the engine figures with `cargo run --release --example bench -p bifold-core`.

| Engine, folder of 100,000 files | Median |
| --- | ---: |
| Open and sort | 150 ms |
| Sort by size | 32 ms |
| Filter `*.jpg` | 12 ms |
| Read the 60 visible rows | under 0.1 ms |
| Search by name | 130 ms |
| Search by content | 424 ms |

| Engine, one file of 256 MB | Median |
| --- | ---: |
| Copy on the same volume (APFS clone) | 0.4 ms |
| SHA-256 | 119 ms |
| ZIP, fastest level, random data | 2.3 s |

| App | |
| --- | ---: |
| Start until both panels are filled | 0.18 to 0.19 s; 0.44 s the first time |
| Memory with a folder of 20,000 files open | 50 MB |
| Processor time over 15 idle seconds | 0.01 s |
| Size of the app / the download | 6.4 MB / 3.2 MB |

## What the history costs

5,000 files of 4 KB, middle of seven runs, `cargo run --release --example history_cost -p bifold-core`:

| | Without history | With history |
| --- | ---: | ---: |
| Copy to a new place | 910 ms | 970 ms |
| Copy over existing files, keeping the old ones | 1,068 ms | 1,653 ms |

# Performance

Measured on an Apple M3 Pro with 18 GB of memory, macOS 27, release build, version 0.4.1. Repeat the engine figures with `cargo run --release --example bench -p bifold-core`.

| Engine, folder of 100,000 files | Median |
| --- | ---: |
| Open and sort | 157 ms |
| Sort by size | 31 ms |
| Filter `*.jpg` | 12 ms |
| Read the 60 visible rows | under 0.1 ms |
| Search by name | 140 ms |
| Search by content | 460 ms |

| Engine, one file of 256 MB | Median |
| --- | ---: |
| Copy on the same volume (APFS clone) | 0.4 ms |
| SHA-256 | 117 ms |
| ZIP, fastest level, random data | 2.2 s |

| App | |
| --- | ---: |
| Start until both panels are filled | 0.19 to 0.22 s; 0.33 s the first time (debug build) |
| Memory with a folder of 20,000 files open | 57 MB |
| Memory with a folder of 100,000 files open | 58 MB |
| Processor time over 15 idle seconds | 0.09 s |
| Size of the app / the download | 8.8 MB / 4.2 MB |

## What the history costs

5,000 files of 4 KB, middle of seven runs, `cargo run --release --example history_cost -p bifold-core`:

| | Without history | With history |
| --- | ---: | ---: |
| Copy to a new place | 1,047 ms | 1,093 ms |
| Copy over existing files, keeping the old ones | 1,254 ms | 1,981 ms |

## Not measured

Archives other than ZIP, remote servers, and drives that stop answering.

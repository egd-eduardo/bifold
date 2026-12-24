# Architecture

```
macos/   Swift, AppKit      windows, panels, keys, menus, Trash, Quick Look
windows/ Rust, Win32        the same for Windows; calls the engine directly
linux/   Rust, GTK 4        the same for Linux; calls the engine directly
   |     C interface        engine/ffi/include/bifold.h
engine/ffi   Rust           JSON requests, jobs, listing handles, panics contained
engine/core  Rust           everything that touches files; knows nothing about a UI
```

The Windows and Linux apps are written in the same language as the engine, so they need no C interface. Each front end follows the conventions of its system.

## Engine modules

| Module | Job |
| --- | --- |
| `ops` | Copy, move, delete, rename, attributes, conflicts |
| `archive` | Read, create, modify and extract archives |
| `listing` | A folder or archive in memory: sorting, filtering, selection |
| `search`, `compare`, `tools` | Find; compare and synchronise; batch rename, checksums, duplicates, split and join |
| `view` | Paged text and hexadecimal reading |
| `job` | Progress, pause, cancel, questions to the user |
| `platform` | The only place with system calls that differ |

## The C interface

- `bf_call` runs something short and returns at once.
- `bf_start` runs a job on its own thread. Callbacks report progress, results and questions. A job waits for the answer to a question.
- A listing is a handle. Rows are read one at a time without JSON, so a table draws only what is visible, however large the folder.

## How data is kept safe

- A copy is written as `.bifold-*.part` next to its destination, flushed, then renamed with a system call that refuses to overwrite. A replaced file stays intact until the new one is complete.
- Conflicts are settled before any byte is copied.
- A move between volumes deletes the source only after the copy is flushed and only if the source has not changed.
- Archives are changed by writing a new one and swapping it in.
- Extraction goes to a private folder first. Entries that would leave the destination are refused, links are created last and only when they stay inside, and archives that expand suspiciously need consent.
- The mark for downloaded files (quarantine, Mark of the Web) is passed on to extracted files.
- Folders are never deleted through a symbolic link, and system folders and the home folder are refused.

## The macOS app

One window, two `Panel` controllers. The table's selected row is the cursor; the engine holds the marks. Folders load on a background thread and a kernel event source reports changes, so nothing is polled. `Command` lists everything a user can invoke, and menus, toolbar, keys and the function bar all run through `MainWindow.run`.

## The Linux app

One GTK window with its own event loop. Lists use a model that knows only how many rows there are; what is visible is read from the engine as it is drawn. Work runs on threads that report back to the main one. The key for server connections is in the desktop's password store (Secret Service), and documents are opened only with the program the desktop has set for them.

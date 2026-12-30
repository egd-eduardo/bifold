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
| `history` | What was done, step by step, and taking it back |
| `addons` | The person's own commands: building the arguments, running, matching letters for the palette |
| `disguise` | Misleading names, and what a file really contains |
| `found` | Search results that a panel shows like a folder |
| `admin` | Steps the system refused, and on macOS and Linux the helper that does them with an administrator’s rights |
| `clock` | Dates in the zone of the computer, from the system’s own functions |
| `help` | The topics behind F1 in ten languages, their search, and the links to the chapters of the videos |
| `view` | Paged text and hexadecimal reading |
| `job` | Progress, pause, cancel, questions to the user |
| `i18n` | The words of all three apps in every language |
| `platform` | The only place with system calls that differ |

## The C interface

- `bf_call` runs something short and returns at once.
- `bf_start` runs a job on its own thread. Callbacks report progress, results and questions. A job waits for the answer to a question.
- A listing is a handle. Rows are read one at a time without JSON, so a table draws only what is visible, however large the folder.

## Languages

The English text in the code is the key, and `engine/core/languages/<code>.json` holds its translation. What is missing shows in English. The Rust code uses `tr` and `t!`; the Mac app receives the whole list from the engine once, before its first window. Values take the place of `{}`, or of `{1}`, `{2}` where a language needs another order. Where a plural has two forms, as in Lithuanian and Ukrainian, both are written with a `|` between them, and `form` in `i18n.rs` picks one. `engine/core/tests/languages.rs` reads the source of all three apps and fails if a text has no translation, or a translation no text.

## How data is kept safe

- A copy is written as `.bifold-*.part` next to its destination, flushed, then renamed with a system call that refuses to overwrite. A replaced file stays intact until the new one is complete.
- Conflicts are settled before any byte is copied.
- A move between volumes deletes the source only after the copy is flushed and only if the source has not changed.
- Archives are changed by writing a new one and swapping it in.
- Extraction goes to a private folder first. Entries that would leave the destination are refused, links are created last and only when they stay inside, and archives that expand suspiciously need consent.
- The mark for downloaded files (quarantine, Mark of the Web) is passed on to extracted files.
- Folders are never deleted through a symbolic link, and system folders and the home folder are refused.

## How undo works

Each operation has two files in the folder `history` beside the settings: `<id>.json` says what it was and how it ended, `<id>.steps` lists every change, one JSON object a line, in the order it happened. A front end switches this on with `configure`; without that nothing is recorded.

- Before a file is replaced, it is kept as a clone or hard link (moved aside where a drive has neither), in `history/kept/<id>`, or in `.bifold-kept/<id>` on another drive.
- Undoing walks the steps backwards. A step that is already undone is passed over, so an undo that was stopped can run again.
- It only renames to free names and moves to the Trash. A file is touched only if its size and time are those that Bifold gave it.
- An undo is an operation with steps of its own. Undoing it is redo.
- While an operation runs, its steps file is locked. One without an end and without a lock was interrupted.

## How an operation continues

A copy or move also writes `<id>.plan` with its sources and destinations. Continuing runs it again in the same way, passing over files whose steps say that they arrived and that are unchanged since. A file cut off in the middle has only its temporary name, so it is copied again.

## How own commands run

The arguments are split first and the files put in afterwards, so a name with spaces or quotes stays one argument. A command that would place a name inside a script for a shell is refused. The program is a process of its own, without a window of Bifold waiting for it.

## The macOS app

One window, two `Panel` controllers. The table's selected row is the cursor; the engine holds the marks. Folders load on a background thread and a kernel event source reports changes, so nothing is polled. `Command` lists everything a user can invoke, and menus, toolbar, keys and the function bar all run through `MainWindow.run`.

## The Linux app

One GTK window with its own event loop. Lists use a model that knows only how many rows there are; what is visible is read from the engine as it is drawn. Work runs on threads that report back to the main one. The key for server connections is in the desktop's password store (Secret Service), and documents are opened only with the program the desktop has set for them.

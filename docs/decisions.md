# Technology decisions

## Rust engine, native front ends

| Option | Verdict |
| --- | --- |
| **Rust core with AppKit, later WinUI or Win32** | Chosen. Small, truly native on each system, memory-safe where files are handled. Costs one front end per system. |
| Qt (C++) | One code base, but looks foreign on macOS, adds tens of megabytes and LGPL duties. |
| Tauri | Light, but a web view cannot match a native table for large folders, drag and drop, and accessibility. |
| Electron | Ruled out: memory and size. |
| Flutter, Avalonia | Draw their own controls; weak on native menus, Quick Look and file promises. |
| Swift everywhere | Little reach on Windows. |

The app uses AppKit alone. It needs precise keyboard handling in a large table, which AppKit is built for, and it builds without the full Xcode.

## GTK 4 on Linux

GTK is on every GNOME-based system already and its list view stays fast with very large folders. Version 4.12 is the minimum, because earlier ones cannot place the cursor in a list reliably. Qt would suit KDE better but brings a second language. A Flatpak was left for later: its sandbox would keep a file manager away from most files.

## Licence: Apache 2.0

| Licence | Consideration |
| --- | --- |
| MIT | Simple, but silent on patents. |
| **Apache 2.0** | Chosen. As permissive as MIT, with an explicit patent grant and clear terms for contributions. |
| GPLv3 | Would keep forks open, but limits reuse of the engine and complicates app stores. |

Every dependency is permissive. `scripts/notices.py` fails the build if one is not.

## RAR

The free UnRAR source forbids recreating the RAR compressor, which is not compatible with an open source licence. Bifold reads RAR through `bsdtar` (libarchive), which macOS and Windows already include and Linux systems offer. It never writes RAR.

## Servers through rclone

Writing safe clients for seven protocols is a project of its own. rclone (MIT) is mature and covers them all. It runs as a separate process, so a fault in it cannot take the app down, and it is downloaded only by people who connect to servers, which keeps the app at a few megabytes.

Bifold talks to it over a socket that is a file in a private folder, on Windows too, so there is no port that other people on the computer could reach. Windows sometimes loses the signal that such a connection was closed, so an answer is read by its stated length and never by waiting for the end. A job object ends rclone together with Bifold.

Windows cannot store every name that a server can have. Such characters are moved to the private range of Unicode at U+F000, as WSL and Cygwin do, and back on the way up. Leaving the files out or changing their names for good would lose something.

## Updates signed by the author

A checksum beside a download proves nothing once somebody can change both, so the list of files is signed with a key that GitHub never sees. The format is minisign’s, checked with its own small library (MIT, no dependencies). Sparkle and WinSparkle are proven, but each covers one system, and none covers Linux; one piece of the engine serves all three. The system’s own `curl` does the download, which brings its certificates and proxies and no TLS library of ours.

Bifold asks once before it ever looks by itself, because even that tells GitHub an internet address. Installing always waits for a click. Bifold installs nothing as administrator, so a `.deb` goes to the system. If the key is lost, everybody has to install one version by hand.

## English text as the key for translations

A message in the code stays readable, and a missing translation shows English instead of a code. The usual tools (gettext, Fluent) would each have needed a second system for the Mac app; one list in the engine serves all three. The price is that a corrected English text needs its key changed in every file, which a test points out.

## No cross-platform Trash library

The library in common use was unmaintained. Each front end hands the engine a function that uses the system's own Trash.

## Our own undo instead of the system's

Finder and Explorer offer undo to programs that let them do the copying, but both forget it when they close and neither brings back a replaced file. Bifold's engine does each step itself, so it can write the steps down. The price is a small file for each operation, which contains the names of your files and never leaves the computer.

## Own commands before plugins

A plugin inside the program can crash it and read everything it holds. A command is a separate process that people already understand: a program and its arguments. The same settings work on all three systems. Plugins can come later if people ask for something that commands cannot do.

## Where settings are kept

One JSON file, readable and editable: tabs, workspaces and commands are lists within lists, which an INI file cannot hold cleanly, and two formats would mean two sets of faults. A second, tiny file beside the program says where it is, with the way from the program, so that a stick may get another drive letter. Only the settings move. The history names files of one computer, and the key to connections is in its password store.

## Colours that stay readable

People choose five colours; the engine derives the others, such as text on the cursor, and moves them towards white or black until they can be read. It does so for all three systems, which only draw.

## Administrator rights only for what was refused

A file manager that always runs as administrator turns every slip into damage to the system. So Bifold keeps the person’s rights and offers more only after a refusal.

On a Mac and on Linux, a program cannot gain rights later, and a graphical program should not run as root (Wayland does not even allow it by default). A small helper does the refused steps instead: the same program, started through the system’s own password dialog, so there is nothing more to install or sign. A permanent service (`SMAppService`, a polkit action of our own) would need a signature from Apple or a file that only a package can install, and would stay on the computer.

On Windows, restarting as administrator is what people know from other programs, and all of Bifold works at once. The price is that everything then has these rights, so the title says it, and there is no way to remember the choice.

## Search results are the files themselves

The list in the panel keeps only paths, below the folder that was searched. Every command of a panel works on them without a special case, and a renamed or moved file is the real one. The list lives in memory: written to disk, it would soon be wrong. A command that needs one folder, such as New Folder or Paste, says so instead of guessing.

## Donations

None now. If the project ever accepts them, they will be voluntary, live in `FUNDING.yml` and one line in About, and unlock nothing. Candidates to compare then: GitHub Sponsors (no fee, fits the repository), Open Collective (public accounts, takes a share), Liberapay (small, recurring). The maintainer must open the account and check the tax side.

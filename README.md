<p align="center"><img src="docs/images/icon.png" width="128" alt=""></p>
<h1 align="center">Bifold</h1>
<p align="center">The two-panel file manager that can take it back. Native, free and open source.</p>

![Two panels side by side](docs/images/panels-light.png)

Bifold puts two folders next to each other and lets you do everything from the keyboard: F5 copies to the other side, F6 moves, F3 looks inside. If you know orthodox file managers, your fingers already know Bifold. If you don't, it still behaves like any other app on your system.

**[Download the latest version](https://github.com/egd-eduardo/bifold/releases/latest)** for macOS 13 or later on Apple silicon, and for Windows 10 (1809) or later and Linux with GTK 4.12 or newer, both on Intel/AMD and ARM. The Windows and Linux apps do not have everything the Mac app has. See [known limitations](docs/known-limitations.md).

## Install

1. Download the `.dmg` from [Releases](https://github.com/egd-eduardo/bifold/releases/latest) and drag Bifold to Applications.
2. This build is not notarised by Apple, so macOS blocks it the first time. Open it once, then choose **System Settings › Privacy & Security › Open Anyway**.

On Windows, download the `setup.exe` for your processor (`x64` for Intel and AMD, `arm64` for ARM), or the portable ZIP, which keeps its settings in its own folder. Neither needs an administrator. The files are not signed, so SmartScreen warns the first time: choose **More info › Run anyway**.

On Linux, you need Ubuntu 24.04, Debian 13, Fedora 39 or anything newer. Download the `.deb` for your processor (`amd64` for Intel and AMD, `arm64` for ARM) and install it with `sudo apt install ./Bifold-*.deb`. On other systems, unpack the `.tar.gz` and run `./install.sh`, which installs for you alone and needs no administrator.

From version 0.7.0 on, Bifold updates itself: choose **Check for Updates…** in the Bifold menu on a Mac, or in Help on Windows and Linux. Older versions need a newer one installed by hand once.

Or [build it yourself](docs/building.md).

![Bifold on Windows](docs/images/windows.png)

![Bifold on Linux](docs/images/linux.png)

## Learn it in 5 minutes

[![Watch the tutorial](docs/images/tutorial/video.jpg)](https://youtu.be/S0E-MdFAGB4)

[Watch the video on YouTube](https://youtu.be/S0E-MdFAGB4) or [read the illustrated tutorial](docs/tutorial.md), for Mac, Windows and Linux.

## What it does

- **Undo that lasts**: copies, moves, renames, extracted archives and synchronised folders can be undone, also after a restart. A file you replaced comes back. Bifold says first what will happen, never overwrites anything, and leaves alone what you changed since
- **Continue** a copy or move that was interrupted, without copying again what arrived
- **Command palette** (⇧⌘P, Ctrl+Shift+P) and **your own commands**: run any program on the selected files with a button or key
- **Misleading names** such as `invoice.pdf.exe` stand out, and Bifold asks before opening them
- **Buttons you arrange**: right-click a bar, untick Lock Buttons, and drag
- **Workspaces**: keep both panels with all their tabs under a name, one for each project, and go back to what was open before
- **Two panels with tabs** that can be locked, breadcrumbs, type-to-jump, quick filter, favourites, and columns you choose
- **Copy and move safely**: files are written under a temporary name and swapped in when complete. Pause, cancel, retry, keep both, replace if newer, verify after copying
- **Archives as folders**: browse, create and edit ZIP, 7z and TAR (GZ, BZ2, XZ). Passwords for ZIP and 7z. Read RAR, CAB, ISO and more
- **Viewer** for text in many encodings, hexadecimal, and on a Mac everything Quick Look can show
- **Preview pane**, if you switch it on: shows the text or picture under the cursor, on a Mac also PDF, documents, sound and film
- **Find files** by name, content, size, date and type, also inside archives by name
- **Servers and cloud storage**: SFTP, FTP, WebDAV, S3, Google Drive, OneDrive and Dropbox, with encrypted sign-in details
- **See what fills the disk**, as a picture and a list
- **Compare and synchronise** folders, with every change shown before anything happens
- **Batch rename** with live preview, checksums, duplicate finder, split and join
- **Updates from within Bifold**, with the author’s signature checked first
- **Ten languages**: Chinese (simplified), English, French, German, Hindi, Japanese, Lithuanian, Portuguese, Spanish and Ukrainian
- **Your own programs** for viewing and editing by file type, your own shortcuts; light and dark on macOS and Linux

![Compare and synchronise](docs/images/synchronise-dark.png)

## Keys

| Key | Action | Key | Action |
| --- | --- | --- | --- |
| F3 | View | Tab | Other panel |
| F4 | Edit | Return | Open |
| F5 | Copy | Backspace | Enclosing folder |
| F6 | Move | Space, Insert | Select |
| F7 | New folder | Num + / Num − | Select / deselect group |
| F8 | Move to Trash | ⇧F6, F2 | Rename |
| F9 | Settings | ⌘F | Find files |
| F10 | Quit | ⌘L | Type a path |
| ⌘Z | Undo | ⇧⌘Z | Redo |

If your top row controls brightness and sound, hold **fn** or use **⌘3 to ⌘8** for F3 to F8. All keys can be changed in Settings › Shortcuts.

On Windows and Linux, use Ctrl where the table shows ⌘. Shift+Delete deletes permanently.

<!-- The link #promises is the privacy policy address that Bifold gives for Google’s pages: keep the heading. -->
## Promises

No telemetry, no background service, no administrator password. Bifold uses the network only for the servers you connect to, to download [rclone](https://rclone.org) once when you first do, and to look on GitHub for a new version, daily only if you agree. It sends nothing about you or your files. Previewing a file never runs it. No paid version.

## Documentation

[Tutorial](docs/tutorial.md) · [Architecture](docs/architecture.md) · [Technology decisions](docs/decisions.md) · [Building and testing](docs/building.md) · [Performance](docs/performance.md) · [Known limitations](docs/known-limitations.md) · [Roadmap](docs/roadmap.md) · [Assessment](docs/assessment.md) · [Releasing](docs/releasing.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

## Credits

Created by Eduardo Dias. Many parts were made using AI.

## Licence

[Apache License 2.0](LICENSE). Components by others are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Bifold is an independent project. It is not affiliated with or derived from any other file manager.

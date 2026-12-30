<p align="center"><img src="docs/images/icon.png" width="128" alt=""></p>
<h1 align="center">Bifold: two-panel file manager for Mac, Windows and Linux</h1>
<p align="center">The dual-pane file manager that can take it back. Native, free and open source.</p>

![Bifold on a Mac: two panels with files side by side](docs/images/panels-light.png)

Bifold puts two folders next to each other and lets you do everything from the keyboard: F5 copies to the other side, F6 moves, F3 looks inside. If you know orthodox file managers, your fingers already know Bifold. If you don't, it still behaves like any other app on your system.

**[Download the latest version](https://github.com/egd-eduardo/bifold/releases/latest)** for macOS 13 or later on Apple silicon, and for Windows 10 (1809) or later and Linux with GTK 4.12 or newer, both on Intel/AMD and ARM. The Windows and Linux apps do not have everything the Mac app has. See [known limitations](docs/known-limitations.md).

## Install

1. Download the `.dmg` from [Releases](https://github.com/egd-eduardo/bifold/releases/latest) and drag Bifold to Applications.
2. This build is not notarised by Apple, so macOS blocks it the first time. Open it once, then choose **System Settings › Privacy & Security › Open Anyway**.

On Windows, download the `setup.exe` for your processor (`x64` for Intel and AMD, `arm64` for ARM), or the portable ZIP, which keeps its settings in its own folder and can run from a USB stick. Neither needs an administrator. The files are not signed, so SmartScreen warns the first time: choose **More info › Run anyway**.

On Linux, you need Ubuntu 24.04, Debian 13, Fedora 39 or anything newer. Download the `.deb` for your processor (`amd64` for Intel and AMD, `arm64` for ARM) and install it with `sudo apt install ./Bifold-*.deb`. On other systems, unpack the `.tar.gz` and run `./install.sh`, which installs for you alone and needs no administrator.

From version 0.7.0.1 on, Bifold updates itself: choose **Check for Updates…** in the Bifold menu on a Mac, or in Help on Windows and Linux. From 0.7.0 or older, install a newer version by hand once; your settings stay.

Or [build it yourself](docs/building.md).

![Bifold, a two-panel file manager, on Windows 11](docs/images/windows.png)

![Bifold, a two-panel file manager, on Linux](docs/images/linux.png)

## Learn it in a minute, or in detail

[**Watch it in your language**](https://egd-eduardo.github.io/bifold/#videos): the page follows your browser and lets you choose another one.

<!-- videos: written by scripts/videos.py -->
| Language | 1 minute | Everything, with chapters |
| --- | --- | --- |
| English | [Quick view](https://youtu.be/5EpRDHfcRAw) | [Every part, step by step](https://youtu.be/BkQuejgIXGc) |
| Deutsch | [Kurzer Überblick](https://youtu.be/WBsN6yfq8sA) | [Alles, Schritt für Schritt](https://youtu.be/nLOu9PzWGhQ) |
| Español | [Vista rápida](https://youtu.be/VCRCCKaICvQ) | [Todo, paso a paso](https://youtu.be/6_WFVeAKvI8) |
| Français | [Aperçu rapide](https://youtu.be/OJXpWxIZr1E) | [Tout, étape par étape](https://youtu.be/NnsCJ66m12I) |
| हिन्दी | [संक्षिप्त परिचय](https://youtu.be/NzKJPRNfdYs) | [सब कुछ, कदम दर कदम](https://youtu.be/ofdP5iZK4wI) |
| 日本語 | [かんたん紹介](https://youtu.be/nlZ8EfcNeqY) | [すべてを、順を追って](https://youtu.be/gLa2Rl-IgNk) |
| Lietuvių | [Trumpa apžvalga](https://youtu.be/ow59klh2-Wk) | [Viskas žingsnis po žingsnio](https://youtu.be/63bGiJpppho) |
| Português | [Visão rápida](https://youtu.be/F4WcKmmJ6Wg) | [Tudo, passo a passo](https://youtu.be/YF2QNc4LaMI) |
| Українська | [Короткий огляд](https://youtu.be/6r-ib8FBw_k) | [Усе, крок за кроком](https://youtu.be/JIx1q_4zv9E) |
| 简体中文 | [快速了解](https://youtu.be/l63LtyEed1Q) | [全部功能，分步讲解](https://youtu.be/U8_57_ec38I) |
<!-- /videos -->

Or read [the illustrated tutorial](docs/tutorial.md), for Mac, Windows and Linux. **F1** opens a step-by-step help from version 0.7.0.1 on. The voices in the videos are computer-generated.

For companies: [architecture review document](docs/architecture-review.md).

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
- **Find files** by name, content, size, date and type, also inside archives by name; the results can be listed in a panel, to select, copy, move and rename them there together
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
| F6 | Move or rename | Space, Insert | Select |
| F7 | New folder | Num + / Num − | Select / deselect group |
| F8 | Move to Trash | ⇧F6, F2 | Rename |
| F9 | Settings | ⌘F | Find files |
| F10 | Quit | ⌘L | Type a path |
| ⌘Z | Undo | ⇧⌘Z | Redo |

If your top row controls brightness and sound, hold **fn** or use **⌘3 to ⌘8** for F3 to F8. All keys can be changed in Settings › Shortcuts.

On Windows and Linux, use Ctrl where the table shows ⌘. Shift+Delete deletes permanently.

<!-- The link #promises is the privacy policy address that Bifold gives for Google’s pages: keep the heading. -->
## Promises

No telemetry, no background service. An administrator password is needed only if you choose to do what the system refused you, and only the system sees it. Bifold uses the network only for the servers you connect to, to download [rclone](https://rclone.org) once when you first do, and to look on GitHub for a new version, daily only if you agree. It sends nothing about you or your files. Previewing a file never runs it. No paid version.

## Documentation

[Tutorial](docs/tutorial.md) · [Architecture](docs/architecture.md) · [Technology decisions](docs/decisions.md) · [Building and testing](docs/building.md) · [Performance](docs/performance.md) · [Known limitations](docs/known-limitations.md) · [Roadmap](docs/roadmap.md) · [Assessment](docs/assessment.md) · [Releasing](docs/releasing.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

## Credits

Created by Eduardo Dias. Many parts were made using AI.

## Licence

[Apache License 2.0](LICENSE). Components by others are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Bifold is an independent project. It is not affiliated with or derived from any other file manager.

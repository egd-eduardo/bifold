# Bifold: architecture review

**About Bifold 0.7.0.2 · 30 December 2026.** This document is for anyone who wants Bifold approved in a company or an institution. It answers the usual questions of a software architecture review, and says plainly where Bifold falls short. It is updated with every version.

## 1. In short

| | |
| --- | --- |
| What it is | A file manager with two panels, for desktop computers |
| Who makes it | Eduardo Dias, one person. Many parts were written with AI |
| Licence | Apache 2.0, free of charge, source at [github.com/egd-eduardo/bifold](https://github.com/egd-eduardo/bifold) |
| Runs on | macOS 13 or later (Apple silicon); Windows 10 (1809) or later and Linux with GTK 4.12 or later (Intel/AMD and ARM) |
| Size | Downloads of 3 to 6 MB; about 60 MB of memory with 100,000 files open |
| Server side | None. There is no account, no service and no cost to run |
| Administrator rights | Not needed. Only after the system refused a step does Bifold offer to do it as administrator; [section 6](#administrator-rights) says how. A Linux `.deb` is installed by the system, as every package is |
| Personal data collected | None. No telemetry, no advertising, no crash reports |
| Network | Looks for new versions, if the person agrees, and connects to servers that the person adds |
| Support | Best effort through GitHub. No contract, no guaranteed times |

**The three points a reviewer will want to weigh:** the programs are not signed by Apple or Microsoft ([section 6](#6-security)), one person maintains it ([section 11](#11-risks-and-what-reduces-them)), and it is a young program ([section 9](#9-quality) says what was tested).

![Bifold with two panels](images/panels-light.png)

## 2. What it does

People see two folders side by side and copy, move, rename, compare, synchronise, search, pack and view files. Copies, moves and renames can be undone, also after a restart. Folders on servers and in cloud storage can be one of the two sides.

![Comparing two folders](images/synchronise-dark.png)

It opens documents in the programs that the person has already. It has no editor and does not change the content of documents itself.

## 3. Surroundings and network

![What Bifold talks to](images/review/context.svg)

| Destination | When | What is sent | How to avoid it |
| --- | --- | --- | --- |
| `github.com`, and where GitHub stores its downloads | Once a day after the person agreed, or when they choose Check for Updates | An ordinary download request with the name “Bifold”; GitHub sees the internet address | Answer no, or block it: everything else works |
| `downloads.rclone.org` | Once, after a question, when servers are first set up | An ordinary download request | Do not set up servers, or install [rclone](https://rclone.org) beforehand |
| Servers the person adds | While they use them | File names, files and the sign-in | Do not add any |

- Nothing listens on the network. While somebody signs in to Google Drive, OneDrive or Dropbox, rclone waits for the browser’s answer on `127.0.0.1:53682`, which other computers cannot reach.
- The downloads use the system’s own `curl` (rclone on the Mac: the system’s own network functions), so proxies and certificates of the system apply. Only HTTPS is accepted.
- Bifold works without any network.

## 4. Building blocks

![The parts of Bifold](images/review/parts.svg)

One engine does all work on files. Each system has its own front end made with that system’s own controls, not a web page in a window. The engine is written in Rust, which rules out most memory errors where files and archives are read; the few places that call the system directly are marked `unsafe` and explained. [Architecture](architecture.md) goes deeper and [Technology decisions](decisions.md) says why it was built like this.

| Technology | Where |
| --- | --- |
| Rust | Engine, Windows app, Linux app |
| Swift, AppKit | Mac app |
| GTK 4 | Linux app, taken from the system |
| [rclone](https://rclone.org) 1.76.1 (Go, MIT) | A separate program for servers, downloaded only by people who want them |

## 5. Data

| What | Where | Protection |
| --- | --- | --- |
| Settings, favourites, workspaces | macOS: `~/Library/Application Support/Bifold` · Windows: `%APPDATA%\Bifold` · Linux: `~/.config/bifold` · portable: beside the program. On Windows and Linux, the person can choose another folder | Rights of the person’s own folder |
| History: names and places of the files in each operation, for 30 days, 500 operations at most | Folder `history` in the person’s settings folder, or beside a portable program | The same. It never leaves the computer |
| Replaced files, kept for undoing, for 30 days and up to 5 GB; can be switched off | `history/kept`, or `.bifold-kept` on the drive of the file | The same as the file had |
| Sign-in details for servers | macOS: folder `servers` beside the settings; Windows: `%LOCALAPPDATA%\Bifold`; Linux: `~/.local/share/bifold` | Encrypted; the key is in the password store of the system |
| Passwords of archives | Memory only | Gone when Bifold closes |

All of it belongs to the person and stays on the computer. Settings can be exported to a file; they do not contain sign-in details.

### What happens when a file is copied

![How a file is copied over another one](images/review/copy.svg)

A question about an existing file looks like this. Nothing is replaced without an answer, unless the person chose otherwise.

![Bifold asks before replacing a file](images/tutorial/conflict.jpg)

Compare and synchronise shows every change before it happens, and permanent deletion always asks.

## 6. Security

### Where trust ends

![Boundaries of trust with servers](images/review/servers.svg)

| Threat | Answer |
| --- | --- |
| An archive tries to write outside its folder, or to fill the disk | Unpacked in a private folder first; entries that would leave it are refused; suspicious growth needs consent |
| A file pretends to be something else, such as `invoice.pdf.exe` | Marked in the list, and a question before it is opened |
| A downloaded file loses its warning mark when unpacked | The mark (quarantine, Mark of the Web) is passed on |
| Another program pretends to be the helper with administrator rights, or to be Bifold | Each side asks the system who is at the other end of the socket, and refuses anybody else |
| A link is put in the way of a step with administrator rights | On macOS and Linux, folders are settled when the person agrees; the helper checks where a new file really is before it writes to it, and gives ownership by the open file, not by its name. The bit that lets a program run with its owner’s rights is removed |
| Somebody changes a download or the release page | Each release carries a list signed with Ed25519. The private key is not on GitHub |
| Somebody offers an old version with a known flaw | Never installed: only higher versions are |
| rclone is changed on the way | Its SHA-256 is built into Bifold. A copy that the person installed themself is used as it is |
| Another account on the computer reaches the connections | The socket is in a folder closed to others, and the details are encrypted |
| A file name is used to run a command | File names are handed to other programs as separate arguments, never as text for a shell |
| Selecting or previewing a file runs it | Nothing is ever run by selecting, viewing or previewing |

### Administrator rights

Bifold runs with the rights of the person. When the system refuses a step or a folder, Bifold can offer to go on as administrator. Nothing happens without a click, and the system itself asks for the password or for consent. Bifold never sees a password.

| System | How |
| --- | --- |
| macOS, Linux | The window keeps the person’s rights. The same program is started a second time as a helper, through `osascript` or `pkexec`, and does only the steps that were refused: copy, move, delete, rename, create, attributes, and listing a folder. The two talk over a socket in a private folder. The program accepts only a helper that runs as root, the helper only the program that started it. It ends on request, with Bifold, or after five minutes without use |
| Windows | Bifold closes and opens again as administrator, after the consent dialog of Windows. The title says “Administrator” until it is closed. It then finishes the refused step, which it finds in a note in the temporary folder; the note’s SHA-256 checksum is part of the command that the person allowed, so a changed note is refused. **Everything done in that window has these rights, also programs that are started from it** |

A person who may not become administrator gains nothing by this. In a company, the rules of the system decide (sudoers and polkit, User Account Control). While the helper runs, a program that already runs with the person’s rights and can control Bifold’s window could use it too; that is why it ends by itself. Steps done by the helper are noted in the history but cannot be undone, and what it deletes does not go to the Trash.

### How a new version arrives

![How a new version is checked and installed](images/review/update.svg)

### What is missing

- **The programs carry no signature of Apple or Microsoft.** macOS and Windows warn when they are first opened. A company can compare the SHA-256 on the release page, sign the files with its own certificate, or build them from the source. A Mac app or installer signed anew still updates itself to the unsigned one from GitHub, so leave the daily search off in that case.
- **No outside party has audited it**, and there was no penetration test.
- FTP, and WebDAV with an `http://` address, are not encrypted by nature.
- Commands that people add themselves run with their rights, and Bifold does not limit them.
- Bifold does not replace a virus scanner. The one of the system sees every file that Bifold writes.

Vulnerabilities can be [reported in private](https://github.com/egd-eduardo/bifold/security).

## 7. Libraries and licences

129 libraries are built in, all under permissive licences (mostly MIT and Apache 2.0). None is GPL or LGPL. GTK (LGPL) belongs to the Linux system and is not delivered with Bifold.

- [`sbom.cdx.json`](../sbom.cdx.json): the complete list, as CycloneDX
- [`THIRD-PARTY-NOTICES.md`](../THIRD-PARTY-NOTICES.md): all licence texts, also inside every download

`scripts/notices.py` stops a release if a licence is not permissive. `scripts/vulnerabilities.py` asks [osv.dev](https://osv.dev) about every library and rclone. On 30 December 2026 it found **no known vulnerability** and no other notice. `chrono`, which is no longer maintained (RUSTSEC-2026-0543), has been replaced by functions of the systems.

## 8. Installing, updating, removing

| | Install | Without questions | Remove |
| --- | --- | --- | --- |
| macOS | Drag from the `.dmg` to Applications | Copy `Bifold.app` | Delete the app |
| Windows | `setup.exe`, for one person | `/SILENT /CURRENTUSER` | Settings › Apps |
| Windows, portable | Unpack the ZIP | Copy the folder | Delete the folder |
| Linux | `.deb`, or `install.sh` for one person | `apt install ./Bifold-….deb` | `apt remove bifold`, or delete the files |

- Removing Bifold leaves the settings folders of section 5. Delete them as well if nothing should stay.
- Settings are one JSON file, which can be prepared and handed out. Import switches off the commands in it and asks before it uses programs from it.
- **There are no central policies** (Group Policy, configuration profiles). The daily search for versions can be prevented by blocking `github.com` for Bifold.
- Behind a proxy, the settings of the system apply.

## 9. Quality

The tests drive the real windows with real files in temporary folders. For 0.7.0.2, on 30 December 2026:

| System | Checks passed | On what |
| --- | --- | --- |
| Engine | 149 of 149 on macOS, 147 of 147 on Linux, 133 of 133 on Windows (some parts exist on one system only) | macOS; Ubuntu 24.04 and Windows, each on Intel/AMD and on ARM |
| macOS | 380 of 380 | Apple silicon, macOS 27 |
| Engine with test servers | 9 of 9 groups (SFTP, FTP, WebDAV, S3 on the same computer) | The same Mac |
| Windows on Intel/AMD | 191 of 191, in the installed program | GitHub’s Windows Server machine |
| Windows on ARM | 191 of 191, run as administrator; 195 of 195 the same day without those rights, with the build before the change of number | Windows 11, virtual machine |
| Linux on ARM | 193 of 193 with X11, 193 of 193 with Wayland, from the installed `.deb` | Debian 13, virtual machine |
| Linux on Intel/AMD | 193 of 193 with X11, from the installed `.deb` | Ubuntu 24.04 at GitHub |

On GitHub’s own Windows machine for ARM, 28 of 194 window checks failed, those with mouse clicks and the clipboard among them; the same file passed in the virtual machine above. The Windows checks on Intel/AMD ran with administrator rights. The checks of windows with test servers were not repeated for this version; all 55 passed on the Mac with 0.7.0.1. The macOS checks in Chinese, Japanese and Hindi passed with 0.7.0 on 27 December 2026 and have not been repeated.

Not tested: an Intel or AMD computer on a desk rather than in a data centre, Windows 10, Fedora, typing the password for administrator rights on macOS and Linux, a full GNOME or KDE desktop, and signing in to OneDrive and Dropbox. Screen readers have not been tried by people who depend on them. The translations have not been reviewed by native speakers. [Known limitations](known-limitations.md) is the complete list.

## 10. Speed and resources

Measured on an Apple M3 Pro with version 0.4.1: a folder of 100,000 files opens in 0.16 s, the app starts in 0.2 to 0.3 s and uses no noticeable processor time when idle. [All figures](performance.md).

## 11. Risks, and what reduces them

| Risk | How serious | What reduces it |
| --- | --- | --- |
| One maintainer may stop | High for long-term use | The source is open under Apache 2.0, building is one command, no server is needed, and files are ordinary files: nothing is locked in |
| A young program (first version in December 2026) may have faults | Medium | Copies are swapped in only when complete, replaced files are kept, undo, and automated tests |
| No signature of Apple or Microsoft | Medium | Own signature for updates, SHA-256, own signing or building by the company |
| Written with much help from AI | Depends on your rules | Tests on every system; the source can be read by anyone |
| Google may refuse the shared access that rclone uses | Low; Google Drive only | A client ID of one’s own; Bifold leads through the steps |
| The key for updates is lost or stolen | Low | It is kept off GitHub. A new version by hand would replace it |

## 12. Short answers for a questionnaire

| Question | Answer |
| --- | --- |
| Does it process personal data? | Only the files that the person handles, on their computer. The maker receives nothing |
| Where are data hosted? | Nowhere. Servers are those that the person chooses |
| Is there a processor under the GDPR? | Not through Bifold. A cloud service that is connected has its own terms |
| How do people sign in? | They don’t. Bifold uses the account of the system |
| Is data encrypted at rest? | Sign-in details are. Files are as the disk is; ZIP and 7z archives can be encrypted with a password (AES-256) |
| Is data encrypted in transit? | SFTP, HTTPS and the cloud services: yes. FTP and `http://`: no |
| Is there a log? | A history of file operations for the person. No central log |
| Is there a backup? | Replaced files are kept for 30 days. This is not a backup |
| Which ports must be open? | None inwards. Outwards 443, and those of the servers that are used |
| Can it be used offline? | Yes |
| Is the source available? | Yes, all of it |
| Is there a paid version? | No |

## 13. For the maintainer: with every version

Update the version and date at the top, the numbers of sections 1, 7 and 9, the places in 3 and 5 if something new is stored or contacted, and the pictures. Then run `scripts/review.py --pdf`, look at every page, and attach the PDF to the release.

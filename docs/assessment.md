# Competitive reassessment, December 2026

Written on 2026-12-26 for the work after 0.4.1. It compares Bifold with its rivals, says which of its features are proven, and sets the order of what comes next. Earlier reasoning is in [strategy](strategy.md).

**In short.** Undo alone no longer sets Bifold apart: two new Rust programs have it. Undo that survives a restart, brings back replaced files and says first what it will do still does, as far as their documents show. Bifold's largest weakness is not a missing feature. It is that Windows and Linux lag behind the Mac, and that nobody has run it on an Intel or AMD computer.

## 1. Competitive feature matrix

Read in December 2026 on product pages, manuals and repositories; none of the rivals was installed. **“–” means not found in the pages read. That is not proof that it is missing.**

| | Systems | Price | Undo | Replaced files come back | Command palette | Servers | Own commands or plugins |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Bifold** | macOS, Windows, Linux | Free, Apache 2.0 | Yes, after a restart too | Yes | Yes | On all three systems | Own commands |
| [rustyfiles](https://github.com/gelenmedya/rustyfiles) | Windows; macOS and Linux in beta | Free, MIT | Undo and redo; lasting not stated | – | Yes | FTP, SFTP, clouds through an add-on | Add-ons |
| [Ferail](https://github.com/jonx/Ferail) | macOS; Windows and Linux are early ports | Free, Apache or MIT | In the running app; its documents say only when nothing was replaced | No | Yes | – | – |
| [Total Commander](https://www.ghisler.com/) 11.58 | Windows | €42 | Only in the rename tool | – | – | FTP | Many plugins |
| [Double Commander](https://github.com/doublecmd/doublecmd) 1.2 | Windows, Linux, macOS | Free, GPL | – | – | – | FTP, SFTP, clouds | Plugins |
| [Directory Opus](https://resource.dopus.com/) 13 | Windows | Paid | Yes, with a list | – | – | – | Scripts |
| [FreeCommander](https://freecommander.com/) 2026 | Windows | 32-bit free, 64-bit paid | – | – | – | 64-bit only | – |
| [ForkLift](https://binarynights.com/) 4.7 | macOS | $19.95 | – | – | – | Many | – |
| [Path Finder](https://cocoatech.io/) 26 | macOS | $29.95 a year or from $32.95 | – | – | – | – | – |
| [Files](https://github.com/files-community/Files) 4 | Windows | Free, MIT | Yes | – | Yes | – | – |
| [OneCommander](https://onecommander.com/) | Windows | Free at home, Pro $30 | – | – | – | – | – |
| [Dolphin](https://apps.kde.org/dolphin/) | Linux | Free, GPL | – | – | – | Many, through KDE | Own actions and plugins |

Also seen: FerrumFS, Guth, Gall, Bosum, ZManager, VeloFiler and RCommander. All are young.

### The two to watch

**rustyfiles** overlaps most with Bifold: two panels, tabs, saved sessions, undo, palette, disk map, duplicates, rules with a preview, 49 languages. It gathered about 22,900 stars in seven weeks and had 1,330 open issues. Its makers report 100,000 files in 101 ms, against 157 ms for Bifold. The machines and methods differ, so this says only that both are fast.

**Ferail** marks misleading file names and finds similar pictures. It draws its own interface, and its own comparison lists accessibility and maturity as gaps. It is small in reach (28 stars) but careful in design.

## 2. Verified feature inventory

“Tested” means that an automated test ran and passed on that system. Windows and Linux ran on ARM in virtual machines, and the Intel/AMD versions only under emulation. The features marked **new** were tested in the same way on all three systems.

| Feature | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Panels, tabs, locks, workspaces, arranged buttons | Tested | Tested | Tested |
| Copy, move, conflicts, rename, Trash | Tested | Tested | Tested |
| Undo, redo, lasting history | Tested | Tested | Tested |
| Archives: ZIP, 7z, TAR; reading others | Tested | Tested | Tested |
| Find, duplicates, compare, synchronise, batch rename, checksums | Tested | Tested | Tested |
| Ten languages | Tested, not reviewed by native speakers | Same | Same |
| SFTP, FTP, WebDAV, S3 | Tested against local servers | Tested against local servers | Tested against local servers |
| Google Drive | Signed in once, with an own client ID | **Never signed in** | **Never signed in** |
| OneDrive, Dropbox | **Never signed in** | **Never signed in** | **Never signed in** |
| Dark mode | Tested | **Missing** | Works |
| Picture of what fills the disk | Tested | List only | List only |
| Preview of pictures and documents | Quick Look and a preview pane, tested | Pictures and text in a preview pane, tested | Pictures and text in a preview pane, tested |
| Dragging to other programs | By hand | **Missing** | Not tested |
| Drives: mount and eject | By hand | By the system | **Missing** |
| Own programs by file type | Tested | **Missing** | **Missing** |
| Keys changed in a window | Tested | Settings file only | Settings file only |
| Own commands (**new**) | Tested | Tested | Tested |
| Command palette (**new**) | Tested | Tested | Tested |
| Misleading names, content check (**new**) | Tested | Tested | Tested |
| Continue an interrupted copy (**new**) | Tested | Tested | Tested |

Results for 0.6.0 on 26 December 2026: Windows 166 checks on ARM and 166 for x64 under emulation, Linux 146 on X11 and 146 on Wayland, and 140 for Intel/AMD under emulation without the server checks, all passed. macOS 291 of 294: the other three, about Quick Look, need Bifold in front of all other programs, which was not possible that day. They passed with 0.5.1, and the code of the Mac app has not changed since. The interruption is staged by the tests; nobody has pulled the plug in the middle of a copy.

Results for 0.7.0 on 27 December 2026: Windows 173 checks on ARM and 173 for x64 under emulation, Linux 153 on X11, 153 on Wayland and 147 for Intel/AMD under emulation, all passed. macOS all 312 checks and 55 with test servers. The checks were repeated in Chinese, Japanese and Hindi; on Windows and Linux, 14 that look for English words fail there. Whole updates between test versions were made on macOS, Windows and Linux, on ARM.

Results for 0.7.0.1 on 28 December 2026: Windows 170 checks on ARM and 170 for x64 under emulation, Linux 177 on X11, 177 on Wayland and 177 for Intel/AMD under emulation, all passed. macOS 323 of 326: the other three, about Quick Look, need Bifold in front of all other programs, which was not possible that day. All 55 checks with test servers on the Mac passed.

Results for 0.7.0.2 on 30 December 2026: macOS all 380. Windows 191 of 191 on Intel/AMD (GitHub) and 191 of 191, run as administrator; 195 of 195 the same day without those rights, with the build before the change of number on ARM (virtual machine). Linux 193 on X11 and 193 on Wayland on ARM, 193 on Intel/AMD (GitHub). GitHub’s Windows machine for ARM failed 28 of 194, although the same file passed in the virtual machine.

**Planned, not built:** saved rules, directory tree, indexed search, similar pictures, editing and searching on servers.

**Documents that claimed too much or too little.** The performance page still showed figures of 0.1.0. The history was called “History” on two systems and “Operation History” on the third. Both are corrected.

## 3. Platform parity

| | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Maturity | Daily use possible | Usable, with clear gaps | Usable, with clear gaps |
| Real hardware | One Apple silicon Mac | **None** | **None** |
| Never tried | Intel Macs, macOS 13 to 26 | Intel/AMD computer, Windows 10 | Intel/AMD computer, Ubuntu, Fedora, full GNOME or KDE |
| Signed | No | No | Not customary |

The order for closing the gap:

1. Run all tests on one real Intel/AMD computer with Windows and one with Linux. Until then neither is called finished.
2. Sign in to Google Drive, OneDrive and Dropbox once on each system, and copy, rename and delete there.
3. Windows: dark mode, then dragging out.
4. Linux: mounting drives; dragging tested with other programs.
5. Both: names and states for screen readers, as on the Mac.
6. Both: keys changed in a window.

## 4. Strengths and weaknesses

**Better placed than most**

- What it does can be taken back, tomorrow too, including replaced files
- Copies are written under a temporary name and swapped in when complete
- Truly native on three systems, with one small engine and a download of about 4 MB for the Mac
- No account, telemetry or paid edition

**On a par:** panels, tabs, archives, batch rename, synchronising, duplicates, speed; now also a palette and own commands.

**Weak**

- Windows has no dark mode or dragging out
- Not tested on ordinary computers, and no automatic tests on GitHub
- Not signed, so the first start shows a warning
- No tree, indexed search, or plugins; PDF and documents are previewed on the Mac only
- Unknown: it has no stars or issues yet, so no feedback from others
- Almost nothing done for screen readers on Windows and Linux

## 5 and 6. Opportunities, effort and risk

Effort for one maintainer with AI help: S is days, M one to two weeks, L more.

| | Opportunity | Why | Effort | Technical risk | State |
| --- | --- | --- | --- | --- | --- |
| 1 | Continue an interrupted copy or move | Completes the promise that nothing is lost | M | Medium: must not trust half-written files | **Built** |
| 2 | Misleading names and real file types | Protects before a click; fits “files matter” | S | Low; false alarms | **Built** |
| 3 | Command palette | About 70 commands, hard to find | S | Low | **Built** |
| 4 | Own commands | Lets people extend Bifold without a plugin system | M | Medium: runs programs | **Built** |
| 5 | Test on real Intel/AMD computers, automatic tests | Everything else rests on it | S | Low; needs the owner | Next |
| 6 | Servers on Windows | The largest gap | M | Medium: storing the key | **Built** in 0.6 |
| 7 | Dark mode and dragging out on Windows | Missed on the first day | M | Medium: old controls | Next |
| 8 | Accessibility on Windows and Linux | Some people cannot use it without | M | Medium | Next |
| 9 | Saved rules with a preview, undoable | rustyfiles has rules; lasting undo makes ours safer | L | High: acts on many files | After |
| 10 | Similar pictures | Useful for photographers; Ferail has it | M | Low | Later |

Left out on purpose: an AI assistant, plugins of Total Commander, previews made by ourselves where the system has them.

## 7. Roadmap

| Version | Content |
| --- | --- |
| **0.5** (done) | Opportunities 1 to 4 and the preview pane, on all three systems |
| **0.6** (done) | Windows servers |
| **0.7** (done) | Updates from within Bifold, Chinese, Hindi and Japanese |
| **Next** | Real Intel/AMD tests, automatic tests, Windows dark mode and dragging out, Linux drives, accessibility |
| After that | Saved rules |
| Later | Similar pictures, tree, indexed search, signing |

## 8. Acceptance criteria

| | It is done when |
| --- | --- |
| Continue | A copy stopped in the middle is completed; files that arrived are not copied again; a file half-written is never taken as complete; open questions are asked again |
| Misleading names | All test names are marked, and no ordinary name of the test set; opening a marked file asks first |
| Palette | Every command that can be used now is found by letters of its name; Return runs it; the panel has the keyboard again |
| Own commands | A program that fails or hangs never blocks Bifold; file names never reach a shell as text; nothing runs without being asked for |
| 0.5 as a whole | All tests pass on macOS, Windows ARM and Linux ARM, and emulated on Intel/AMD |
| Real computers | All tests pass on one Intel/AMD computer for each system |
| Windows servers | The server tests of Linux pass on Windows, and the key is stored by the system |
| Accessibility | A panel, a copy and a question can be used with Narrator and Orca alone |
| Rules | Every rule shows its list first, and undo restores the folders exactly |
| Speed | 100,000 files open in under 200 ms, both panels are filled within 0.3 s, and memory stays under 80 MB on the reference Mac |

## Not measured

A drive that stops answering, archives other than ZIP, and the speed of remote servers. Folders are read outside the interface thread on all three systems, so a slow drive should not freeze the window; that has not been proven with a drive that really hangs.

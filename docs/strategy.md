# Product strategy

> The market has moved since. The [assessment of 26 December 2026](assessment.md) has newer facts about rivals and the current order of work.

Written 2026-12-25 for the work after 0.3. It says what Bifold is for, what it will do better than others, and what it will not do.

## 1. Bifold today

**Strong.** One small Rust engine under three native apps (AppKit, Win32, GTK 4). Copies are written under a temporary name and swapped in when complete; a move deletes the original only after the copy is on disk. Archives, synchronising, batch rename, duplicates, checksums, servers. No telemetry, no account. Seven languages.

**Weak.**

| Weakness | Consequence |
| --- | --- |
| No undo, and the history is gone after closing | The safety of the engine is invisible: people see the same buttons as elsewhere |
| A replaced file is lost | The one common mistake nobody can take back |
| Windows and Linux lack things the Mac has | “Cross-platform” is only partly true |
| Not signed by Apple or Microsoft | A warning is the first thing a new person sees |
| No tree, no custom commands | Power users of other programs miss them |
| Little tested on other people's computers | Unknown faults |

**Technical debt.** `chrono` is unmaintained. The Windows and Linux apps repeat each other in places. There is no continuous integration.

## 2. The market

Read in December 2026: product pages, manuals, public issue trackers and forums. “–” means that the pages read do not mention it, which is not proof that it is missing. Prices without a figure were not readable.

| | Systems | Price | Undo | Brings back replaced files | History after closing | Servers |
| --- | --- | --- | --- | --- | --- | --- |
| **Bifold** | macOS, Windows, Linux | Free, open source | **Yes, also after a restart** | **Yes** | **Yes** | SFTP, FTP, WebDAV, S3, cloud storage |
| [Total Commander](https://www.ghisler.com/) 11.58 | Windows | €42 | Only in the rename tool ([forum](https://ghisler.ch/board/viewtopic.php?p=281192)) | – | Log file | FTP |
| [Double Commander](https://github.com/doublecmd/doublecmd) | Windows, Linux, macOS | Free, open source | – | – | Log file | FTP, SFTP |
| [Directory Opus](https://www.gpsoft.com.au/help/opus12/Documents/Logs.htm) | Windows | Paid | Yes, for the current session | Manual does not say | Log of 1,000 operations, not for undoing | |
| [FreeCommander](https://freecommander.com/en/64bit/) | Windows | 32-bit free, 64-bit from €10 | – | – | – | 64-bit only |
| [Files](https://github.com/files-community/Files) | Windows | Free, open source | Yes | – | – | Requested since 2020 |
| [File Pilot](https://filepilot.tech/) 0.8.5 | Windows | Beta, will be paid | – | – | – | – |
| [ForkLift](https://binarynights.com/manual) 4.7 | macOS | Paid, updates for 1 or 2 years | – | – | – | Many |
| [Path Finder](https://cocoatech.io/pricing/) | macOS 13+ | $29.95 a year or from $32.95 | – | – | – | |
| [Marta](https://marta.sh/) | macOS | – | – | – | – | – |
| [Nimble Commander](https://github.com/mikekazakov/nimble-commander) | macOS | Free, open source | – | – | – | – |
| [muCommander](https://github.com/mucommander/mucommander) | All, needs Java | Free, open source | – | – | – | Several |

Nimble Commander says that it is no longer actively maintained. Q-Dir was looked for, but nothing reliable enough to put in the table was found.

**The systems themselves.** Explorer has undo, but [it does not bring back an overwritten file](https://learn.microsoft.com/en-us/answers/a/6833026) and forgets everything when it closes. One person reports that [undoing a move put old files over newer ones without asking](https://techcommunity.microsoft.com/discussions/windows11/risk-when-pressing-ctrlz-in-file-explorer/4160310). Finder replaces files [without keeping the old one](https://www.cleverfiles.com/how/recover-replaced-file.html); without a backup it is usually gone.

### What this shows

1. **Standard everywhere:** two panels, tabs, archives, batch rename, comparing folders, a viewer. Having them is not a reason to switch.
2. **Done poorly:** undo. It is missing, ends with the session, or acts without saying what it will do.
3. **Asked for again and again:** undo in Total Commander, in threads over many years; in Files, a [tree](https://github.com/files-community/Files/issues/1928) (93 votes), [compact rows](https://github.com/files-community/Files/issues/1940) (67), [indexed search](https://github.com/files-community/Files/issues/5845) (66), [speed](https://github.com/files-community/Files/issues/4180) (48), [SFTP](https://github.com/files-community/Files/issues/2407) (43).
4. **Open:** a native, free program on all three systems that treats files as if they mattered.
5. **Expensive for little:** an AI assistant, a plugin system, a visual workflow builder, own previews of PDF and Office files where the system has them.

**A point against our own idea.** The requests for undo in the tracker of Files have no votes at all. People do not ask for insurance; they miss it once, badly. So undo must be useful every day (⌘Z after a wrong rename), be seen without looking for it, and cost nothing in speed.

## 3. Position

> **Bifold: the file manager that can take it back.**
> Two panels, three systems, and every copy, move, rename and replacement can be undone, even tomorrow.

This can be defended because it needs an engine that owns each step of an operation. A program that hands copying to the system cannot add it easily.

**For whom**

- People who move large amounts of files that matter: photographers, video and sound editors, researchers, administrators. A replaced file costs them hours.
- People who used Total Commander on Windows and now also have a Mac or Linux.

**Not for:** those content with Finder or Explorer, and those who want hundreds of plugins.

## 4. What sets it apart

| | Value | Different | Often used | Feasible | Effort | Upkeep | Decision |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Undo that lasts, including replaced files** | 5 | 5 | 4 | 5 | Medium | Low | **Signature, now** |
| **Says beforehand what will happen, and afterwards what did** | 4 | 4 | 5 | 5 | Low | Low | **With it** |
| Same on three systems | 4 | 4 | 5 | 4 | High | Medium | Priority 1 |
| Workspaces: both panels, tabs and folders under a name | 4 | 2 | 4 | 5 | Low | Low | Priority 2 |
| Saved searches and rules that show a preview before running | 4 | 3 | 3 | 4 | Medium | Medium | Priority 2 |
| Search in an index of the system (Spotlight, Everything) | 4 | 2 | 4 | 3 | Medium | Medium | Priority 2 |
| Search in plain language, AI suggestions | 2 | 2 | 2 | 2 | High | High | No |

## 5. Roadmap

**Priority 1, essential**

1. Undo and a lasting history in all three apps (built)
2. Windows: servers, dark mode, dragging out
3. Automatic builds and tests on GitHub for all three systems
4. Replace `chrono`

**Priority 2, different**

5. Workspaces (built)
6. Saved rules: “move PDFs older than a month to Archive”, always with a preview, always undoable
7. Continue an interrupted copy from the history
8. Tree, indexed search, custom commands

**Priority 3, later**

9. Signing by Apple and Microsoft (costs money, needs the owner)
10. Table view of CSV, formatted JSON
11. A website; a new icon is not needed

## 6. Risks

| Risk | Answer |
| --- | --- |
| Undo itself destroys something | It never overwrites and never deletes for good. What it takes away goes to the Trash. What changed since is left alone and named |
| Kept files fill the disk | At most 5 GB and 30 days, shown in the history, can be emptied there |
| Copying becomes slower | Keeping a file is a clone or a link, not a copy. Measured, see [performance](performance.md) |
| The program stops in the middle | Each step is written down before it matters, so the history also shows and undoes interrupted work |
| People expect too much | The history says for each operation whether it can be undone. Permanent deletion, servers and changes to archives cannot |
| One maintainer | Few features, one engine, tests that run in a minute |

## 7. How we know that it works

- Every kind of operation is undone in the tests and the folders compared with how they were.
- Copying many small files loses less than 10 % of its speed, and replacing one costs less than 0.2 ms more.
- After release: do people mention undo when they say why they use Bifold? There is no telemetry, so issues and reviews are the only source.

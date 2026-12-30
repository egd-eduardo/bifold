# Changelog

## 0.7.0.2 – not published yet

- **Search results in a panel**: List All in Panel in the search window shows all files that were found in the active panel. Select, copy, move, rename and delete them there together, whichever folders they are in
- **Administrator rights when the system refuses something**: Bifold offers to go on as administrator, and does nothing before you agree. On a Mac and on Linux, a helper does only the refused steps, after the system’s own password dialog, and ends after five minutes without use. On Windows, Bifold opens again as administrator with the same tabs. Also in the Tools menu
- **Safer**: the date library chrono, which is no longer maintained, is gone together with everything it needed; the systems’ own functions do its work. The helper with administrator rights works on open files, so that a link put in the way leads nowhere, and never leaves a program that runs with the rights of its owner
- Windows: copying and pasting wait when another program holds the clipboard for a moment, and say so if it does not let go. Before, nothing happened
- Windows: after the restart as administrator, Bifold finishes the refused step by itself
- F6 also renames: it shows a single item with its name, and only a new name renames it where it is
- Choosing the drive that the other panel is on opens the same folder; choosing it again opens the drive itself
- Two files with the same name from different folders no longer replace each other when “Replace” is set for existing files; Bifold asks

## 0.7.0.1 – 2026-12-28

- **Fonts and colours** (View › Fonts and Colours…): the font, its size and the colours of the lists, the preview pane and the viewer. Five ready-made schemes, among them dark blue and orange, or your own colours. Bifold warns when text would be hard to read
- **Windows and Linux: choose where the settings are kept** (Settings › Settings File…): in your user folder, beside the program, or in any other folder. On a USB stick they travel with the program, also when the drive letter changes. Settings can now be exported and imported there too, as on the Mac
- Windows and Linux: one damaged entry in the settings file no longer resets all the others
- **Version numbers have four parts** from now on. 0.7.0 does not understand them, so install this version by hand once; later ones update themselves again
- **Help on F1**: how to do everything, step by step, in ten languages and with a search field. Every topic lists its commands with your own keys. All keys are now on ⌘/ on a Mac and on Shift+F1 on Windows and Linux
- Fixed: the word “newer” was in English in every language when a file already exists
- An architecture review document for companies that want to assess Bifold

## 0.7.0 – 2026-12-27

- **Updates from within Bifold** (Check for Updates… in the Bifold menu on a Mac, in Help on Windows and Linux): Bifold downloads the new version, checks the author’s signature, installs it and opens again with your tabs. On Linux, a version installed as a `.deb` is handed to your system, which installs it
- Bifold asks once whether it may look for new versions daily. It changes nothing without asking, and the answer can be changed in Settings
- From 0.6.0 or older, install this version by hand once
- **Simplified Chinese, Japanese and Hindi**, which makes ten languages. They were translated with AI and not yet read by native speakers
- Fixed: connecting to servers could wait for ever if another program started at the same moment
- Fixed: the menu entry Add-ons… and some names of file types were in English in every language

## 0.6.0 – 2026-12-26

- **Windows: servers and cloud storage** (Go › Connect to Server…, Ctrl+Shift+K, the toolbar, or the ▾ menu above a panel): SFTP, FTP, WebDAV and Nextcloud, S3 storage, Google Drive, OneDrive and Dropbox, as on the Mac and Linux. Sign-in details are stored encrypted, with the key in the Credential Manager of Windows. rclone is downloaded once, when you first connect
- Windows: files whose names Windows cannot have, such as `why?.txt`, can be copied from a server. They get a stand-in character, as in WSL, and their real name when they go back
- Windows and Linux: Connect to Server has a button on the toolbar and a line in the ▾ menu of places. Both add the button to a toolbar that you arranged; it can be removed again
- Linux: comparing two files on a server says that they must be copied first

## 0.5.1 – 2026-12-26

- Mac and Linux: Google Drive is easier to connect with a client ID of your own. The connection window lists the six steps, opens Google’s pages, gives the addresses that Google asks for, and reads the file that Google gives you. It also explains why Google may refuse a sign-in without one (“rate limit exceeded”)

## 0.5.0 – 2026-12-26

- **Your own commands** (Tools › Add-ons): a button, key or menu line that runs a program on the selected files. Bifold shows what will run, and a program that fails or hangs cannot stop Bifold. Names of files are passed as arguments, never as part of a script
- **Command palette** (⇧⌘P, Ctrl+Shift+P): type a few letters to run any command, workspace, favourite or command of your own
- **Continue** a copy or move that was interrupted, from Operation History or when Bifold opens again. What arrived already is not copied again
- **Misleading names** are red, with their hidden characters visible, and opening such a file asks first. Check Names and Types also finds files whose content is not what the name says
- **Preview pane** beside the panels (⌥⌘P on a Mac, F11 on Windows and Linux, or its toolbar button) shows the file you click. It is off until you switch it on, and reads nothing while it is off. Text and pictures on all systems; on a Mac also PDF, documents, sound and film. Nothing is downloaded for it, and films do not start by themselves
- Mac: an open Quick Look preview follows into the other panel; it kept showing the old file
- Windows and Linux: the cursor no longer jumps back when you move it while a folder is being read again
- Linux: the viewer no longer hangs on a text with one extremely long line
- Windows and Linux: the list of what was done is called Operation History, as on the Mac

## 0.4.1 – 2026-12-26

- Mac: the buttons between the panels work with the mouse. The divider behind them took the clicks, so Select All and the others did nothing
- Mac: “Open in Other Panel” opens the current folder when the cursor is on a file, as on Windows and Linux; it did nothing before

## 0.4.0 – 2026-12-25

- **Undo and redo** (⌘Z, Ctrl+Z) for copying, moving, renaming, the Trash, new folders and files, extracting, creating archives, splitting and synchronising. It still works after a restart, and it brings back files that were replaced
- Before undoing, Bifold says what will happen. It never overwrites and never deletes for good; what changed since stays as it is and is named
- The history stays when Bifold closes, shows operations that were interrupted, and can be cleared. Replaced files are kept for 30 days, 5 GB at most; this can be switched off in Settings
- **Workspaces** (⌥⌘O, Ctrl+Shift+O): save both panels with all their tabs and locks under a name, and open them again with one choice. The tabs open before can be brought back. A workspace changes only when you save it. The button can be added to the toolbar
- French, German, Lithuanian, Portuguese, Spanish and Ukrainian on macOS, Windows and Linux. Bifold follows the language of the computer; choose another one in Settings
- Mac: dates, sizes and numbers follow the language too
- Linux: Return answers a question that has a checkbox; it used to tick the box, such as “Do this for all that follow”

## 0.3.0 – 2026-12-24

- First version for Linux, on Intel/AMD and ARM: panels, lockable tabs, buttons you arrange, archives, viewer, search, comparing, batch rename, servers and cloud storage. As a `.deb`, and as an archive that installs without an administrator
- No changes to the macOS and Windows apps apart from the version number
- Building on a Mac works when another Swift, such as one from Swiftly, comes first in the terminal, and no longer prints warnings

## 0.2.1 – 2026-12-24

Security fixes, found in a review of the whole program. Please update, above all on Windows.

- Windows: opening a terminal in a folder whose name contains a `;` could run a command hidden in that name
- Windows: Notepad, Explorer and the terminal are started from the system folder only, never from the folder being shown; the same goes for the libraries that Bifold loads
- A list of checksums can no longer make Bifold open files outside its own folder. On Windows, a network address in such a list could have revealed your sign-in to a stranger
- The protection against archives that expand enormously also covers split archives and hard links
- A small 7z file can no longer claim more than 2 GB of memory
- Mac: apps from a downloaded archive, and files from servers, carry the system's “downloaded” mark, so macOS checks them before they first open
- Mac: Bifold asks before it sends a password to a WebDAV address without encryption

## 0.2.0 – 2026-12-24

- A toolbar of small multi-colour icons across the top of the window; right-click it to add or remove buttons
- A strip of buttons between the panels: select, invert, copy, move and more; change it like the toolbar, or hide it
- Tabs can be locked: a locked tab keeps its folder and cannot be closed by accident
- Every button says what it does when the pointer rests on it
- Connect to Server: SFTP, FTP, WebDAV and Nextcloud, S3 storage, Google Drive, OneDrive and Dropbox. Sign-in details are stored encrypted, with the key in the macOS keychain. An SFTP server's key is shown before the first connection and checked every time
- Show What Takes Up Space: a folder or disk as a picture, with the largest items first
- Cloud folders already on the Mac are in the Places menu
- A new app icon
- First version for Windows 10 and 11 on x64 and ARM64, with an installer and a portable ZIP. It has no servers, dark mode or dragging out yet
- Buttons can be dragged within a bar or to the other bar, once Lock Buttons is unticked; locked, they cannot be moved or removed by accident
- Explanations of buttons appear after a quarter of a second
- About names the author
- A copy or move that will not fit says so before it starts
- Files with empty parts, such as virtual machine disks, stay as small as they were when copied to another APFS drive

## 0.1.1 – 2026-12-24

- ⌘A, ⌘W and ⌘F work in text fields, the viewer and other windows

## 0.1.0 – 2026-12-24

First test release, for macOS on Apple silicon.

- Two panels with tabs, keyboard control, filter, favourites and configurable columns
- Copy, move, rename, delete with pause, cancel, retry and conflict handling
- ZIP, 7z and TAR archives as folders; RAR, CAB, ISO, CPIO and XAR for reading
- Viewer, search, compare and synchronise, batch rename, checksums, duplicates, split and join
- Settings with export and import, own shortcuts, own viewers and editors

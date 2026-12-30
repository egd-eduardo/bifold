# Known limitations

## Platforms

- The macOS build is for Apple silicon and is not notarised. It has been run on macOS 27 only; macOS 13 is the oldest version it is built for.
- The languages are Chinese (simplified), English, French, German, Hindi, Japanese, Lithuanian, Portuguese, Spanish and Ukrainian. If your computer is set to traditional Chinese, Bifold uses your next language. On Linux, Chinese, Japanese and Hindi need a font for their script, which a system in that language has; Hindi was not seen with one there. Portuguese follows the use in Portugal. The translations were made with AI and no native speaker has reviewed them yet; corrections are welcome.
- A change of language applies the next time Bifold opens. Names of keys such as Ctrl and Del stay English, and so do messages that come from rclone. Parts drawn by the system appear in its own language if it does not offer yours; macOS has no Lithuanian.
- On a Mac, the settings are always in your Library folder, since an app in Applications has no good folder beside it. Export… and Import… in Settings carry them to another Mac.

## Windows

The Windows app was tested on Windows 11 on ARM, in a virtual machine at 125 % scaling. The x64 version was tested there too, through Windows' own translation. **Neither has run on a PC with an Intel or AMD processor, nor on Windows 10.**

- Not there yet: dark mode, dragging files out to other programs, the picture of what takes up space (there is a list), own programs by file type.
- Keys are changed in the settings file.
- Your own fonts and colours apply to the lists, the preview pane and the viewer. Menus, bars and dialogs keep those of Windows.
- When you keep the settings somewhere else, connections to servers and the history for undoing stay where they were.
- The preview pane shows text and pictures. Other files, such as PDF and film, appear only if Windows itself has a preview picture for them. SVG is shown as text.
- The program and installer are not signed.
- Connecting to an SFTP server needs the OpenSSH client of Windows, which is normally there. Bifold says so if it is missing.
- The key to your connections stays in the Credential Manager of the computer, also with the portable version. On another computer, connect again.
- Names that Windows cannot have, such as `why?.txt` on a server, get a stand-in character, as in WSL. Bifold’s list of the server shows the real name; other programs show a placeholder for that character.
- Drives without a Recycle Bin, such as USB sticks and network drives, need Shift+Delete.
- An archive marked read-only cannot be changed.
- RAR, CAB, ISO and the like need the `tar.exe` that comes with Windows.

## Linux

The Linux app was tested on Debian 13 in a virtual machine on ARM, with X11 and with Wayland. The Intel/AMD version was tested there too, through an emulator, without its server connections. **It has not run on a PC with an Intel or AMD processor, nor on Ubuntu, Fedora or a full GNOME or KDE desktop.**

- It needs GTK 4.12. Ubuntu 22.04 and Debian 12 are too old.
- Not there yet: mounting and ejecting drives, the picture of what takes up space (there is a list), own programs by file type.
- Keys are changed in the settings file.
- Your own fonts and colours apply to the lists, the preview pane and the viewer. When you keep the settings somewhere else, connections to servers and the history for undoing stay where they were.
- The preview pane shows text and pictures, but no HEIC, PDF, documents or film.
- Dragging files to and from other programs has not been tested; between the panels it has.
- Servers need a password store such as GNOME Keyring, KWallet or KeePassXC. Tested with GNOME Keyring only.
- RAR, CAB, ISO and the like need `bsdtar` (package `libarchive-tools`).
- There is no package in the software stores.
- A version installed as a `.deb` cannot replace itself. Bifold downloads and checks the new one; your system’s software manager or `apt` installs it.

## Updates

- 0.7.0 and older cannot update themselves to 0.7.0.1 or later: install a newer version by hand once. Versions have had four parts since then, which 0.7.0 does not understand; it says that the information does not carry Bifold’s signature.
- A copy that you compiled yourself, or one in a folder that you may not write to, only tells you about new versions.
- On a Mac, each version has a new ad-hoc signature, so macOS may ask again for access to folders and to the keychain after an update.
- Tested with real updates between test versions, on macOS and in virtual machines with Windows 11 and Debian 13, all on ARM. An update of a Mac app that still has the mark of a web download has not been tested, nor have the Intel/AMD versions.
- The download needs `curl`, which macOS and Windows include. Ubuntu may not have it.

## Files

- Drag and drop has no automated tests.
- Names that are not valid UTF-8 are shown with replacement characters.
- Undo does not cover permanent deletion, servers, changes inside an archive, or attributes.
- A replaced file comes back only if it was kept: for 30 days, up to 5 GB in all, and not on network drives. On other drives, kept files are in a hidden folder `.bifold-kept`.
- Undoing a copy moves the copies to the Trash. On a drive without a Trash they stay, and Bifold says so.
- After an edit that keeps both size and time of a file, Bifold cannot see that the file changed.
- Undo was tested on macOS, on Windows 11 for ARM and on Debian 13 for ARM (X11 and Wayland). The Intel/AMD versions for Windows and Linux passed the same tests under emulation, not yet on a real Intel/AMD computer.
- Workspaces were tested on the same systems as undo. A workspace remembers folders, tabs, locks and the divider, not selections or filters. A folder that is gone opens the nearest one left.
- No directory tree yet.
- Continuing works for copies and moves on this computer, not for servers or archives. A single file that was cut off is copied again from its start.
- Check Names and Types knows common kinds of files only. “Not recognised” is not a warning, and a file without a mark is not proven safe. It does not replace a virus scanner.

## Search results in a panel

- The list is as old as the search: files that are created later are not in it. Files that are gone disappear when the panel is read again.
- Lists end with Bifold. The next time, the tab shows the folder that was searched.
- Hits inside archives stay in the search window.

## Administrator rights

- What was done with them on a Mac or on Linux cannot be undone from Bifold, and deleting is permanent.
- Files that only an administrator may read cannot be viewed, edited, previewed, packed or searched on a Mac or on Linux. Copy them first, which works.
- On Windows, Bifold finishes a refused copy, move, deletion, new folder or new name by itself after the restart. Extracting and changes inside archives have to be started again.
- On a Mac, some places stay closed even to an administrator, because macOS protects them. Bifold does not offer it there.
- On Linux this needs `pkexec` (polkit) and a desktop that shows its password dialog.
- On Windows, everything in Bifold and every program started from it has these rights until you close it. Files cannot be dragged into it from other programs, and network drives may be missing. If you sign in there with another person’s account, that account’s settings apply.

## Own commands

- Bifold cannot undo what another program does, and does not limit it: it runs with your rights.
- They work on files on this computer, not on servers or inside archives.
- On Windows and Linux, keys are typed as text, such as `ctrl+shift+1`.
- On Windows and Linux they were tested in virtual machines only, like the rest.

## Servers and cloud storage

- **Signing in to OneDrive and Dropbox has not been tested.** Signing in to Google Drive worked once, on a Mac, with a client ID of its own (26 December 2026); copying, renaming and deleting there have not been tested, nor has signing in on Windows or Linux. On Windows, only that the sign-in starts and can be cancelled was tested. SFTP, FTP, WebDAV and S3 were tested with servers on the same computer, not with commercial services.
- Without a client ID of your own, Google Drive goes through one shared by all rclone users. Google limits new sign-ins through it, so it may refuse yours with “rate limit exceeded”, and has announced that it will stop working. Bifold lists the steps for getting your own and reads the file that Google gives you; they worked on 26 December 2026, but they are long. Two steps were corrected after that, and the corrected list has not been followed from beginning to end: Bifold’s own address was accepted as the privacy policy, but has not been tried as the home page.
- Files on a server cannot be edited, searched, compared or packed in place. Copy them to your computer first.
- Deleting on a server is permanent.
- Links on SFTP servers are never copied, moved or deleted; they are reported instead.
- An interrupted transfer starts again from the beginning.
- SMB shares are opened through the system, not here.

## Space

- Copies that share their data on APFS are counted in full, so the total can exceed what is really used.
- Folders that macOS protects are counted only after you allow Bifold to read them.

## Archives

- RAR, CAB, ISO, CPIO and XAR are read-only and without passwords. RAR was tested only with a small file made for the test.
- An archive inside an archive has to be extracted first.
- Files cannot be dragged out of an archive; use F5.
- Search looks at names inside archives, not at content.
- New 7z archives compress each file on its own, so many small files end up larger than with other tools.
- TAR has no checksums. Damage in an uncompressed TAR cannot be detected.
- Changing an archive rewrites it and needs free space for a second copy.

## Scale

Folders of 100,000 files are measured; larger ones are not.

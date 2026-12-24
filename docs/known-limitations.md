# Known limitations

## Platforms

- There is no Windows app or installer. The engine compiles for Windows but has never run there.
- The macOS build is for Apple silicon and is not notarised. It has been run on macOS 27 only; macOS 13 is the oldest version it is built for.
- English only.

## Files

- Drag and drop, Quick Look and the toolbar have no automated tests.
- Names that are not valid UTF-8 are shown with replacement characters.
- No undo. The Trash is the way back.
- No directory tree, FTP, SFTP or custom commands in the toolbar yet.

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

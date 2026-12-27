# Roadmap

## Done in 0.1

- [x] File engine with safe copy, move and delete, conflicts, pause and cancel
- [x] ZIP, 7z and TAR reading, creating and editing; RAR and others reading
- [x] Search, compare and synchronise, batch rename, checksums, duplicates, split and join
- [x] macOS app: panels, tabs, viewer, settings, shortcuts, history
- [x] Tests for the engine and the interface, notices, SBOM, disk image

## Done in 0.2 and 0.3

- [x] Servers and cloud storage, lockable tabs, toolbar, centre buttons, space view
- [x] Windows front end over the same engine, with installers for x64 and ARM64
- [x] Run the engine tests on Windows
- [x] Linux app for x64 and ARM64

The reasons for this order are in [strategy](strategy.md).

## Done in 0.5

- [x] Own commands, command palette, misleading names, continuing an interrupted copy (built)
- [x] A preview pane beside the panels
- [x] Run their tests on Windows and Linux (virtual machines)

What follows, with effort, risk and criteria, is in the [assessment](assessment.md).

## Next

- [x] Undo and a history that last, also for replaced files
- [x] Test undo and workspaces on real Windows and Linux (ARM; Intel/AMD emulated)
- [ ] Automatic builds and tests on GitHub
- [x] French, German, Lithuanian, Portuguese, Spanish and Ukrainian; then Chinese, Hindi and Japanese
- [x] Updates from within Bifold
- [ ] Test on a real Intel/AMD computer with Windows, and one with Linux
- [x] Windows: servers and cloud storage
- [ ] Windows: dark mode, dragging out
- [ ] Linux: mounting drives, Flatpak
- [ ] Windows and Linux: screen readers, keys changed in a window
- [ ] Replace the date library `chrono`, which is no longer maintained

## After that

- [x] Workspaces: both panels with their tabs under a name
- [ ] Saved rules, always with a preview and always undoable
- [x] Continue an interrupted copy from the history

## Later

- [ ] Developer ID signature and notarisation
- [ ] Directory tree, similar pictures
- [ ] Editing and searching on servers
- [ ] Drag files out of archives, archives inside archives
- [ ] Review of the translations by native speakers, more languages

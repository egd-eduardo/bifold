import AppKit
import Quartz

@MainActor
public final class MainWindow: NSObject, NSWindowDelegate, NSSplitViewDelegate, NSMenuItemValidation {
    public let window: NSWindow
    private(set) var left: Panel!
    private(set) var right: Panel!
    private(set) var active: Panel!
    var other: Panel { active === left ? right : left }
    /// Kept in memory only, never written to disk.
    var passwords: [String: String] = [:]
    private let split = PanelSplit()
    /// The panels, and the preview beside them.
    private let outer = NSSplitView()
    private(set) lazy var preview = PreviewPane { [weak self] in _ = self?.run(.togglePreview) }
    private(set) lazy var centre = ButtonBar(upright: true, { [weak self] in _ = self?.run($0) }, addon: { [weak self] in self?.run($0) })
    private let bottom = stack([], .vertical, spacing: 0)
    private(set) lazy var toolbar = ButtonBar({ [weak self] in _ = self?.run($0) }, addon: { [weak self] in self?.run($0) })
    private var splitReady = false
    private var adminTimer: Timer?

    public override init() {
        window = NSWindow(contentRect: .init(x: 0, y: 0, width: 1240, height: 760), styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        super.init()
        window.title = "Bifold"
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.tabbingMode = .disallowed
        window.minSize = .init(width: 720, height: 400)
        window.center()
        window.setFrameAutosaveName("BifoldMain")

        func start(_ s: PanelState, _ fixed: String) -> PanelState { fixed.isEmpty ? s : PanelState(tabs: [Location((fixed as NSString).expandingTildeInPath)]) }
        left = Panel(start(settings.left, settings.startLeft), main: self)
        right = Panel(start(settings.right, settings.startRight), main: self)
        active = left
        split.isVertical = true
        split.dividerStyle = .thin
        split.arrangesAllSubviews = false
        split.delegate = self
        split.addArrangedSubview(left.view)
        split.addArrangedSubview(right.view)
        split.addSubview(centre)
        split.bar = centre
        let line = NSBox()
        line.boxType = .separator
        outer.isVertical = true
        outer.dividerStyle = .thin
        outer.addArrangedSubview(split)
        outer.addArrangedSubview(preview)
        outer.setHoldingPriority(.init(249), forSubviewAt: 0)
        outer.setHoldingPriority(.init(260), forSubviewAt: 1)
        split.widthAnchor.constraint(greaterThanOrEqualToConstant: 2 * 260 + 36).isActive = true
        preview.isHidden = true
        let all = stack([toolbar, outer, line, OperationManager.shared.strip, bottom], .vertical, spacing: 0)
        for v in all.arrangedSubviews { v.widthAnchor.constraint(equalTo: all.widthAnchor).isActive = true }
        outer.setContentHuggingPriority(.init(1), for: .vertical)
        let c = NSView()
        c.fill(all)
        window.contentView = c
        applySettings()
        Admin.changed = { [weak self] in self?.watchAdmin() }
        NotificationCenter.default.addObserver(self, selector: #selector(applySettings), name: Store.changed, object: nil)
    }
    public func show() {
        window.makeKeyAndOrderFront(nil)
        window.layoutIfNeeded()
        placePreview()
        split.setPosition((split.bounds.width - split.dividerThickness) * settings.split, ofDividerAt: 0)
        splitReady = true
        left.focus()
    }
    @objc private func applySettings() {
        NSApp.appearance = ["light": NSAppearance(named: .aqua), "dark": NSAppearance(named: .darkAqua)][settings.theme] ?? nil
        toolbar.isHidden = !settings.showToolbar
        toolbar.set(settings.toolbar)
        centre.isHidden = !settings.showCentre
        centre.set(settings.centre)
        let gap: CGFloat = settings.showCentre ? 36 : 1
        if split.gap != gap {
            let share = splitReady ? share : settings.split
            split.gap = gap
            split.adjustSubviews()
            if splitReady { split.setPosition((split.bounds.width - gap) * share, ofDividerAt: 0) }
        }
        if preview.isHidden == settings.showPreview {
            window.minSize.width = settings.showPreview ? 800 : 720
            preview.isHidden = !settings.showPreview
            if settings.showPreview { updatePreview(active) } else { preview.clear() }
            if splitReady {
                window.layoutIfNeeded()
                placePreview()
            }
        }
        preview.dress()
        updateToolbar()
        bottom.arrangedSubviews.forEach { $0.removeFromSuperview() }
        if settings.showFunctionBar {
            let f = FunctionBar { [weak self] in _ = self?.run($0) }
            bottom.addArrangedSubview(f)
            f.widthAnchor.constraint(equalTo: bottom.widthAnchor).isActive = true
        }
        left.applySettings()
        right.applySettings()
        AppMenu.install(self)
    }
    /// How much of the room for files the left panel has.
    private var share: CGFloat {
        let room = split.bounds.width - split.dividerThickness
        return room > 0 ? left.view.frame.width / room : 0.5
    }
    private func placePreview() {
        guard !preview.isHidden else { return }
        outer.setPosition(outer.bounds.width - outer.dividerThickness - max(200, settings.previewWidth), ofDividerAt: 0)
    }
    private func keepPreviewWidth() {
        if !preview.isHidden { Store.shared.update(notify: false) { $0.previewWidth = preview.frame.width } }
    }
    func updatePreview(_ p: Panel) {
        guard p === active, settings.showPreview else { return }
        preview.show(p.cursorRow, in: p.location)
    }
    func saveSession() {
        keepPreviewWidth()
        Store.shared.update(notify: false) { ($0.left, $0.right, $0.split) = (left.state, right.state, share) }
        Store.shared.saveNow()
    }

    // MARK: Workspaces

    /// What both panels show now.
    var workspace: Workspace { Workspace(name: settings.workspace, left: left.state, right: right.state, split: share) }

    func workspaceMenu() -> NSMenu {
        let m = NSMenu(), now = workspace
        m.autoenablesItems = false
        func add(_ title: String, _ on: Bool = true, _ run: @escaping () -> Void) {
            let i = ActionItem(title, run)
            i.isEnabled = on
            m.addItem(i)
        }
        if settings.workspaces.isEmpty { add(tr("No workspaces yet"), false) {} }
        for (n, w) in settings.workspaces.enumerated() {
            add(w.name) { [weak self] in self?.openWorkspace(w) }
            let i = m.items.last!
            i.state = w.name == now.name ? .on : .off
            if n < 9 { (i.keyEquivalent, i.keyEquivalentModifierMask) = ("\(n + 1)", []) }
        }
        m.addItem(.separator())
        add(tr("Save as Workspace…")) { [weak self] in self?.askWorkspace() }
        if let w = settings.workspaces.first(where: { $0.name == now.name }) {
            add(tr("Save Changes to “{}”", w.name), !w.shows(now)) { [weak self] in self?.saveWorkspace(w.name) }
            add(tr("Remove “{}”…", w.name)) { [weak self] in self?.removeWorkspace(w.name) }
        }
        if !settings.beforeWorkspace.left.tabs.isEmpty {
            m.addItem(.separator())
            add(tr("Back to the Tabs Before")) { [weak self] in self?.openWorkspace(settings.beforeWorkspace) }
        }
        return m
    }
    /// The tabs open until now can be brought back.
    func openWorkspace(_ w: Workspace) {
        let now = workspace
        Store.shared.update { ($0.beforeWorkspace, $0.workspace) = (now, w.name) }
        left.restore(w.left)
        right.restore(w.right)
        split.setPosition((split.bounds.width - split.dividerThickness) * min(max(0.1, w.split), 0.9), ofDividerAt: 0)
        saveSession()
    }
    func saveWorkspace(_ name: String) {
        var w = workspace
        w.name = name
        Store.shared.update { s in
            if let i = s.workspaces.firstIndex(where: { $0.name == name }) { s.workspaces[i] = w } else { s.workspaces.append(w) }
            s.workspace = name
        }
    }
    private func askWorkspace() {
        Sheet.prompt(on: window, tr("Save as Workspace"), tr("Both panels are remembered with all their tabs."), placeholder: tr("Name"), button: tr("Save")) { [weak self] text in
            guard let self, case let name = text.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty else { return }
            guard settings.workspaces.contains(where: { $0.name == name }) else { return saveWorkspace(name) }
            Sheet.show(on: window, tr("Replace the workspace “{}”?", name), tr("It will hold the tabs that are open now."), buttons: [tr("Replace"), tr("Cancel")]) { if $0 == 0 { self.saveWorkspace(name) } }
        }
    }
    private func removeWorkspace(_ name: String) {
        Sheet.show(on: window, tr("Remove the workspace “{}”?", name), tr("Your files and the open tabs stay as they are."), buttons: [tr("Remove"), tr("Cancel")], destructive: true) {
            guard $0 == 0 else { return }
            Store.shared.update { s in
                s.workspaces.removeAll { $0.name == name }
                s.workspace = ""
            }
        }
    }
    func activate(_ p: Panel) {
        guard active !== p else { return }
        let old = active!
        active = p
        old.updateActive()
        p.updateActive()
        panelChanged(p)
        updatePreview(p)
    }
    func panelChanged(_ p: Panel) {
        guard p === active else { return }
        window.title = p.location.name
        updateToolbar()
    }
    public func windowDidBecomeKey(_: Notification) {
        if window.firstResponder === window { active.focus() }
    }
    public func windowWillClose(_: Notification) { NSApp.terminate(nil) }
    public func splitView(_: NSSplitView, constrainMinCoordinate _: CGFloat, ofSubviewAt _: Int) -> CGFloat { 260 }
    public func splitView(_ s: NSSplitView, constrainMaxCoordinate _: CGFloat, ofSubviewAt _: Int) -> CGFloat { s.bounds.width - 260 - s.dividerThickness }
    /// Keep the proportion when the window is resized.
    public func splitView(_ s: NSSplitView, resizeSubviewsWithOldSize old: NSSize) {
        let room = old.width - s.dividerThickness
        let share = splitReady && room > 0 ? min(1, left.view.frame.width / room) : settings.split
        let w = s.bounds.width - s.dividerThickness, l = (w * share).rounded()
        left.view.frame = .init(x: 0, y: 0, width: l, height: s.bounds.height)
        right.view.frame = .init(x: l + s.dividerThickness, y: 0, width: w - l, height: s.bounds.height)
    }

    public func splitViewDidResizeSubviews(_: Notification) {
        centre.frame = .init(x: left.view.frame.maxX, y: 0, width: split.dividerThickness, height: split.bounds.height)
    }

    // MARK: Toolbar and menus

    func updateToolbar() {
        for b in [toolbar, centre] { b.update(enabled: { [unowned self] c in
            switch c {
            case .back: !active.tab.back.isEmpty
            case .forward: !active.tab.forward.isEmpty
            case .up: active.location.parent != nil
            default: true
            }
        }, on: { [unowned self] in $0 == .toggleHidden && settings.showHidden || $0 == .togglePreview && settings.showPreview || $0 == .lockTab && active.tab.locked || $0 == .admin && Admin.active }) }
    }
    func menuItem(_ c: Command) -> NSMenuItem {
        let i = NSMenuItem(title: c.title, action: #selector(menuClicked), keyEquivalent: "")
        i.target = self
        i.representedObject = c.rawValue
        if let s = c.shortcuts.first(where: { $0.menuEquivalent != nil }) {
            i.keyEquivalent = s.menuEquivalent!
            i.keyEquivalentModifierMask = s.flags
        }
        return i
    }
    func menuItem(_ a: Addon) -> NSMenuItem {
        let i = NSMenuItem(title: a.name, action: #selector(addonClicked), keyEquivalent: "")
        i.target = self
        i.representedObject = a.id
        i.image = a.icon(16)
        i.toolTip = a.tip
        if let s = a.shortcut, let k = s.menuEquivalent { (i.keyEquivalent, i.keyEquivalentModifierMask) = (k, s.flags) }
        return i
    }
    @objc private func addonClicked(_ i: NSMenuItem) { (i.representedObject as? String).flatMap(Addon.with).map(run) }
    /// Start a command of the person's own on what this panel shows.
    func run(_ a: Addon) {
        let p = active!, loc = p.location
        if loc.isArchive { tell(tr("Extract the files first"), tr("This works on files on disk, not inside an archive.")); return }
        if loc.isRemote { onServer(); return }
        let scene: JSON = ["files": p.targetPaths, "folder": loc.path, "other": other.location.isFolder ? other.location.path : ""]
        OperationManager.shared.run(a.name, "run_addon", ["addon": jsonObject(a), "scene": scene], window: window, retry: nil, outlives: true, quiet: !a.output) { [weak self] v in
            guard let self else { return }
            refresh()
            Addons.finished(a, v, on: window)
        }
    }
    @objc private func menuClicked(_ i: NSMenuItem) {
        guard let c = (i.representedObject as? String).flatMap(Command.init) else { return }
        if let (action, sender) = textMeaning(c) { NSApp.sendAction(action, to: nil, from: sender) } else { run(c) }
    }
    /// ⌘A, ⌘W and ⌘F mean something else while text or another window has the
    /// focus: what they mean in every other app.
    func textMeaning(_ c: Command) -> (Selector, Any?)? {
        let elsewhere = NSApp.keyWindow.map { $0 !== window } ?? false
        let responder = (NSApp.keyWindow ?? window).firstResponder
        switch c {
        case .markAll where elsewhere || responder is NSText: return (#selector(NSText.selectAll(_:)), nil)
        case .undo where responder is NSText: return (Selector(("undo:")), nil)
        case .redo where responder is NSText: return (Selector(("redo:")), nil)
        case .closeTab where elsewhere: return (#selector(NSWindow.performClose(_:)), nil)
        case .find where elsewhere && (responder as? NSTextView)?.usesFindBar == true:
            let find = NSMenuItem()
            find.tag = Int(NSTextFinder.Action.showFindInterface.rawValue)
            return (#selector(NSTextView.performTextFinderAction(_:)), find)
        default: return nil
        }
    }
    public func validateMenuItem(_ i: NSMenuItem) -> Bool {
        if i.action == #selector(addonClicked) { return window.isKeyWindow && Sheet.current == nil }
        guard let c = (i.representedObject as? String).flatMap(Command.init) else { return true }
        if c == .settings || c == .quit || c == .help || c == .shortcuts || c == .operations || c == .fonts || c == .addons { return true }
        if c == .update { return Sheet.current == nil }
        if c == .undo || c == .redo {
            i.title = c.title
            // Typing is taken back by the text itself, in every window.
            if textMeaning(c) != nil {
                let m = (NSApp.keyWindow ?? window).firstResponder?.undoManager
                return (c == .undo ? m?.canUndo : m?.canRedo) ?? false
            }
        }
        if textMeaning(c) != nil { return Sheet.current == nil || c == .markAll }
        let past = c == .undo || c == .redo ? Past.next(redo: c == .redo) : nil
        if let past { i.title = past.undoTitle }
        if c == .admin { i.state = Admin.active ? .on : .off }
        // A shortcut meant for a panel must not act behind another window.
        guard window.isKeyWindow, Sheet.current == nil else { return false }
        if c == .toggleHidden { i.state = settings.showHidden ? .on : .off }
        if c == .togglePreview { i.state = settings.showPreview ? .on : .off }
        if c == .toggleCentre { i.state = settings.showCentre ? .on : .off }
        if c == .lockTab { i.state = active.tab.locked ? .on : .off }
        if c == .toggleToolbar { i.state = settings.showToolbar ? .on : .off }
        switch c {
        case .undo, .redo: return past != nil
        case .back: return !active.tab.back.isEmpty
        case .forward: return !active.tab.forward.isEmpty
        case .up: return active.location.parent != nil
        case .copy, .move, .trash, .deletePermanently, .view, .edit, .rename, .properties, .pack, .copyPath, .checksums, .multiRename, .openWith, .reveal:
            return !active.targets.isEmpty || c == .properties || c == .copyPath || c == .reveal
        default: return true
        }
    }

    // MARK: Commands

    /// Returns false when the key should be treated as ordinary input instead.
    @discardableResult
    func run(_ c: Command) -> Bool {
        let p = active!, loc = p.location
        switch c {
        case .settings: SettingsWindow.show()
        case .quit: NSApp.terminate(nil)
        case .help: HelpWindow.show()
        case .shortcuts: SettingsWindow.show(tab: "Shortcuts")
        case .fonts: SettingsWindow.show(tab: "Appearance")
        case .addons: SettingsWindow.show(tab: "Add-ons")
        case .update: Updates.look(self, asked: true)
        case .palette: Palette.show(self)
        case .admin: toggleAdmin()
        case .inspect:
            if loc.isArchive { return tell(tr("Extract the files first"), tr("This works on files on disk, not inside an archive.")) }
            if loc.isRemote { return onServer() }
            InspectWindow(p.targetPaths.isEmpty ? [loc.path] : p.targetPaths, self).present()
        case .operations: HistoryWindow.show(self)
        case .undo, .redo:
            guard let e = Past.next(redo: c == .redo) else { return tell(c == .undo ? tr("There is nothing to undo") : tr("There is nothing to redo"), "") }
            Past.undo(e, on: window, self)
        case .back: p.goBack()
        case .forward: p.goForward()
        case .up: p.goUp()
        case .home: p.go(Location(NSHomeDirectory()))
        case .goTo: p.pathBar.beginEditing()
        case .places: p.showPlaces(p.pathBar.places)
        case .connect: ConnectSheet.show(self)
        case .workspaces: workspaceMenu().popUp(positioning: nil, at: .init(x: 0, y: p.pathBar.places.bounds.height + 4), in: p.pathBar.places)
        case .addFavourite: p.toggleFavourite()
        case .refresh:
            left.reload()
            right.reload()
        case .switchPanel: other.focus()
        case .swapPanels: left.swap(with: right)
        case .samePath: other.go(loc)
        case .openInOther:
            // On a file, the folder it is in; as on Windows and Linux.
            if let r = p.cursorRow, r.isDir { other.go(r.isParent ? loc.parent?.0 ?? loc : loc.child(r.name)) } else if loc.found != nil, let r = p.cursorRow, let (l, n) = loc.child(r.name).parent { other.go(l, select: n) } else { other.go(loc) }
        case .newTab: p.newTab()
        case .closeTab: if p.tabs.count > 1 { p.closeTab(p.activeTab) } else { window.performClose(nil) }
        case .lockTab: p.toggleLock(p.activeTab)
        case .nextTab: p.cycleTab(1)
        case .previousTab: p.cycleTab(-1)
        case .mark:
            if settings.spaceOpensQuickLook, NSApp.currentEvent.map({ Shortcut(event: $0).key == "space" }) == true { return run(.quickLook) }
            mark(p)
        case .markAll: marks(p, "select_all", ["on": true])
        case .unmarkAll: marks(p, "select_all", ["on": false])
        case .invert: marks(p, "invert")
        case .selectGroup: SelectSheet.show(p, on: true)
        case .unselectGroup: SelectSheet.show(p, on: false)
        case .filter: p.beginFilter()
        case .folderSizes: folderSizes(p, p.targets)
        case .toggleHidden: Store.shared.update { $0.showHidden.toggle() }
        case .toggleToolbar: Store.shared.update { $0.showToolbar.toggle() }
        case .togglePreview:
            keepPreviewWidth()
            Store.shared.update { $0.showPreview.toggle() }
        case .toggleCentre: Store.shared.update { $0.showCentre.toggle() }
        case .openItem: open(p)
        case .openAsArchive: openAsFolder(p)
        case .openWith: openWith(p)
        case .view, .edit: viewOrEdit(p, edit: c == .edit)
        case .quickLook:
            guard !p.targetPaths.isEmpty || QLPreviewPanel.sharedPreviewPanelExists() && QLPreviewPanel.shared().isVisible else { return beep() }
            let q = QLPreviewPanel.shared()!
            q.isVisible ? q.orderOut(nil) : q.makeKeyAndOrderFront(nil)
        case .copy: copyOrMove(p, move: false)
        case .move: copyOrMove(p, move: true)
        case .makeDir: create(p, folder: true)
        case .newFile: create(p, folder: false)
        case .makeLink: makeLink(p)
        case .rename: p.beginRename()
        case .trash, .deletePermanently: delete(p, permanently: c == .deletePermanently)
        case .multiRename: needFiles(p) { RenameWindow($0, self).present() }
        case .properties where loc.isRemote, .reveal where loc.isRemote, .terminal where loc.isRemote: return onServer()
        case .properties: InfoWindow(p.targetPaths.isEmpty ? [loc.path] : p.targetPaths, self).present()
        case .reveal: NSWorkspace.shared.activateFileViewerSelecting(p.targetURLs().isEmpty ? [URL(fileURLWithPath: loc.path)] : p.targetURLs())
        case .terminal:
            let t = URL(fileURLWithPath: "/System/Applications/Utilities/Terminal.app")
            let dir = loc.isArchive ? (loc.path as NSString).deletingLastPathComponent : loc.path
            NSWorkspace.shared.open([URL(fileURLWithPath: dir)], withApplicationAt: t, configuration: NSWorkspace.OpenConfiguration())
        case .copyPath:
            let s = p.targets.isEmpty ? [loc.lasting.display] : p.targets.map { loc.child($0).display }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(s.joined(separator: "\n"), forType: .string)
        case .pack: needFiles(p) { PackSheet.show(self, $0, to: (self.other.location.isArchive ? loc : self.other.location).path) }
        case .unpack: unpack(p)
        case .testArchive:
            needFiles(p) { for a in $0 { self.testArchive(a) } }
        case .checksums: needFiles(p) { ChecksumWindow(paths: $0).present() }
        case .verifyChecksums: needFiles(p) { ChecksumWindow(list: $0[0]).present() }
        case .split: needFiles(p) { self.split($0[0]) }
        case .join: needFiles(p) { f in self.job(tr("Join {}", (f[0] as NSString).lastPathComponent), "join", ["path": f[0], "dest": self.destination]) }
        case .find where loc.isRemote, .duplicates where loc.isRemote, .usage where loc.isRemote: return onServer()
        case .find: SearchWindow(loc.isArchive ? (loc.path as NSString).deletingLastPathComponent : loc.path, self).present()
        case .usage: UsageWindow(loc.isArchive ? (loc.path as NSString).deletingLastPathComponent : loc.path, self).present()
        case .duplicates: DuplicatesWindow(loc.isArchive ? (loc.path as NSString).deletingLastPathComponent : loc.path, self).present()
        case .compareFolders:
            guard !left.location.isRemote, !right.location.isRemote else { return onServer() }
            guard !left.location.isArchive, !right.location.isArchive else { return tell(tr("Archives cannot be compared"), tr("Open a folder in both panels first.")) }
            guard left.location.path != right.location.path else { return tell(tr("Both panels show the same folder"), tr("Open the two folders you want to compare side by side.")) }
            SyncWindow(left.location.path, right.location.path, self).present()
        case .compareFiles: compareFiles()
        }
        return true
    }
    @discardableResult private func beep() -> Bool {
        NSSound.beep()
        return true
    }
    @discardableResult private func onServer() -> Bool { tell(tr("Copy the items to this Mac first"), tr("This does not work directly on a server.")) }
    @discardableResult func tell(_ t: String, _ m: String) -> Bool {
        Sheet.show(on: window, t, m, buttons: ["OK"]) { _ in }
        return true
    }
    /// Folder for results: the other panel, unless it shows an archive.
    var destination: String { other.location.isFolder ? other.location.path : active.location.path }
    private func needFiles(_ p: Panel, _ f: @escaping ([String]) -> Void) {
        if p.location.isArchive {
            tell(tr("Extract the files first"), tr("This works on files on disk, not inside an archive."))
        } else if p.location.isRemote { onServer() } else if p.targets.isEmpty { beep() } else { f(p.targetPaths) }
    }
    func refresh(_ select: String? = nil) {
        active.reload(select: select)
        other.reload()
    }
    func job(_ title: String, _ op: String, _ args: JSON, then: @escaping (Any?) -> Void = { _ in }) {
        OperationManager.shared.run(title, op, args, window: window, retry: nil) { [weak self] v in
            self?.refresh()
            then(v)
        }
    }
    /// `asAdmin` is the same step for an administrator, offered if the system refuses it.
    private func attempt(_ title: String, asAdmin: JSON? = nil, select: String? = nil, _ f: () throws -> Void) {
        do { try f() } catch {
            guard let asAdmin, (error as? EngineError)?.admin == true else { return Sheet.error(on: window, title, error) }
            offerAdmin(title, error.localizedDescription + "\n\n" + tr("An administrator may be allowed to do it. This step cannot be undone from Bifold.")) { [weak self] in
                self?.runAsAdmin([asAdmin]) { self?.refresh(select) }
            }
        }
    }

    // MARK: Administrator

    /// Bifold itself never has more rights than the person. A helper gets them for single steps, after the system's password dialog.
    func offerAdmin(_ title: String, _ message: String, on w: NSWindow? = nil, _ then: @escaping () -> Void) {
        Sheet.show(on: w ?? window, title, message, buttons: [tr("Continue as Administrator"), tr("Cancel")], symbol: "lock.shield") {
            if $0 == 0 { self.beginAdmin(on: w, then) }
        }
    }
    func beginAdmin(on w: NSWindow? = nil, _ then: @escaping () -> Void = {}) {
        if Admin.active { return then() }
        OperationManager.shared.run(tr("Administrator Access"), "admin_enter", [:], window: w ?? window, retry: nil) { [weak self] v in
            self?.watchAdmin()
            if v != nil { then() }
        }
    }
    func runAsAdmin(_ tasks: [JSON], on w: NSWindow? = nil, _ then: @escaping () -> Void) {
        OperationManager.shared.run(tr("Administrator Access"), "as_admin", ["tasks": tasks], window: w ?? window, retry: nil) { [weak self] _ in
            self?.watchAdmin()
            then()
        }
    }
    /// The title says so for as long as the rights last; they end by themselves.
    func watchAdmin() {
        let on = Admin.active
        window.subtitle = on ? tr("Administrator access") : ""
        updateToolbar()
        adminTimer?.invalidate()
        adminTimer = on ? Timer.scheduledTimer(withTimeInterval: 5, repeats: false) { [weak self] _ in MainActor.assumeIsolated { self?.watchAdmin() } } : nil
    }
    private func toggleAdmin() {
        if Admin.active {
            if !Admin.leave() { tell(tr("Administrator access is still in use"), tr("Wait until the running operation has finished, or cancel it.")) }
            watchAdmin()
        } else {
            offerAdmin(tr("Begin administrator access?"), tr("Bifold can then open folders that only an administrator may read, and offers to repeat steps that the system refused. It ends when you choose this command again, when you quit, or after five minutes without use.")) { [weak self] in self?.refresh() }
        }
    }

    // MARK: Selection

    private func marks(_ p: Panel, _ op: String, _ args: JSON = [:]) {
        _ = try? p.listing?.call(op, args)
        p.marksChanged()
    }
    private func mark(_ p: Panel) {
        let row = p.table.selectedRow
        guard let r = p.listing?[row] else { return }
        p.listing?.select(row, !r.selected)
        p.marksChanged()
        if r.isDir, !r.selected, !r.isParent { folderSizes(p, [r.name]) }
        p.table.moveCursor(to: row + 1)
    }
    private func folderSizes(_ p: Panel, _ names: [String]) {
        guard !p.location.isArchive else { return }
        let tab = p.tab, at = p.location
        let dirs = names.filter { n in tab.listing?.find(n).flatMap { tab.listing?[$0]?.isDir } ?? false }
        for d in dirs where tab.dirSizes[d] == nil {
            _ = Job("measure", ["paths": [at.child(d).path]]) { r in
                guard case .success(let v) = r, let size = (v as? [[NSNumber]])?.first?.last?.int64Value, tab.location == at else { return }
                tab.dirSizes[d] = size
                _ = try? tab.listing?.call("set_size", ["name": d, "size": size])
                if p.tab === tab { p.marksChanged() }
            }
        }
    }

    // MARK: Opening

    private func open(_ p: Panel) {
        guard let r = p.cursorRow else { return }
        if r.isParent { return p.goUp() }
        let l = p.location.child(r.name)
        // Folders only show what is in them; everything else starts something.
        if r.isDisguised, !r.isDir || l.isLocal && NSWorkspace.shared.isFilePackage(atPath: l.path) {
            let d = Disguise.of(r.ownName)
            Sheet.show(on: window, tr("“{}” may not be what it seems", d.shown), d.reasons.map { "• \($0)" }.joined(separator: "\n") + "\n\n" + tr("Open it only if you know where it came from."),
                       buttons: [tr("Cancel"), tr("Open Anyway")], symbol: "exclamationmark.shield") { if $0 == 1 { self.open(p, r, l) } }
            return
        }
        open(p, r, l)
    }
    private func open(_ p: Panel, _ r: Row, _ l: Location) {
        if l.isRemote { return r.isDir ? p.go(l) : fromServer(l) { NSWorkspace.shared.open(URL(fileURLWithPath: $0)) } }
        if l.isArchive { return r.isDir ? p.go(l) : fromArchive(p, r.name) { NSWorkspace.shared.open(URL(fileURLWithPath: $0)) } }
        if r.isDir, !NSWorkspace.shared.isFilePackage(atPath: l.path) { return p.go(l) }
        if settings.openArchives, !r.isDir, isArchive(l.path, byContent: false) { return p.go(Location(l.path, inner: "")) }
        if !NSWorkspace.shared.open(URL(fileURLWithPath: l.path)) { tell(tr("“{}” could not be opened", r.name), tr("No application is set up to open this kind of file.")) }
    }
    private func openAsFolder(_ p: Panel) {
        guard let r = p.cursorRow, p.location.isLocal else { return }
        let l = p.location.child(r.name)
        if r.isDir { return p.go(l) }
        if isArchive(l.path, byContent: true) { p.go(Location(l.path, inner: "")) } else { tell(tr("“{}” is not an archive", r.name), tr("Its content does not match any supported archive format.")) }
    }
    private func openWith(_ p: Panel) {
        needFiles(p) { files in
            let o = NSOpenPanel()
            o.directoryURL = URL(fileURLWithPath: "/Applications")
            o.allowedContentTypes = [.application]
            o.prompt = tr("Open")
            o.message = tr("Choose an application")
            o.beginSheetModal(for: self.window) { r in
                guard r == .OK, let app = o.url else { return }
                NSWorkspace.shared.open(files.map { URL(fileURLWithPath: $0) }, withApplicationAt: app, configuration: NSWorkspace.OpenConfiguration())
            }
        }
    }
    private func viewOrEdit(_ p: Panel, edit: Bool) {
        guard let name = p.targets.first else { beep(); return }
        let l = p.location.child(name)
        if l.isRemote {
            if p.listing?.find(name).flatMap({ p.listing?[$0]?.isDir }) == true { return folderSizes(p, [name]) }
            if edit { tell(tr("Copy the file to this Mac first"), tr("Edit it here, then copy it back. That way no change is lost if the connection breaks.")); return }
            return fromServer(l) { Viewer.show($0) }
        }
        if l.isArchive {
            if edit { tell(tr("Extract the file first"), tr("A file inside an archive can be viewed but not edited.")); return }
            return fromArchive(p, name) { Viewer.show($0) }
        }
        var dir: ObjCBool = false
        FileManager.default.fileExists(atPath: l.path, isDirectory: &dir)
        if dir.boolValue { return folderSizes(p, [name]) }
        launch(l.path, edit: edit)
    }
    func launch(_ path: String, edit: Bool) {
        let ext = (path as NSString).pathExtension.lowercased()
        let rule = settings.associations.first { a in
            a.forEditing == edit && !a.program.isEmpty && a.extensions.lowercased().components(separatedBy: CharacterSet(charactersIn: ",; ")).contains(ext)
        }
        if let rule { return attempt(tr("The program could not be started")) { try External.run(rule, path, panel: active.location.path) } }
        if !edit { return Viewer.show(path) }
        if !settings.editor.isEmpty {
            return attempt(tr("The editor could not be started")) { try External.run(Association(program: settings.editor), path, panel: active.location.path) }
        }
        guard let app = NSWorkspace.shared.urlForApplication(toOpen: .plainText) else { beep(); return }
        NSWorkspace.shared.open([URL(fileURLWithPath: path)], withApplicationAt: app, configuration: NSWorkspace.OpenConfiguration())
    }
    /// Fetch a file for looking at. It is made read-only, because changes to this
    /// copy would not reach the server.
    private func fromServer(_ l: Location, _ then: @escaping (String) -> Void) {
        let dir = Temp.folder(), file = (dir as NSString).appendingPathComponent(l.name)
        OperationManager.shared.run(tr("Open “{}”", l.name), "copy", ["sources": [l.path], "dest": dir, "options": ["private": true]], window: window, retry: nil) { _ in
            guard FileManager.default.fileExists(atPath: file) else { return }
            try? FileManager.default.setAttributes([.posixPermissions: 0o400], ofItemAtPath: file)
            then(file)
        }
    }
    /// Extract one entry to a private temporary folder and hand it on.
    private func fromArchive(_ p: Panel, _ name: String, _ then: @escaping (String) -> Void) {
        let dir = Temp.folder()
        extract(p.location, [name], to: dir) { ok in if ok { then((dir as NSString).appendingPathComponent(name)) } }
    }

    // MARK: Copy, move, delete, create

    func transfer(_ paths: [String], to dest: String, move: Bool) {
        let t = tr(move ? "Move {}" : "Copy {}", paths.count == 1 ? tr("“{}”", (paths[0] as NSString).lastPathComponent) : count(paths.count, "item"))
        job(t, move ? "move" : "copy", ["sources": paths, "dest": dest, "options": ["conflict": settings.conflict, "verify": settings.verifyCopies]])
    }
    private func copyOrMove(_ p: Panel, move: Bool) {
        let names = p.targets
        guard !names.isEmpty else { beep(); return }
        let from = p.location, to = other.location
        if from.isServerList || to.isServerList { tell(tr("Open a server first"), tr("Files go into a folder on a server, not into the list of servers.")); return }
        if from.isRemote && to.isArchive || from.isArchive && to.isRemote { onServer(); return }
        if from.isArchive && move { tell(tr("Copy the files instead"), tr("Files can be copied out of an archive (F5) but not moved.")); return }
        if to.isArchive {
            if from.isArchive { tell(tr("Extract the files to a folder first"), tr("Files cannot be copied directly between archives.")); return }
            return addToArchive(names.map { from.child($0).path }, other, move: move)
        }
        let verb = tr(from.isArchive ? "Extract" : move ? tr("Move") : tr("Copy")), what = names.count == 1 ? tr("“{}”", (names[0] as NSString).lastPathComponent) : count(names.count, "item")
        let title = tr(from.isArchive ? "Extract {}" : move ? tr("Move {}") : tr("Copy {}"), what)
        // One item is shown with its name, to give it another or only that.
        let one = names.count == 1 && from.isLocal && to.isLocal ? from.child(names[0]).path as NSString : nil
        let folder = to.path.hasSuffix("/") ? to.path : to.path + "/"
        let shown = one.map { ($0.deletingLastPathComponent == to.path ? "" : folder) + $0.lastPathComponent } ?? folder
        let f = field(shown)
        let conflict = popup([("ask", tr("Ask")), ("replace", tr("Replace")), ("replace_older", tr("Replace if newer")), ("keep_both", tr("Keep both")), ("skip", tr("Skip"))], settings.conflict)
        let verify = check(tr("Verify the copy"), settings.verifyCopies)
        var rows: [(String, NSView)] = [(tr("To:"), f), (tr("Existing items:"), conflict)]
        if from.isLocal && to.isLocal { rows.append(("", verify)) }
        Sheet.show(on: window, title, move && one != nil ? tr("To rename it here, write only the new name.") : "", content: form(rows), buttons: [verb, tr("Cancel")], width: 520, focus: f) { b in
            guard b == 0 else { return }
            // NSString would turn “//” into “/”.
            let away = f.stringValue.hasPrefix(Location.servers)
            var d = away ? f.stringValue : (f.stringValue as NSString).expandingTildeInPath
            if from.isArchive && away { self.onServer(); return }
            if !away, !d.hasPrefix("/"), from.isRemote { self.tell(tr("Type the full path"), tr("It begins with “/” on this Mac, or with “{}” on a server.", Location.servers)); return }
            if !away, !d.hasPrefix("/") { d = ((one?.deletingLastPathComponent ?? from.path) as NSString).appendingPathComponent(d) }
            let options: JSON = ["conflict": conflict.value, "verify": verify.on]
            var isDir: ObjCBool = false
            // A server is not asked here: what ends in “/” or is unchanged is a folder.
            if away {
                let folder = d.hasSuffix("/") || d == to.path
                d = Location.servers + d.dropFirst(Location.servers.count).split(separator: "/").joined(separator: "/")
                if Location(d).isServerList { self.tell(tr("Choose a server"), tr("The path begins with “{}” and the server’s name.", Location.servers)); return }
                let into = folder || names.count > 1
                self.job(title, "transfer_to", ["pairs": names.map { [from.child($0).path, into ? Location(d).child(($0 as NSString).lastPathComponent).path : d] }, "moving": move, "options": options])
                return
            }
            if let one, f.stringValue == shown, d != one as String { d = to.path }
            let exists = FileManager.default.fileExists(atPath: d, isDirectory: &isDir)
            if let one, d == one as String { return }
            if let one, move, !d.hasSuffix("/"), (d as NSString).deletingLastPathComponent == one.deletingLastPathComponent, !isDir.boolValue || d.lowercased() == one.lowercased {
                return self.rename(names[0], to: (d as NSString).lastPathComponent, in: p)
            }
            if from.isArchive { return self.extract(from, names, to: d, conflict: conflict.value) }
            let paths = names.map { from.child($0).path }
            if exists && isDir.boolValue {
                self.job(title, move ? "move" : "copy", ["sources": paths, "dest": d, "options": options])
            } else if names.count == 1, !d.hasSuffix("/") {
                self.job(title, "transfer_to", ["pairs": [[paths[0], d]], "moving": move, "options": options]) // copy under a new name
            } else if exists {
                self.tell(tr("The destination is a file"), tr("Choose a folder for several items."))
            } else {
                self.job(title, "transfer_to", ["pairs": paths.map { [$0, (d as NSString).appendingPathComponent(($0 as NSString).lastPathComponent)] }, "moving": move, "options": options])
            }
        }
    }
    private func delete(_ p: Panel, permanently: Bool) {
        let names = p.targets
        guard !names.isEmpty else { beep(); return }
        if p.location.isServerList { return disconnect(names) }
        let permanently = permanently || p.location.isRemote
        let l = p.location, what = names.count == 1 ? tr("“{}”", (names[0] as NSString).lastPathComponent) : count(names.count, "item")
        let list = names.count == 1 ? "" : names.prefix(6).map { "• \(($0 as NSString).lastPathComponent)" }.joined(separator: "\n") + (names.count > 6 ? tr("\n…and {} more", number(names.count - 6)) : "")
        let go = {
            if l.isArchive {
                self.modify(l.path, ["action": "remove", "items": names.map { l.child($0).inner! }], tr("Delete {} from archive", what))
            } else {
                self.job(permanently ? tr("Delete {}", what) : tr("Move {} to Trash", what), "delete", ["paths": names.map { l.child($0).path }, "permanent": permanently])
            }
        }
        if l.isArchive || permanently {
            Sheet.show(on: window, tr("Permanently delete {}?", what), (list.isEmpty ? "" : list + "\n\n") + (l.isArchive ? tr("The items are removed from the archive.") + " " : l.isRemote ? tr("They are deleted on the server, not moved to this Mac’s Trash.") + " " : "") + tr("You can’t undo this."),
                       buttons: [tr("Delete"), tr("Cancel")], destructive: true, symbol: "trash") { if $0 == 0 { go() } }
        } else if settings.confirmTrash {
            Sheet.show(on: window, tr("Move {} to the Trash?", what), list, buttons: [tr("Move to Trash"), tr("Cancel")], symbol: "trash") { if $0 == 0 { go() } }
        } else { go() }
    }
    private func disconnect(_ names: [String]) {
        let what = names.count == 1 ? tr("“{}”", names[0]) : count(names.count, "connection")
        Sheet.show(on: window, tr("Remove {} from Bifold?", what), tr("The saved sign-in details are deleted from this Mac. Nothing on the server changes."), buttons: [tr("Remove"), tr("Cancel")], destructive: true, symbol: "network.slash") {
            guard $0 == 0 else { return }
            for n in names {
                self.job(tr("Remove “{}”", n), "disconnect", ["name": n], then: { done in if done != nil { Store.shared.update { s in s.servers.removeAll { $0 == n } } } })
            }
        }
    }
    private func create(_ p: Panel, folder: Bool) {
        if p.location.isServerList { ConnectSheet.show(self); return }
        if p.location.found != nil { tell(tr("Open a folder first"), tr("These are search results from several folders, so it is not clear where the new item should go.")); return }
        guard !p.location.isArchive else { tell(folder ? tr("Create the folder on disk first") : tr("Create the file on disk first"), tr("Then copy it into the archive.")); return }
        Sheet.prompt(on: window, folder ? tr("New Folder") : tr("New File"), folder ? tr("Use “/” to create folders inside each other.") : "", placeholder: tr("Name"), button: tr("Create")) { n in
            if p.location.isRemote {
                return self.job(tr("Create “{}”", n), folder ? "make_dir" : "make_file", ["parent": p.location.path, "name": n]) { if $0 != nil { p.reload(select: n.components(separatedBy: "/")[0]) } }
            }
            self.attempt(tr("“{}” could not be created", n), asAdmin: ["do": folder ? "make_dir" : "make_file", "parent": p.location.path, "name": n], select: n.components(separatedBy: "/")[0]) {
                try Engine.call(folder ? "make_dir" : "make_file", ["parent": p.location.path, "name": n])
                p.reload(select: n.components(separatedBy: "/")[0])
                if !folder { self.launch(p.location.child(n).path, edit: true) }
            }
        }
    }
    private func makeLink(_ p: Panel) {
        needFiles(p) { f in
            Sheet.prompt(on: self.window, tr("Make Symbolic Link"), tr("The link to “{}” is created in the other panel.", (f[0] as NSString).lastPathComponent), value: (f[0] as NSString).lastPathComponent, button: tr("Create")) { n in
                self.attempt(tr("The link could not be created"), asAdmin: ["do": "make_link", "parent": self.destination, "name": n, "target": f[0]]) {
                    try Engine.call("make_link", ["parent": self.destination, "name": n, "target": f[0]])
                    self.refresh()
                }
            }
        }
    }
    func rename(_ old: String, to new: String, in p: Panel) {
        let l = p.location.child(old)
        if let inner = l.inner { return modify(l.path, ["action": "rename", "item": inner, "new_name": new], tr("Rename “{}” in archive", (old as NSString).lastPathComponent)) }
        if l.isRemote {
            p.table.redrawRows()
            if p.location.isServerList { tell(tr("Connections keep their name"), tr("Remove the connection and add it again to give it another name.")); return }
            return job(tr("Rename “{}”", old), "rename", ["path": l.path, "name": new]) { if $0 != nil { p.reload(select: new) } }
        }
        let own = (old as NSString).lastPathComponent, there = String(old.dropLast(own.count)) + new
        attempt(tr("“{}” could not be renamed", own), asAdmin: ["do": "rename", "path": l.path, "name": new], select: there) {
            try Engine.call("rename", ["path": l.path, "name": new])
            p.reload(select: there)
        }
        p.table.redrawRows()
    }
    private func split(_ path: String) {
        let size = popup([("1000000", "1 MB"), ("10000000", "10 MB"), ("25000000", "25 MB (email)"), ("100000000", "100 MB"), ("700000000", "700 MB (CD)"), ("4294967295", "4 GB (FAT32)")], "100000000")
        Sheet.show(on: window, tr("Split “{}”", (path as NSString).lastPathComponent), tr("Parts and a checksum file are created in “{}”.", destination), content: form([(tr("Part size:"), size)]), buttons: [tr("Split"), tr("Cancel")]) {
            if $0 == 0 { self.job(tr("Split “{}”", (path as NSString).lastPathComponent), "split", ["path": path, "dest": self.destination, "part": Int(size.value) ?? 100_000_000]) }
        }
    }
    private func compareFiles() {
        guard let a = active.targetPaths.first, let b = active.targetPaths.count == 2 ? active.targetPaths[1] : other.targetPaths.first else {
            tell(tr("Choose two files"), tr("Select two files in this panel, or one in each."))
            return
        }
        let (x, y) = ((a as NSString).lastPathComponent, (b as NSString).lastPathComponent)
        OperationManager.shared.run(tr("Compare “{}” and “{}”", x, y), "compare_files", ["left": a, "right": b], window: window, retry: nil) { v in
            guard let v else { return }
            if let at = (v as? NSNumber)?.int64Value { self.tell(tr("The files are different"), tr("“{}” and “{}” first differ at byte {}.", x, y, number(at))) } else { self.tell(tr("The files are identical"), tr("“{}” and “{}” have the same content.", x, y)) }
        }
    }

    // MARK: Archives

    private func withPassword(_ path: String, _ e: EngineError, again: @escaping () -> Void) -> Bool {
        guard e.needsPassword else { return false }
        Sheet.prompt(on: window, tr("Password for “{}”", (path as NSString).lastPathComponent), e.kind == "wrong_password" ? e.message : "", secure: true, button: tr("Continue")) {
            self.passwords[path] = $0
            again()
        }
        return true
    }
    func extract(_ from: Location, _ names: [String], to dest: String, conflict: String = "ask", allowHuge: Bool = false, then: ((Bool) -> Void)? = nil) {
        var x: JSON = ["archive": from.path, "items": names.map { from.child($0).inner! }, "base": from.inner ?? "", "dest": dest, "allow_huge": allowHuge]
        x["password"] = passwords[from.path]
        let again = { self.extract(from, names, to: dest, conflict: conflict, allowHuge: allowHuge, then: then) }
        OperationManager.shared.run(tr("Extract from “{}”", (from.path as NSString).lastPathComponent), "extract", ["request": x, "options": ["conflict": conflict, "private": then != nil]], window: window, retry: { e in
            if e.kind == "expands", !allowHuge {
                Sheet.show(on: self.window, tr("This archive may be harmful"), e.message + ". " + tr("Extract it only if you trust where it came from."), buttons: [tr("Cancel"), tr("Extract Anyway")], symbol: "exclamationmark.shield") {
                    if $0 == 1 { self.extract(from, names, to: dest, conflict: conflict, allowHuge: true, then: then) }
                }
                return true
            }
            return self.withPassword(from.path, e, again: again)
        }) { v in
            if then == nil { self.refresh() }
            then?(v != nil)
        }
    }
    private func unpack(_ p: Panel) {
        if p.location.isArchive { return copyOrMove(p, move: false) }
        needFiles(p) { paths in
            let a = paths.filter { isArchive($0, byContent: true) }
            guard !a.isEmpty else { self.tell(tr("Select an archive"), tr("None of the selected items is a supported archive.")); return }
            let f = field(self.destination)
            let own = check(tr("Put each archive in a folder of its own"), a.count > 1)
            Sheet.show(on: self.window, tr("Extract {}", a.count == 1 ? tr("“{}”", (a[0] as NSString).lastPathComponent) : count(a.count, "archive")), content: form([(tr("To:"), f), ("", own)]), buttons: [tr("Extract"), tr("Cancel")], width: 520, focus: f) {
                guard $0 == 0 else { return }
                let base = (f.stringValue as NSString).expandingTildeInPath as NSString
                for x in a {
                    var stem = ((x as NSString).lastPathComponent as NSString).deletingPathExtension
                    if stem.lowercased().hasSuffix(".tar") { stem = (stem as NSString).deletingPathExtension }
                    self.extract(Location(x, inner: ""), [], to: own.on ? base.appendingPathComponent(stem) : base as String)
                }
            }
        }
    }
    private func testArchive(_ a: String) {
        var args: JSON = ["path": a]
        args["password"] = passwords[a]
        OperationManager.shared.run(tr("Test “{}”", (a as NSString).lastPathComponent), "test_archive", args, window: window, retry: { self.withPassword(a, $0) { self.testArchive(a) } }) {
            if let n = $0 as? Int { self.tell(tr("No problems found"), tr("All {} in “{}” can be read and match their checksums.", count(n, "file"), (a as NSString).lastPathComponent)) }
        }
    }
    func addToArchive(_ paths: [String], _ p: Panel, move: Bool = false) {
        if paths.contains(where: { $0.hasPrefix(Location.servers) }) { onServer(); return }
        let l = p.location, what = paths.count == 1 ? tr("“{}”", (paths[0] as NSString).lastPathComponent) : count(paths.count, "item")
        if move { tell(tr("Copy the files instead"), tr("To keep your originals safe, files are copied into archives (F5), not moved.")); return }
        Sheet.show(on: window, tr("Add {} to “{}”?", what, (l.path as NSString).lastPathComponent), tr("Entries with the same name are replaced."), buttons: [tr("Add"), tr("Cancel")], symbol: "archivebox") {
            if $0 == 0 { self.modify(l.path, ["action": "add", "sources": paths, "inner": l.inner ?? ""], tr("Add {} to archive", what)) }
        }
    }
    private func modify(_ path: String, _ edit: JSON, _ title: String) {
        var args: JSON = ["path": path, "edit": edit, "level": settings.archiveLevel]
        args["password"] = passwords[path]
        OperationManager.shared.run(title, "modify_archive", args, window: window, retry: { self.withPassword(path, $0) { self.modify(path, edit, title) } }) { _ in self.refresh() }
    }
}

/// The two panels, with room for buttons between them.
final class PanelSplit: NSSplitView {
    var gap: CGFloat = 1
    override var dividerThickness: CGFloat { gap }
    /// The buttons on the divider. A split view takes every click there for
    /// itself, so they are asked first; between them it is still dragged.
    weak var bar: NSView?
    override func hitTest(_ p: NSPoint) -> NSView? {
        if let bar, !isHidden, let v = bar.hitTest(convert(p, from: superview)) { return v }
        return super.hitTest(p)
    }
}

/// Files taken out of archives for viewing. Removed when the app quits.
@MainActor
enum Temp {
    private static let root = (NSTemporaryDirectory() as NSString).appendingPathComponent("Bifold-\(UUID().uuidString)")
    static func folder() -> String {
        let d = (root as NSString).appendingPathComponent(UUID().uuidString)
        try? FileManager.default.createDirectory(atPath: d, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        return d
    }
    static func clean() { try? FileManager.default.removeItem(atPath: root) }
}

enum External {
    /// Split like a shell would, but without one: nothing in a file name can
    /// ever be taken for a command.
    static func arguments(_ template: String, path: String, panel: String) -> [String] {
        var out: [String] = [], word = "", quoted = false, any = false
        for c in template {
            if c == "\"" { (quoted, any) = (!quoted, true) } else if c == " ", !quoted {
                if any || !word.isEmpty { out.append(word) }
                (word, any) = ("", false)
            } else { word.append(c) }
        }
        if any || !word.isEmpty { out.append(word) }
        return out.map { w in
            var r = "", rest = Substring(w)
            while let i = rest.firstIndex(of: "%") {
                r += rest[..<i]
                let token = rest[i...].prefix(2)
                r += ["%1": path, "%P": panel, "%N": (path as NSString).lastPathComponent, "%%": "%"][String(token)] ?? String(token)
                rest = rest[i...].dropFirst(2)
            }
            return r + rest
        }
    }
    static func run(_ a: Association, _ path: String, panel: String) throws {
        let program = (a.program as NSString).expandingTildeInPath
        guard FileManager.default.fileExists(atPath: program) else { throw EngineError(message: tr("“{}” does not exist. You can change it in Settings.", program)) }
        if program.hasSuffix(".app") {
            let c = NSWorkspace.OpenConfiguration()
            let url = URL(fileURLWithPath: program)
            if a.arguments.trimmingCharacters(in: .whitespaces) == "%1" || a.arguments.isEmpty {
                NSWorkspace.shared.open([URL(fileURLWithPath: path)], withApplicationAt: url, configuration: c)
            } else {
                c.arguments = arguments(a.arguments, path: path, panel: panel)
                c.createsNewApplicationInstance = true
                NSWorkspace.shared.openApplication(at: url, configuration: c)
            }
            return
        }
        let p = Process()
        p.executableURL = URL(fileURLWithPath: program)
        p.arguments = arguments(a.arguments, path: path, panel: panel)
        p.currentDirectoryURL = URL(fileURLWithPath: (path as NSString).deletingLastPathComponent)
        try p.run()
    }
}

@MainActor
enum SelectSheet {
    static func show(_ p: Panel, on: Bool) {
        let ext = p.cursorRow?.ext ?? ""
        let pattern = field(ext.isEmpty ? "*" : "*.\(ext)")
        let mode = popup([("wildcard", tr("Wildcards")), ("contains", tr("Contains text")), ("regex", tr("Regular expression"))], "wildcard")
        let kind = popup([("all", tr("Files and folders")), ("files", tr("Files only")), ("dirs", tr("Folders only"))], "files")
        let min = field("", tr("any"), width: 80), max = field("", tr("any"), width: 80), days = field("", tr("any"), width: 80)
        let f = form([(tr("Name:"), pattern), (tr("Match by:"), mode), (tr("Select:"), kind), (tr("Size in KB:"), stack([min, label(tr("to")), max, NSView()])), (tr("Changed in the last:"), stack([days, label(tr("days")), NSView()]))])
        Sheet.show(on: p.main.window, on ? tr("Select Group") : tr("Deselect Group"), tr("Separate alternatives with “;”. Add exceptions after “|”, as in *.jpg;*.png|draft*"), content: f, buttons: [on ? tr("Select") : tr("Deselect"), tr("Cancel")], width: 520, focus: pattern) {
            guard $0 == 0 else { return }
            var c: JSON = ["pattern": pattern.stringValue, "mode": mode.value]
            c["min_size"] = Int(min.stringValue).map { $0 * 1000 }
            c["max_size"] = Int(max.stringValue).map { $0 * 1000 }
            c["after"] = Int(days.stringValue).map { Int(Date().timeIntervalSince1970) - $0 * 86400 }
            if kind.value == "files" { c["dirs"] = false } else if kind.value == "dirs" { c["files"] = false }
            do {
                try p.listing?.call("select", ["criteria": c, "on": on])
                p.marksChanged()
            } catch { Sheet.error(on: p.main.window, tr("The selection was not changed"), error) }
        }
    }
}

@MainActor
enum PackSheet {
    static let formats = [("zip", "ZIP", "zip"), ("seven_z", "7z", "7z"), ("tar_gz", "TAR.GZ", "tar.gz"), ("tar_xz", "TAR.XZ", "tar.xz"), ("tar_bz2", "TAR.BZ2", "tar.bz2"), ("tar", "TAR", "tar"),
                          ("gz", tr("GZIP (one file)"), "gz"), ("xz", tr("XZ (one file)"), "xz"), ("bz2", tr("BZIP2 (one file)"), "bz2")]
    static func show(_ m: MainWindow, _ paths: [String], to dir: String) {
        let first = (paths[0] as NSString).lastPathComponent
        let stem = paths.count == 1 ? (first as NSString).deletingPathExtension : ((paths[0] as NSString).deletingLastPathComponent as NSString).lastPathComponent
        let name = field(stem.isEmpty ? tr("Archive") : stem), folder = field(dir)
        let format = popup(formats.map { ($0.0, $0.1) }, settings.archiveFormat)
        let level = popup([("0", tr("None (store)")), ("1", tr("Fastest")), ("6", tr("Normal")), ("9", tr("Smallest"))], "\(settings.archiveLevel)")
        let pw = NSSecureTextField(), again = NSSecureTextField()
        pw.placeholderString = tr("ZIP and 7z only")
        let f = form([(tr("Name:"), name), (tr("In folder:"), folder), (tr("Format:"), format), (tr("Compression:"), level), (tr("Password:"), pw), (tr("Repeat password:"), again)])
        for v in [pw, again] { v.widthAnchor.constraint(greaterThanOrEqualToConstant: 200).isActive = true }
        Sheet.show(on: m.window, tr("Create Archive"), tr("{} will be added.", count(paths.count, "item")), content: f, buttons: [tr("Create"), tr("Cancel")], width: 520, focus: name) {
            guard $0 == 0 else { return }
            guard pw.stringValue == again.stringValue else { m.tell(tr("The passwords do not match"), tr("The archive was not created.")); return }
            let x = formats[format.indexOfSelectedItem]
            Store.shared.update(notify: false) { ($0.archiveFormat, $0.archiveLevel) = (x.0, Int(level.value) ?? 6) }
            // Single-file formats keep the whole name: log.txt → log.txt.gz
            let base = ["gz", "xz", "bz2"].contains(x.0) && name.stringValue == stem ? first : name.stringValue
            let out = ((folder.stringValue as NSString).expandingTildeInPath as NSString).appendingPathComponent("\(base).\(x.2)")
            var r: JSON = ["sources": paths, "output": out, "format": x.0, "level": Int(level.value) ?? 6]
            if !pw.stringValue.isEmpty { r["password"] = pw.stringValue }
            start(m, r, out)
        }
    }
    private static func start(_ m: MainWindow, _ r: JSON, _ out: String) {
        let name = (out as NSString).lastPathComponent
        guard FileManager.default.fileExists(atPath: out), r["overwrite"] == nil else { return m.job(tr("Create “{}”", name), "create_archive", ["request": r]) }
        Sheet.show(on: m.window, tr("“{}” already exists", name), tr("Do you want to replace it with the new archive?"), buttons: [tr("Replace"), tr("Cancel")], destructive: true) {
            if $0 == 0 { start(m, r.merging(["overwrite": true]) { $1 }, out) }
        }
    }
}

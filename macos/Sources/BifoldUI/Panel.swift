import AppKit
import Quartz

@MainActor
final class Tab {
    var location: Location
    var listing: Listing?
    var cursor: String?
    var back: [Location] = [], forward: [Location] = []
    var sort = settings.sortKey, descending = settings.sortDescending
    var filter = ""
    var dirSizes: [String: Int64] = [:]
    /// A locked tab stays open and on its folder.
    var locked = false
    init(_ l: Location) { location = l }
}

@MainActor
final class Panel: NSViewController, NSTableViewDataSource, NSTableViewDelegate, NSSearchFieldDelegate, FileTableOwner {
    private(set) var tabs: [Tab]
    private(set) var activeTab = 0
    unowned let main: MainWindow
    let table = FileTable()
    private let scroll = NSScrollView()
    let tabBar = TabBar()
    let pathBar = PathBar()
    private let status = label("", size: 11, color: .secondaryLabelColor)
    private let space = label("", size: 11, color: .tertiaryLabelColor)
    private let filterField = NSSearchField()
    private let message = label("", color: .secondaryLabelColor, wrap: true)
    private let spinner = NSProgressIndicator()
    private var token = 0
    private var watcher: DispatchSourceFileSystemObject?
    private var watched: Location?
    private var reloadPending = false, loading = false
    private var typing = "", typedAt = Date.distantPast
    private var settingColumns = false

    var tab: Tab { tabs[activeTab] }
    var listing: Listing? { tab.listing }
    var location: Location { tab.location }
    var isActive: Bool { main.active === self }

    init(_ s: PanelState, main: MainWindow) {
        tabs = s.tabs.isEmpty ? [Tab(Location(NSHomeDirectory()))] : s.tabs.map(Tab.init)
        activeTab = min(max(0, s.active), tabs.count - 1)
        for i in s.locked ?? [] where tabs.indices.contains(i) { tabs[i].locked = true }
        self.main = main
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { nil }
    var state: PanelState { PanelState(tabs: tabs.map(\.location.lasting), active: activeTab, locked: tabs.indices.filter { tabs[$0].locked }) }

    // MARK: View

    override func loadView() {
        table.owner = self
        table.dataSource = self
        table.delegate = self
        table.style = .plain
        table.backgroundColor = .controlBackgroundColor
        table.intercellSpacing = .init(width: 4, height: 0)
        table.columnAutoresizingStyle = .noColumnAutoresizing
        table.allowsMultipleSelection = false
        table.registerForDraggedTypes([.fileURL])
        table.setAccessibilityLabel(tr("Files"))
        table.headerView?.menu = NSMenu()
        table.headerView?.menu?.delegate = self
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true

        tabBar.select = { [weak self] in self?.focus(); self?.showTab($0) }
        tabBar.close = { [weak self] in self?.closeTab($0) }
        tabBar.lock = { [weak self] in self?.toggleLock($0) }
        tabBar.add = { [weak self] in self?.focus(); self?.newTab() }
        pathBar.go = { [weak self] in self?.focus(); self?.go($0) }
        pathBar.typed = { [weak self] in self?.focus(); self?.goTyped($0) }
        pathBar.cancelled = { [weak self] in self?.focus() }
        pathBar.showPlaces = { [weak self] in self?.showPlaces($0) }

        filterField.placeholderString = tr("Filter: text or *.jpg;*.png")
        filterField.controlSize = .small
        filterField.font = .systemFont(ofSize: 11)
        filterField.isHidden = true
        filterField.delegate = self
        filterField.sendsSearchStringImmediately = true
        filterField.widthAnchor.constraint(equalToConstant: 220).isActive = true
        let bottom = NSView()
        let gap = NSView()
        gap.setContentHuggingPriority(.init(1), for: .horizontal)
        space.setContentCompressionResistancePriority(.init(200), for: .horizontal)
        bottom.fill(stack([status, filterField, gap, space], spacing: 10), .init(top: 4, left: 12, bottom: 4, right: 12))
        bottom.heightAnchor.constraint(equalToConstant: 28).isActive = true

        let line = NSBox()
        line.boxType = .separator
        let all = stack([tabBar, pathBar, scroll, line, bottom], .vertical, spacing: 0)
        for v in [tabBar, pathBar, scroll, line, bottom] as [NSView] { v.widthAnchor.constraint(equalTo: all.widthAnchor).isActive = true }
        view = NSView()
        view.fill(all)
        message.alignment = .center
        spinner.style = .spinning
        spinner.controlSize = .small
        spinner.isDisplayedWhenStopped = false
        for v in [message, spinner] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(v)
            v.centerXAnchor.constraint(equalTo: scroll.centerXAnchor).isActive = true
            v.centerYAnchor.constraint(equalTo: scroll.centerYAnchor).isActive = true
        }
        message.widthAnchor.constraint(lessThanOrEqualTo: view.widthAnchor, constant: -60).isActive = true
        view.widthAnchor.constraint(greaterThanOrEqualToConstant: 260).isActive = true
        applySettings()
        reloadTabs()
        load(location)
    }

    func applySettings() {
        settingColumns = true
        table.tableColumns.forEach(table.removeTableColumn)
        for c in settings.columns where c.visible {
            let t = NSTableColumn(identifier: .init(c.id))
            t.title = tr(Column.titles[c.id] ?? c.id)
            t.width = c.width
            t.minWidth = 44
            if c.id == "name" { t.resizingMask = [] } // takes whatever room the others leave
            t.headerCell.alignment = c.id == "size" ? .right : .left
            t.sortDescriptorPrototype = NSSortDescriptor(key: c.id, ascending: c.id == "name" || c.id == "ext")
            table.addTableColumn(t)
        }
        settingColumns = false
        fitColumns()
        table.backgroundColor = Look.now.shown?.back ?? .controlBackgroundColor
        table.rowHeight = max(settings.rowHeight, settings.fontSize + 7)
        showSort()
        applyFilter()
        updateActive()
    }
    private func showSort() {
        for c in table.tableColumns {
            table.setIndicatorImage(c.identifier.rawValue == tab.sort ? NSImage(named: tab.descending ? "NSDescendingSortIndicator" : "NSAscendingSortIndicator") : nil, in: c)
        }
    }
    func updateActive() {
        pathBar.focused = isActive
        reloadTabs()
        table.redrawRows()
    }
    func focus() { main.window.makeFirstResponder(table) }

    // MARK: Loading

    func go(_ l: Location, select: String? = nil) {
        if l != location {
            if tab.locked { return openBeside(l, select: select) }
            tab.back.append(location)
            if tab.back.count > 100 { tab.back.removeFirst() }
            tab.forward = []
        }
        load(l, select: select)
    }
    /// What a locked tab does instead of leaving its folder.
    private func openBeside(_ l: Location, select: String?) {
        if let i = tabs.firstIndex(where: { $0.location == l }) {
            if select != nil { tabs[i].cursor = select }
            return showTab(i)
        }
        let t = Tab(l)
        t.cursor = select
        tabs.insert(t, at: activeTab + 1)
        showTab(activeTab + 1)
    }
    func goBack() {
        if tab.locked, let l = tab.back.last { return openBeside(l, select: nil) }
        guard let l = tab.back.popLast() else { return NSSound.beep() }
        tab.forward.append(location)
        load(l, select: location.parent?.0 == l ? location.parent?.1 : nil)
    }
    func goForward() {
        if tab.locked, let l = tab.forward.last { return openBeside(l, select: nil) }
        guard let l = tab.forward.popLast() else { return NSSound.beep() }
        tab.back.append(location)
        load(l)
    }
    func goUp() { if let (l, name) = location.parent { go(l, select: name) } }
    func goTyped(_ s: String) {
        let typed = s.trimmingCharacters(in: .whitespaces)
        if typed.hasPrefix(Location.servers) || location.isRemote && !typed.hasPrefix("/") && !typed.hasPrefix("~") {
            let parts = typed.hasPrefix(Location.servers) ? String(typed.dropFirst(Location.servers.count)) : location.child(typed).path.dropFirst(Location.servers.count).description
            return go(Location(Location.servers + parts.split(separator: "/").joined(separator: "/")))
        }
        var p = (typed as NSString).expandingTildeInPath
        if !p.hasPrefix("/") { p = (location.path as NSString).appendingPathComponent(p) }
        p = (p as NSString).standardizingPath
        // The path may lead into an archive: find the part that is a real file.
        var real = p, inner: [String] = []
        while !FileManager.default.fileExists(atPath: real), real != "/" {
            inner.insert((real as NSString).lastPathComponent, at: 0)
            real = (real as NSString).deletingLastPathComponent
        }
        var dir: ObjCBool = false
        FileManager.default.fileExists(atPath: real, isDirectory: &dir)
        if dir.boolValue, inner.isEmpty { return go(Location(real)) }
        if !dir.boolValue, isArchive(real, byContent: false) { return go(Location(real, inner: inner.joined(separator: "/"))) }
        if !dir.boolValue, inner.isEmpty { return go(Location((real as NSString).deletingLastPathComponent), select: (real as NSString).lastPathComponent) }
        Sheet.error(on: main.window, tr("Folder not found"), EngineError(message: tr("There is no folder at “{}”.", p)))
    }

    /// Reads on a background queue, so a slow disk or server never blocks the app.
    private func load(_ l: Location, select: String? = nil, keepMarks: Bool = false, then: (() -> Void)? = nil) {
        token += 1
        let (t, target) = (token, tab)
        let fresh = l == watched ? nil : watcher(for: l)
        loading = true
        let password = main.passwords[l.path]
        let marks = keepMarks ? target.listing?.selected ?? [] : []
        let sizes = keepMarks ? target.dirSizes : [:]
        let args = arrangement(target, filter: keepMarks ? target.filter : "")
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { MainActor.assumeIsolated { if self.token == t { self.spinner.startAnimation(nil) } } }
        DispatchQueue.global(qos: .userInitiated).async {
            let r = Result { () throws -> Listing in
                if l.isRemote { try Servers.prepare() }
                let n = try Listing(l, password: password)
                try n.call("sort", args.sort)
                try n.call("filter", args.filter)
                if !marks.isEmpty { try n.call("select_names", ["names": marks]) }
                for (name, size) in sizes { try n.call("set_size", ["name": name, "size": size]) }
                return n
            }
            DispatchQueue.main.async { MainActor.assumeIsolated {
                guard self.token == t else {
                    fresh?.cancel()
                    return
                }
                self.token += 1
                self.loading = false
                self.spinner.stopAnimation(nil)
                switch r {
                case .success(let n):
                    if l != self.watched {
                        self.watcher?.cancel()
                        (self.watcher, self.watched) = (fresh, l)
                    } else { fresh?.cancel() }
                    self.show(n, l, target, select, keepMarks)
                case .failure(let e):
                    fresh?.cancel()
                    self.failed(e as? EngineError ?? EngineError(message: "\(e)"), l, select, keepMarks)
                }
                then?()
            } }
        }
    }
    private func arrangement(_ t: Tab, filter: String) -> (sort: JSON, filter: JSON) {
        (["key": t.sort, "descending": t.descending], ["criteria": criteria(filter), "show_hidden": settings.showHidden])
    }
    private func show(_ n: Listing, _ l: Location, _ target: Tab, _ select: String?, _ reload: Bool) {
        let old = table.selectedRow
        let name = select ?? (reload ? cursorRow?.name : nil)
        let top = scroll.contentView.bounds.origin
        (target.listing, target.location) = (n, l)
        if !reload {
            (target.filter, target.dirSizes) = ("", [:])
            closeFilter()
        }
        message.stringValue = n.count <= 1 && target.filter.isEmpty ? (l.found != nil ? tr("None of the files found is left here") : n.count == 0 ? tr("This folder is empty") : "") : ""
        pathBar.set(l)
        table.reloadData()
        showSort()
        let row = name.flatMap(n.find) ?? (reload ? min(max(old, 0), n.count - 1) : 0)
        if reload { table.scroll(top) }
        if n.count > 0 {
            table.selectRowIndexes([row], byExtendingSelection: false)
            if !reload || select != nil { table.scrollRowToVisible(row) }
        }
        reloadTabs()
        cursorMoved()
        updateStatus()
        main.panelChanged(self)
    }
    private func failed(_ e: EngineError, _ l: Location, _ select: String?, _ reload: Bool) {
        if e.needsPassword {
            Sheet.prompt(on: main.window, tr("Password for “{}”", (l.path as NSString).lastPathComponent), e.kind == "wrong_password" ? e.message : "", secure: true, button: tr("Open")) {
                self.main.passwords[l.path] = $0
                self.load(l, select: select)
            }
            return
        }
        if e.admin, l.isLocal, !reload, tab.listing != nil {
            return main.offerAdmin(tr("“{}” may only be opened by an administrator", l.name), tr("If you continue, Bifold may read such folders until you end administrator access or have not used it for five minutes.")) { [weak self] in self?.load(l, select: select) }
        }
        // The folder went away underneath us: move to the nearest one left.
        if reload || tab.listing == nil {
            if e.kind == "not_found", !tab.locked, !l.isRemote, let (p, _) = l.parent { return load(p) }
            tab.location = l
            pathBar.set(l)
            message.stringValue = e.admin ? tr("Only an administrator may read this folder.\nChoose Tools › Administrator Access to open it.") : e.kind == "permission_denied"
                && !l.isRemote ? tr("Bifold is not allowed to read this folder.\nYou can allow it in System Settings › Privacy & Security › Files and Folders or Full Disk Access.") : e.message
            tab.listing = nil
            table.reloadData()
            return
        }
        Sheet.error(on: main.window, tr("“{}” could not be opened", l.name), e)
    }
    func reload(select: String? = nil, then: (() -> Void)? = nil) { load(location, select: select, keepMarks: true, then: then) }

    /// The kernel tells us about changes; nothing is polled. Watching starts
    /// before a folder is read, so nothing that changes meanwhile is missed.
    private func watcher(for l: Location) -> DispatchSourceFileSystemObject? {
        guard l.isFolder else { return nil }
        let fd = open(l.path, O_EVTONLY)
        guard fd >= 0 else { return nil }
        let w = DispatchSource.makeFileSystemObjectSource(fileDescriptor: fd, eventMask: [.write, .rename, .delete, .attrib], queue: .main)
        w.setEventHandler { [weak self, weak w] in MainActor.assumeIsolated {
            // The folder itself went away or moved: look at the path afresh.
            if let w, !w.data.isDisjoint(with: [.rename, .delete]) { self?.watched = nil }
            self?.reloadSoon()
        } }
        w.setCancelHandler { close(fd) }
        w.resume()
        return w
    }
    private func reloadSoon() {
        guard !reloadPending else { return }
        reloadPending = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { MainActor.assumeIsolated {
            self.reloadPending = false
            // Never interrupt a rename, or a folder that is still being read.
            if self.renaming || self.loading { self.reloadSoon() } else { self.reload() }
        } }
    }

    // MARK: Status

    func updateStatus() {
        guard let s = listing?.stats else { return status.stringValue = "" }
        var t: String
        if s.selFiles + s.selDirs > 0 {
            t = tr("{} of {} selected · {}", number(s.selFiles + s.selDirs), count(s.files + s.dirs, "item"), bytes(s.selBytes))
            status.textColor = .controlAccentColor
        } else {
            t = [s.dirs > 0 ? count(s.dirs, "folder") : nil, count(s.files, "file"), bytes(s.bytes)].compactMap { $0 }.joined(separator: " · ")
            status.textColor = .secondaryLabelColor
        }
        if !tab.filter.isEmpty { t += " · " + "filtered" }
        status.stringValue = t
        guard !location.isRemote else { return space.stringValue = "" }
        let here = location, url = URL(fileURLWithPath: location.path)
        DispatchQueue.global(qos: .utility).async {
            let v = try? url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey, .volumeAvailableCapacityKey])
            let free = v?.volumeAvailableCapacityForImportantUsage.flatMap { $0 > 0 ? $0 : nil } ?? v?.volumeAvailableCapacity.map(Int64.init)
            DispatchQueue.main.async { MainActor.assumeIsolated { if self.location == here { self.space.stringValue = free.map { tr("{} free", bytes($0)) } ?? "" } } }
        }
    }

    // MARK: Table

    func numberOfRows(in _: NSTableView) -> Int { listing?.count ?? 0 }
    func tableView(_: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        let v = FileRowView()
        v.update(table, row)
        return v
    }
    func tableView(_ t: NSTableView, viewFor c: NSTableColumn?, row: Int) -> NSView? {
        guard let c, let r = listing?[row] else { return nil }
        let id = c.identifier.rawValue
        let v = t.makeView(withIdentifier: c.identifier, owner: nil) as? FileCell ?? FileCell(id: c.identifier, withIcon: id == "name", right: id == "size")
        let s: String = switch id {
        case "name": r.isParent ? tr("Enclosing Folder") : (r.isDisguised ? Disguise.of(r.ownName).shown : r.ownName) + (r.name.contains("/") ? "  —  " + (r.name as NSString).deletingLastPathComponent : "")
        case "ext": r.ext
        case "size": r.isParent ? "" : r.sizeKnown ? bytes(r.size) : "–"
        case "modified": r.isParent ? "" : date(r.mtime)
        case "created": r.isParent ? "" : date(r.btime)
        default: r.isParent ? "" : permissions(r.mode)
        }
        v.set(s, icon: id == "name" ? Icons.icon(for: r, in: location) : nil, link: id == "name" && r.isLink, dim: r.isHidden || r.isParent, secondary: id != "name", size: settings.fontSize,
              warning: id == "name" && r.isDisguised ? tr("Misleading name") + "\n" + Disguise.of(r.ownName).reasons.joined(separator: "\n") : nil,
              marked: r.selected, cursor: row == table.selectedRow, active: isActive)
        if id == "name" { v.setAccessibilityLabel((r.selected ? tr("Selected: {}", s) : s) + (r.isDisguised ? ", " + tr("Misleading name") : "")) }
        return v
    }
    func tableView(_: NSTableView, didClick c: NSTableColumn) {
        let id = c.identifier.rawValue
        tab.descending = tab.sort == id ? !tab.descending : !(id == "name" || id == "ext")
        tab.sort = id
        Store.shared.update(notify: false) { ($0.sortKey, $0.sortDescending) = (tab.sort, tab.descending) }
        let name = cursorRow?.name
        _ = try? listing?.call("sort", arrangement(tab, filter: "").sort)
        table.reloadData()
        showSort()
        name.flatMap { listing?.find($0) }.map(table.moveCursor)
    }
    func tableViewColumnDidResize(_: Notification) {
        guard !settingColumns else { return }
        fitColumns()
        saveColumns()
    }
    override func viewDidLayout() {
        super.viewDidLayout()
        fitColumns()
    }
    private func fitColumns() {
        guard !settingColumns, scroll.contentSize.width > 0, let name = table.tableColumns.first(where: { $0.identifier.rawValue == "name" }) else { return }
        let others = table.tableColumns.reduce(0) { $0 + ($1 === name ? 0 : $1.width) + table.intercellSpacing.width }
        settingColumns = true
        name.width = max(140, scroll.contentSize.width - others)
        settingColumns = false
    }
    func tableViewColumnDidMove(_: Notification) { saveColumns() }
    private func saveColumns() {
        guard !settingColumns, view.window != nil else { return }
        Store.shared.update(notify: false) { s in
            let shown = table.tableColumns.map { Column(id: $0.identifier.rawValue, width: $0.width, visible: true) }
            s.columns = shown + s.columns.filter { c in !shown.contains { $0.id == c.id } }
        }
    }
    var cursorRow: Row? { listing?[table.selectedRow] }

    /// What an operation applies to: the marked items, else the one under the cursor.
    var targets: [String] {
        let marked = listing?.selected ?? []
        if !marked.isEmpty { return marked }
        return cursorRow.flatMap { $0.isParent ? nil : [$0.name] } ?? []
    }
    var targetPaths: [String] { !location.isLocal ? [] : targets.map { location.child($0).path } }
    func targetURLs() -> [URL] { targetPaths.map { URL(fileURLWithPath: $0) } }

    // MARK: FileTableOwner

    func tableGotFocus() { main.activate(self) }
    func cursorMoved() {
        tab.cursor = cursorRow?.name
        table.enumerateAvailableRowViews { v, row in
            (v as? FileRowView)?.update(self.table, row)
            v.needsDisplay = true
        }
        table.updatePreview()
        main.updatePreview(self)
    }
    func marksChanged() {
        table.redrawRows()
        updateStatus()
        table.updatePreview()
    }
    func openCursorItem() { main.run(.openItem) }
    func perform(_ c: Command) -> Bool { main.run(c) }
    func perform(_ a: Addon) { main.run(a) }

    /// Typing jumps to the next name that starts with the text.
    func typed(_ s: String) {
        if s.isEmpty {
            typing = ""
            if !filterField.isHidden { clearFilter() }
            return
        }
        typing = Date().timeIntervalSince(typedAt) > 1 ? s : typing + s
        typedAt = Date()
        if let r = (try? listing?.call("find_prefix", ["prefix": typing, "from": max(0, table.selectedRow)])) as? Int { table.moveCursor(to: r) } else { NSSound.beep() }
    }

    // MARK: Drag and drop

    func dropFolder(_ row: Int?) -> String? {
        guard !location.isArchive, !location.isServerList else { return nil }
        if let row, let r = listing?[row], r.isDir { return r.isParent ? location.parent?.0.path : location.child(r.name).path }
        return location.found == nil ? location.path : nil
    }
    func tableView(_ t: NSTableView, validateDrop i: NSDraggingInfo, proposedRow row: Int, proposedDropOperation o: NSTableView.DropOperation) -> NSDragOperation {
        let onFolder = o == .on && listing?[row]?.isDir == true
        t.setDropRow(onFolder ? row : -1, dropOperation: .on)
        if location.isArchive { return .copy }
        guard let dest = dropFolder(onFolder ? row : nil) else { return [] }
        let urls = i.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        if urls.isEmpty || urls.contains(where: { $0.path == dest || ($0.path as NSString).deletingLastPathComponent == dest && !i.draggingSourceOperationMask.isSubset(of: .copy) }) { return [] }
        return isMove(i, urls, dest) ? .move : .copy
    }
    /// Finder's rule: move within a volume, copy between volumes, ⌥ copies, ⌘ moves.
    private func isMove(_ i: NSDraggingInfo, _ urls: [URL], _ dest: String) -> Bool {
        let m = i.draggingSourceOperationMask
        if !m.contains(.move) && !m.contains(.generic) { return false }
        if !m.contains(.copy) { return true }
        func volume(_ u: URL) -> NSObject? { (try? u.resourceValues(forKeys: [.volumeIdentifierKey]))?.volumeIdentifier as? NSObject }
        return urls.first.flatMap(volume) == volume(URL(fileURLWithPath: dest))
    }
    func tableView(_: NSTableView, acceptDrop i: NSDraggingInfo, row: Int, dropOperation _: NSTableView.DropOperation) -> Bool {
        let urls = i.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        let on = row >= 0 ? row : nil
        drop(urls, on: on, move: !location.isArchive && isMove(i, urls, dropFolder(on) ?? location.path))
        return true
    }
    func drop(_ urls: [URL], on row: Int?, move: Bool) {
        if location.isArchive { return main.addToArchive(urls.map(\.path), self) }
        guard let d = dropFolder(row) else {
            if location.found != nil { main.tell(tr("Open a folder first"), tr("These are search results from several folders, so it is not clear where the new item should go.")) }
            return
        }
        main.transfer(urls.map(\.path), to: d, move: move)
    }

    // MARK: Menus

    func menu(forRow row: Int) -> NSMenu {
        let m = NSMenu()
        let on: [Command?] = [.openItem, .openWith, .quickLook, .view, .edit, nil, .copy, .move, .rename, .trash, nil, .pack, .unpack, .checksums, .inspect, nil, .copyPath, .reveal, .properties]
        let empty: [Command?] = [.makeDir, .newFile, nil, .markAll, .refresh, nil, .terminal, .addFavourite]
        for c in row >= 0 ? on : empty { m.addItem(c.map(main.menuItem) ?? .separator()) }
        let own = Addon.active.map(main.menuItem)
        if own.isEmpty { return m }
        m.addItem(.separator())
        if own.count <= 6 { own.forEach(m.addItem) } else {
            let i = NSMenuItem(title: tr("Add-ons"), action: nil, keyEquivalent: ""), sub = NSMenu()
            own.forEach(sub.addItem)
            i.submenu = sub
            m.addItem(i)
        }
        return m
    }
    func showPlaces(_ from: NSView) {
        let m = NSMenu()
        m.autoenablesItems = false
        func add(_ title: String, _ path: String, key: String = "") {
            let i = NSMenuItem(title: title, action: #selector(openPlace), keyEquivalent: key)
            i.keyEquivalentModifierMask = []
            i.target = self
            i.representedObject = path
            let icon = path.hasPrefix(Location.servers) ? Command.connect.icon(16) ?? NSImage() : NSWorkspace.shared.icon(forFile: path)
            icon.size = .init(width: 16, height: 16)
            i.image = icon
            m.addItem(i)
        }
        m.addItem(.sectionHeader(title: tr("Volumes"), fallback: true))
        for u in FileManager.default.mountedVolumeURLs(includingResourceValuesForKeys: [.volumeNameKey], options: .skipHiddenVolumes) ?? [] {
            add((try? u.resourceValues(forKeys: [.volumeNameKey]))?.volumeName ?? u.lastPathComponent, u.path)
        }
        m.addItem(.sectionHeader(title: tr("Folders"), fallback: true))
        for (t, d) in [(tr("Home"), ""), (tr("Desktop"), "/Desktop"), (tr("Documents"), "/Documents"), (tr("Downloads"), "/Downloads")] { add(t, NSHomeDirectory() + d) }
        add(tr("Applications"), "/Applications")
        m.addItem(.sectionHeader(title: tr("Servers and Cloud"), fallback: true))
        for (t, d) in Servers.localClouds() { add(t, d) }
        for s in settings.servers { add(s, Location.servers + s) }
        m.addItem(ActionItem(Command.connect.title) { [weak self] in _ = self?.main.run(.connect) })
        m.addItem(.sectionHeader(title: tr("Favourites"), fallback: true))
        for (i, f) in settings.favourites.enumerated() { add((f as NSString).lastPathComponent, f, key: i < 9 ? "\(i + 1)" : "") }
        let here = settings.favourites.contains(location.path)
        let i = NSMenuItem(title: here ? tr("Remove This Folder") : tr("Add This Folder"), action: #selector(toggleFavourite), keyEquivalent: "")
        i.target = self
        i.isEnabled = !location.isArchive
        m.addItem(i)
        m.popUp(positioning: nil, at: .init(x: 0, y: from.bounds.height + 4), in: from)
    }
    @objc private func openPlace(_ i: NSMenuItem) {
        focus()
        (i.representedObject as? String).map(goToPlace)
    }
    /// The volume that the other panel is on opens that panel's folder, unless
    /// this one is already there. The engine has the same rule for the other apps.
    func goToPlace(_ path: String) {
        let volumes = (FileManager.default.mountedVolumeURLs(includingResourceValuesForKeys: nil, options: .skipHiddenVolumes) ?? []).map(\.path)
        let to = (self === main.left ? main.right : main.left).location
        let there = to.isArchive ? (to.path as NSString).deletingLastPathComponent : to.path
        let its = volumes.filter { $0 == "/" || there == $0 || there.hasPrefix($0 + "/") }.max { $0.count < $1.count }
        let same = path == its && !to.isRemote && !to.isServerList && !(there == location.path && location.isFolder)
        go(Location(same ? there : path))
    }
    @objc func toggleFavourite() {
        guard !location.isArchive else { return }
        let p = location.path
        Store.shared.update { s in if s.favourites.contains(p) { s.favourites.removeAll { $0 == p } } else { s.favourites.append(p) } }
    }

    // MARK: Filter

    func beginFilter() {
        filterField.isHidden = false
        filterField.stringValue = tab.filter
        main.window.makeFirstResponder(filterField)
    }
    private func closeFilter() {
        filterField.isHidden = true
        filterField.stringValue = ""
    }
    private func clearFilter() {
        tab.filter = ""
        closeFilter()
        applyFilter()
        focus()
    }
    func applyFilter() {
        let name = cursorRow?.name
        do { try listing?.call("filter", arrangement(tab, filter: tab.filter).filter) } catch { return }
        table.reloadData()
        table.selectRowIndexes([name.flatMap { listing?.find($0) } ?? 0], byExtendingSelection: false)
        updateStatus()
    }
    func setFilter(_ s: String) {
        tab.filter = s
        applyFilter()
    }
    func controlTextDidChange(_ n: Notification) { if n.object as? NSSearchField === filterField { setFilter(filterField.stringValue) } }
    func control(_ c: NSControl, textView _: NSTextView, doCommandBy s: Selector) -> Bool {
        let esc = s == #selector(NSResponder.cancelOperation(_:)), enter = s == #selector(NSResponder.insertNewline(_:))
        if c === filterField {
            if esc { clearFilter() } else if enter || s == #selector(NSResponder.moveDown(_:)) { focus() } else { return false }
            return true
        }
        if esc { renameTarget = nil }
        if esc || enter { focus() }
        return esc || enter
    }

    // MARK: Rename in place

    private var renameTarget: String?
    var renaming: Bool { renameTarget != nil }
    func beginRename() {
        guard let r = cursorRow, !r.isParent, let c = table.tableColumns.firstIndex(where: { $0.identifier.rawValue == "name" }),
              let f = (table.view(atColumn: c, row: table.selectedRow, makeIfNecessary: true) as? FileCell)?.textField else { return }
        renameTarget = r.name
        f.stringValue = r.ownName
        f.isEditable = true
        f.isBezeled = true
        f.drawsBackground = true
        f.delegate = self
        main.window.makeFirstResponder(f)
        let stem = r.isDir ? r.ownName : (r.ownName as NSString).deletingPathExtension
        f.currentEditor()?.selectedRange = NSRange(location: 0, length: (stem as NSString).length)
    }
    func controlTextDidEndEditing(_ n: Notification) {
        guard let f = n.object as? NSTextField, f !== filterField else { return }
        f.isEditable = false
        f.isBezeled = false
        f.drawsBackground = false
        let (old, new) = (renameTarget, f.stringValue)
        renameTarget = nil
        guard let old, !new.isEmpty, new != (old as NSString).lastPathComponent else { return table.redrawRows() }
        main.rename(old, to: new, in: self)
    }

    // MARK: Tabs

    private func reloadTabs() { tabBar.set(tabs, active: activeTab, focused: isActive) }
    func newTab(_ l: Location? = nil) {
        tabs.insert(Tab(l ?? location), at: activeTab + 1)
        showTab(activeTab + 1)
    }
    func closeTab(_ i: Int) {
        guard tabs.count > 1 else { return }
        if tabs[i].locked {
            main.tell(tr("This tab is locked"), tr("Unlock “{}” before you close it. Click its lock, or right-click the tab.", tabs[i].location.name))
            return
        }
        tabs.remove(at: i)
        showTab(i < activeTab ? activeTab - 1 : min(activeTab, tabs.count - 1))
    }
    func toggleLock(_ i: Int) {
        tabs[i].locked.toggle()
        reloadTabs()
        main.updateToolbar()
    }
    func cycleTab(_ by: Int) { showTab((activeTab + by + tabs.count) % tabs.count) }
    private func showTab(_ i: Int) {
        activeTab = i
        // The other panel may have the focus, when it sends a folder here.
        if isActive { focus() }
        reloadTabs()
        table.reloadData()
        closeFilter()
        load(tab.location, select: tab.cursor, keepMarks: tab.listing != nil)
    }
    /// Show other tabs in place of these.
    func restore(_ s: PanelState) {
        closeFilter()
        tabs = s.tabs.isEmpty ? [Tab(Location(NSHomeDirectory()))] : s.tabs.map(Tab.init)
        for i in s.locked ?? [] where tabs.indices.contains(i) { tabs[i].locked = true }
        showTab(min(max(0, s.active), tabs.count - 1))
    }
    /// Exchange everything the two panels show.
    func swap(with o: Panel) {
        (tabs, o.tabs) = (o.tabs, tabs)
        (activeTab, o.activeTab) = (o.activeTab, activeTab)
        for p in [self, o] {
            p.reloadTabs()
            p.load(p.tab.location, select: p.tab.cursor, keepMarks: true)
        }
    }
}

extension Panel: NSMenuDelegate {
    func menuNeedsUpdate(_ m: NSMenu) {
        m.removeAllItems()
        for c in settings.columns {
            let i = NSMenuItem(title: tr(Column.titles[c.id] ?? c.id), action: c.id == "name" ? nil : #selector(toggleColumn), keyEquivalent: "")
            i.target = self
            i.representedObject = c.id
            i.state = c.visible ? .on : .off
            m.addItem(i)
        }
    }
    @objc private func toggleColumn(_ i: NSMenuItem) {
        guard let id = i.representedObject as? String else { return }
        Store.shared.update { s in s.columns.firstIndex { $0.id == id }.map { s.columns[$0].visible.toggle() } }
    }
}
extension NSMenuItem {
    static func sectionHeader(title: String, fallback: Bool) -> NSMenuItem {
        if #available(macOS 14, *) { return .sectionHeader(title: title) }
        let i = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        i.isEnabled = false
        return i
    }
}
@MainActor func isArchive(_ path: String, byContent: Bool) -> Bool {
    ((try? Engine.call("archive_format", ["path": path, "by_content": byContent])) as? String) != nil
}

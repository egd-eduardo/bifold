// Drives the real windows with real key events, inside temporary folders only.
// Run with scripts/test-ui.sh. Pass a folder to also save pictures there.
import AppKit
import Quartz
@testable import BifoldUI

// As the app does: this program is its own helper in the tests.
Main.serve()

let fm = FileManager.default
let base = (NSTemporaryDirectory() as NSString).appendingPathComponent("bifold-ui-\(getpid())")
let touring = ProcessInfo.processInfo.environment["BIFOLD_TOUR"] != nil
let shots = CommandLine.arguments.dropFirst().first
setenv("BIFOLD_SETTINGS", base + "/settings.json", 1)
setenv("BIFOLD_LANGUAGE", "en", 0)

@MainActor
final class Test {
    var main: MainWindow!
    var failures = 0, passed = 0
    let l = base + "/left", r = base + "/right"

    func check(_ what: String, _ ok: Bool, _ detail: @autoclosure () -> String = "") {
        if ok { passed += 1 } else {
            failures += 1
            print("FAIL  \(what) \(detail())")
        }
    }
    func pump(_ s: Double) { wait(s) { false } }
    @discardableResult func wait(_ limit: Double = 8, _ f: () -> Bool) -> Bool {
        let end = Date().addingTimeInterval(limit)
        while !f() {
            if Date() > end { return false }
            autoreleasepool {
                if let e = NSApp.nextEvent(matching: .any, until: Date().addingTimeInterval(0.01), inMode: .default, dequeue: true) { NSApp.sendEvent(e) }
            }
        }
        return true
    }
    func idle() { wait { OperationManager.shared.active.isEmpty } ; pump(0.25) }
    func write(_ p: String, _ s: String) {
        try! fm.createDirectory(atPath: (p as NSString).deletingLastPathComponent, withIntermediateDirectories: true)
        try! s.write(toFile: p, atomically: true, encoding: .utf8)
    }
    func read(_ p: String) -> String? { try? String(contentsOfFile: p, encoding: .utf8) }
    func has(_ p: String) -> Bool { fm.fileExists(atPath: p) }

    func key(_ s: String, _ chars: String = "") {
        let k = Shortcut(s)!
        let codes: [String: UInt16] = ["return": 36, "tab": 48, "space": 49, "backspace": 51, "escape": 53, "left": 123, "right": 124, "down": 125, "up": 126, "home": 115, "end": 119, "insert": 114,
                                       "num+": 69, "num-": 78, "num*": 67, "f1": 122, "f2": 120, "f3": 99, "f4": 118, "f5": 96, "f6": 97, "f7": 98, "f8": 100, "f9": 101, "f10": 109, "j": 38, "p": 35]
        let c = chars.isEmpty ? (k.key.count == 1 ? k.key : "\u{f704}") : chars
        let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: k.flags, timestamp: 0, windowNumber: main.window.windowNumber, context: nil,
                                 characters: c, charactersIgnoringModifiers: c, isARepeat: false, keyCode: codes[k.key] ?? 200)!
        (main.window.firstResponder as? NSView)?.keyDown(with: e)
        pump(0.03)
    }
    func all<T: NSView>(_ t: T.Type, _ v: NSView?) -> [T] { (v?.subviews ?? []).flatMap { ($0 as? T).map { [$0] } ?? [] + all(t, $0) } }
    func field(_ i: Int = 0) -> NSTextField { all(NSTextField.self, Sheet.current?.window.contentView).filter(\.isEditable)[i] }
    func sheet(_ what: String) { check(what + ": sheet appears", wait(3) { Sheet.current != nil }) }
    func press(_ i: Int = 0) { Sheet.current?.end(i); pump(0.1) }
    func cursor(_ n: String) {
        let p = main.active!
        wait(3) { p.listing?.find(n) != nil }
        guard let i = p.listing?.find(n) else { return check("find \(n)", false, "in \(p.location.display)") }
        p.table.moveCursor(to: i)
    }
    func go(_ p: Panel, _ path: String) {
        p.go(Location(path))
        check("open \(path)", wait { p.location.path == path && p.listing != nil })
        pump(0.05)
    }
    func shot(_ name: String, _ w: NSWindow) {
        guard let shots else { return }
        pump(0.35)
        let v = w.contentView!.superview!
        for (mode, look) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] where mode == "light" || !touring {
            w.appearance = NSAppearance(named: look)
            pump(0.1)
            v.display()
            let b = v.bitmapImageRepForCachingDisplay(in: v.bounds)!
            v.cacheDisplay(in: v.bounds, to: b)
            try? b.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: "\(shots)/\(name)-\(mode).png"))
        }
        w.appearance = nil
    }

    func setUp() {
        for (p, s) in [("Notes.txt", "hello\nworld\n"), ("Report.md", "# Report\n\nText with words.\n"), ("photo.jpg", "not a picture"), ("data.json", "{\"a\": 1}\n"), ("old.log", "x\n"), (".hidden", "h"),
                       ("Projects/one.swift", "print(1)\n"), ("Projects/deep/two.swift", "needle\n"), ("Music/song.mp3", "la")] { write(l + "/" + p, s) }
        write(r + "/Notes.txt", "a different note\n")
        write(r + "/only-right.txt", "r")
        Engine.start()
        Store.shared.startHistory()
        Store.shared.update { ($0.left, $0.right) = (PanelState(tabs: [Location(l)]), PanelState(tabs: [Location(r)])) }
        main = MainWindow()
        main.window.setFrameAutosaveName("")
        main.window.setFrame(.init(x: 60, y: 60, width: 1240, height: 760), display: true)
        main.show()
        check("both panels load", wait { self.main.left.listing != nil && self.main.right.listing != nil })
    }

    /// Pictures for the README, taken in a folder prepared by the caller.
    func demo(_ dir: String) {
        Engine.start()
        Store.shared.update { ($0.left, $0.right) = (PanelState(tabs: [Location(dir + "/Projects"), Location(dir + "/Photos")]), PanelState(tabs: [Location(dir + "/Backup")])) }
        main = MainWindow()
        main.window.setFrameAutosaveName("")
        main.window.setFrame(.init(x: 60, y: 60, width: 1240, height: 720), display: true)
        main.show()
        wait { self.main.left.listing != nil && self.main.right.listing != nil }
        for n in ["Budget 2027.numbers", "Contract.pdf"] { if let i = main.left.listing?.find(n) { main.left.listing?.select(i, true) } }
        main.left.marksChanged()
        cursor("Notes.md")
        shot("panels", main.window)
        let c = SyncWindow(dir + "/Projects", dir + "/Backup", main); c.present(); wait { !c.changes.isEmpty }; shot("synchronise", c.window)
    }
    /// Asked for separately, because it uses the real Trash. Nothing stays there.
    func trash() {
        cursor("photo.jpg"); try! fm.moveItem(atPath: l + "/photo.jpg", toPath: l + "/bifold-ui-test-trash.txt")
        wait { self.main.left.listing?.find("bifold-ui-test-trash.txt") != nil }
        cursor("bifold-ui-test-trash.txt"); key("f8"); sheet("trash"); press(); idle()
let gone = Past.all().first
        check("F8 moves to the Trash", !has(l + "/bifold-ui-test-trash.txt") && gone?.result == tr("Completed"), gone?.problems.first ?? "")
        main.run(.undo); sheet("undo"); press(); idle()
        check("Undo takes it out of the Trash", read(l + "/bifold-ui-test-trash.txt") == "not a picture", Past.all().first?.problems.first ?? "")
    }

    /// Asked for separately: needs rclone, and runs an SFTP server on this Mac for as long as it takes.
    func servers(_ rclone: String) {
        let p = main.left!, root = base + "/server"
        write(root + "/docs/readme.txt", "from the server\n"); write(root + "/top.txt", "top")
        Servers.secret = { "only for these tests, not secret" }
        Servers.installed = []

        // First use: nothing is there yet, and a wrong download is refused.
        main.run(.connect); sheet("setup is offered"); shot("setup", Sheet.current!.window)
        write(base + "/fake.zip", "not rclone"); Servers.source = URL(fileURLWithPath: base + "/fake.zip")
        press(); check("a wrong download is refused", wait { Sheet.current?.window.accessibilityLabel() == tr("Connections could not be set up") }); press()
        check("nothing was installed", !has(Servers.folder + "/rclone-\(Servers.version)"))
        if let zip = ProcessInfo.processInfo.environment["BIFOLD_RCLONE_ZIP"] {
            // Packed for this test, so with a checksum of its own.
            (Servers.source, Servers.sha256) = (URL(fileURLWithPath: zip), ProcessInfo.processInfo.environment["BIFOLD_RCLONE_SHA256"] ?? "")
            main.run(.connect); sheet("setup is offered again"); press()
            check("the right download is installed", wait(20) { ConnectSheet.current != nil } && has(Servers.folder + "/rclone-\(Servers.version)/rclone"))
        } else {
            Servers.installed = [rclone]
            main.run(.connect); check("connect sheet", wait(20) { ConnectSheet.current != nil })
        }

        let s = Process(), port = 20000 + Int(getpid()) % 20000
        s.executableURL = URL(fileURLWithPath: rclone)
        s.arguments = ["serve", "sftp", "--config", "/dev/null", "--addr", "127.0.0.1:\(port)", "--user", "tester", "--pass", "test only", root]
        (s.standardOutput, s.standardError) = (FileHandle.nullDevice, FileHandle.nullDevice)
        try! s.run()
        defer { s.terminate() }
        pump(1)
        func fill(_ pass: String) { for (k, v) in [("name", "Office"), ("host", "127.0.0.1"), ("port", "\(port)"), ("user", "tester"), ("pass", pass)] { ConnectSheet.current?.set(k, v) } }
        for id in Service.all.map(\.id) { press(1); ConnectSheet.show(main, id); check("\(id) form", wait { ConnectSheet.current != nil }); shot("connect-\(id)", Sheet.current!.window) }
        press(1); ConnectSheet.show(main, "drive", values: ["name": "Mine"]); wait { ConnectSheet.current != nil }
        let title = { Sheet.current?.window.accessibilityLabel() }, google = base + "/client_secret_test.json", form = ConnectSheet.current!
        write(google, "{\"web\":{}}"); form.load(google); check("the wrong file from Google is refused", wait { title() == tr("The file could not be used") }); shot("google-wrong", Sheet.current!.window); press()
        write(google, "{\"installed\":{\"client_id\":\"12-test.apps.googleusercontent.com\",\"client_secret\":\"only-a-test\"}}"); form.load(google)
        let filled = { ConnectSheet.current === form && form.inputs["client_id"]?.stringValue == "12-test.apps.googleusercontent.com" && form.inputs["client_secret"]?.stringValue == "only-a-test" }
        check("Google's file fills in the form", wait { filled() }); shot("google", Sheet.current!.window)
        form.explain(); check("the steps at Google are shown", title() == tr("Your own client ID for Google Drive") && ConnectSheet.steps.allSatisfy { URL(string: $0.0)?.host == "console.cloud.google.com" }); shot("google-steps", Sheet.current!.window)
        press(1); check("and the form keeps what was filled in", filled())
        form.set("client_secret", ""); press(); check("half of the details is not enough", title() == tr("{} is missing", tr("Client secret"))); press()
        press(1); ConnectSheet.show(main, "webdav", values: ["url": "http://192.0.2.1/dav", "user": "u", "pass": "test only"]); wait { ConnectSheet.current != nil }
        press(); check("an unprotected password needs consent", Sheet.current?.window.accessibilityLabel() == tr("Send the password unprotected?")); shot("unprotected", Sheet.current!.window)
        press(); check("and the form comes back", ConnectSheet.current != nil)
        check("only then", !ConnectSheet.readable(["url": "https://a.example"]) && !ConnectSheet.readable(["url": "http://localhost:80/"]) && ConnectSheet.readable(["url": "HTTP://a.example"]) && ConnectSheet.readable(["url": "a.example/dav"]))
        press(1); ConnectSheet.show(main); wait { ConnectSheet.current != nil }
        press(); check("missing details are named", Sheet.current?.window.accessibilityLabel() == tr("{} is missing", tr("Server"))); press(); check("the form comes back", ConnectSheet.current != nil)
        fill("wrong"); press(); check("the server's key is shown", wait(15) { Sheet.current?.window.accessibilityLabel() == tr("Is this the right server?") }); shot("hostkey", Sheet.current!.window); press()
        check("a wrong password is refused", wait(20) { Sheet.current?.window.accessibilityLabel() == tr("“{}” could not be connected", "Office") }); press()
        fill("test only"); press(); wait(15) { Sheet.current?.window.accessibilityLabel() == tr("Is this the right server?") }; press()
        check("connected", wait(20) { p.location.path == "remote://Office" && p.listing?.find("docs") != nil }, p.location.path); idle()
        check("the connection is remembered", settings.servers == ["Office"]); shot("server", main.window)
        let conf = read(Servers.folder + "/connections.conf") ?? ""; check("sign-in details are encrypted", conf.contains("RCLONE_ENCRYPT") && !conf.contains("tester"))

        cursor("docs"); key("return"); check("folders open", wait { p.location.path == "remote://Office/docs" && p.listing?.find("readme.txt") != nil })
        cursor("readme.txt"); key("f5"); sheet("copy down"); press(); idle(); check("F5 copies to this Mac", read(r + "/readme.txt") == "from the server\n")
        check("a file from a server is marked as downloaded", getxattr(r + "/readme.txt", "com.apple.quarantine", nil, 0, 0, 0) > 0)
        cursor("readme.txt"); key("f3"); check("F3 shows a file on a server", wait { NSApp.windows.contains { $0.isVisible && $0.title.contains("readme.txt") } }); newest().close(); idle()
        p.focus(); cursor("readme.txt"); key("f4"); sheet("editing explains itself"); press()
        key("f7"); sheet("new folder"); field().stringValue = "new"; press(); idle(); check("F7 makes a folder", has(root + "/docs/new") && wait { p.listing?.find("new") != nil })
        main.rename("new", to: "newer", in: p); idle(); check("rename", has(root + "/docs/newer") && !has(root + "/docs/new"))
        main.right.focus(); go(main.right, l); main.right.focus(); cursor("Projects"); key("f5"); sheet("copy up"); press(); idle(); check("F5 copies a folder to the server", read(root + "/docs/Projects/deep/two.swift") == "needle\n")
        cursor("old.log"); key("f6"); sheet("move up"); press(); idle(); check("F6 moves to the server", has(root + "/docs/old.log") && !has(l + "/old.log"))
        p.focus(); wait { p.listing?.find("old.log") != nil }; cursor("old.log"); key("f8"); sheet("delete on a server"); shot("server-delete", Sheet.current!.window)
        check("says that it is permanent", Sheet.current!.window.accessibilityLabel()!.contains(tr("Permanently delete {}?", "").prefix(10).dropFirst())); press(1); check("cancel keeps it", has(root + "/docs/old.log"))
        key("f8"); sheet("delete again"); press(); idle(); check("delete on the server", !has(root + "/docs/old.log"))
        for c in [Command.find, .terminal, .properties, .pack, .checksums] { main.run(c); check("\(c) says no on a server", wait(2) { Sheet.current?.window.accessibilityLabel() == tr("Copy the items to this Mac first") }); press() }
        main.run(.up); wait { p.location.path == "remote://Office" }; main.run(.up); check("the list of servers", wait { p.location.isServerList && p.listing?.find("Office") != nil }); shot("servers", main.window)
        cursor("Office"); key("f8"); sheet("remove a connection"); press(); idle(); check("removed", settings.servers.isEmpty && wait { p.listing?.find("Office") == nil })
        check("nothing on the server was touched", has(root + "/top.txt") && has(root + "/docs/readme.txt"))
        key("home")
    }

    func run() {
        setUp()
        if ProcessInfo.processInfo.environment["BIFOLD_TEST_TRASH"] != nil { return trash() }
        if ProcessInfo.processInfo.environment["BIFOLD_FOUND"] != nil { foundChecks(); return adminChecks() }
        if ProcessInfo.processInfo.environment["BIFOLD_ADDONS"] != nil { return addonChecks() }
        if ProcessInfo.processInfo.environment["BIFOLD_PREVIEW"] != nil { paneChecks(); return previewChecks() }
        if let r = ProcessInfo.processInfo.environment["BIFOLD_RCLONE"] { return servers(r) }
        if ProcessInfo.processInfo.environment["BIFOLD_TIMING"] != nil {
            var k = kinfo_proc(), n = MemoryLayout<kinfo_proc>.stride, mib = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
            sysctl(&mib, 4, &k, &n, nil, 0)
            let t = k.kp_proc.p_starttime
            return print("both panels ready after \(Int((Date().timeIntervalSince1970 - Double(t.tv_sec) - Double(t.tv_usec) / 1e6) * 1000)) ms")
        }
        pump(0.3)
        shot("main", main.window)
        if let shots {
            // Every picture, enlarged, on a light and a dark ground.
            let all = ButtonBar.available, w = 11, cell: CGFloat = 80
            let sheet = NSImage(size: .init(width: cell * CGFloat(w), height: cell * 2 * ceil(CGFloat(all.count) / CGFloat(w))), flipped: true) { r in
                for (half, c) in [NSColor.windowBackgroundColor, NSColor(white: 0.14, alpha: 1)].enumerated() {
                    let top = r.height / 2 * CGFloat(half)
                    (half == 0 ? NSColor(white: 0.97, alpha: 1) : c).setFill()
                    NSRect(x: 0, y: top, width: r.width, height: r.height / 2).fill()
                    for (i, k) in all.enumerated() { k.icon(64)?.draw(in: .init(x: CGFloat(i % w) * cell + 8, y: top + CGFloat(i / w) * cell + 8, width: 64, height: 64), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil) }
                }
                return true
            }
            NSBitmapImageRep(data: sheet.tiffRepresentation!)?.representation(using: .png, properties: [:]).map { try? $0.write(to: URL(fileURLWithPath: shots + "/icons.png")) }
        }
        let p = main.left!, q = main.right!
        check("left panel has the focus", main.window.firstResponder === p.table)
        check("hidden files are not shown", p.listing?.find(".hidden") == nil)
        check("rows are there", (p.listing?.count ?? 0) == 8, "\(p.listing?.count ?? -1)")

        for c in p.table.tableColumns { check("column \(c.title) is wide enough", c.width >= (settings.columns.first { $0.id == c.identifier.rawValue }?.width ?? 0), "\(c.width)") }

        // Toolbar
        let bar = main.toolbar
        check("buttons are locked at first", settings.lockBars && !bar.menu(at: 0).items.first { $0.title.contains(tr("Remove {}", "").trimmingCharacters(in: .whitespaces)) }!.isEnabled && !bar.menu(at: nil).items.first { $0.title == tr("Add Button") }!.isEnabled)
        pick(bar.menu(at: nil), tr("Lock Buttons")); check("unlock the buttons", !settings.lockBars)
        check("every toolbar symbol exists", ButtonBar.available.allSatisfy { $0.icon() != nil }, "\(ButtonBar.available.filter { $0.icon() == nil })")
        check("standard buttons all show", bar.buttons.count == ButtonBar.standard.filter { $0 != "|" }.count && bar.hiddenCommands.isEmpty, "\(bar.buttons.count), hidden \(bar.hiddenCommands)")
        check("Back is off before moving", bar.buttons[.back]?.isEnabled == false && bar.buttons[.up]?.isEnabled == true)
        bar.buttons[.toggleHidden]?.performClick(nil); check("a button runs its command", wait(3) { p.listing?.find(".hidden") != nil } && bar.buttons[.toggleHidden]?.isOn == true)
        bar.buttons[.toggleHidden]?.performClick(nil); check("and switches it off", wait(3) { p.listing?.find(".hidden") == nil } && bar.buttons[.toggleHidden]?.isOn == false)
        let full = main.window.frame; main.window.setFrame(.init(x: 60, y: 60, width: 720, height: 500), display: true); pump(0.2)
        check("a narrow window moves buttons to a menu", bar.hiddenCommands.last == .settings && bar.buttons[.refresh]?.isHidden == false, "\(bar.hiddenCommands)"); shot("narrow", main.window)
        main.window.setFrame(full, display: true); pump(0.2); check("and brings them back", bar.hiddenCommands.isEmpty)
        func pick(_ m: NSMenu, _ t: String) { m.items.firstIndex { $0.title == t }.map { m.performActionForItem(at: $0) }; pump(0.1) }
        pick(bar.menu(at: 0), tr("Remove {}", tr("“{}”", tr("Refresh")))); check("remove a button", bar.buttons[.refresh] == nil)
        pick(bar.menu(at: nil).items.first { $0.title == tr("Add Button") }!.submenu!, tr("Refresh")); check("add a button", settings.toolbar.last == "refresh" && bar.buttons[.refresh] != nil)
        pick(bar.menu(at: nil), tr("Use Standard Buttons")); check("standard buttons return", settings.toolbar == ButtonBar.standard)
        pick(bar.menu(at: nil), tr("Hide Toolbar")); check("hide the toolbar", bar.isHidden); main.run(.toggleToolbar); check("show it again", !bar.isHidden)

        // Moving around
        key("tab"); check("Tab switches panel", main.active === q)
        key("tab"); check("Tab switches back", main.active === p)
        cursor("Projects"); key("return")
        check("Return opens a folder", wait { p.location.path == self.l + "/Projects" })
        key("backspace"); check("Backspace goes up", wait { p.location.path == self.l })
        pump(0.1); check("cursor returns to the folder left", p.cursorRow?.name == "Projects")
        main.run(.back); check("Back", wait { p.location.path.hasSuffix("/Projects") })
        main.run(.forward); wait { p.location.path == self.l }; pump(0.1)
        key("n", "n"); check("typing jumps to a name", p.cursorRow?.name == "Notes.txt")
        main.run(.toggleHidden); check("hidden files can be shown", wait { p.listing?.find(".hidden") != nil })
        main.run(.toggleHidden); wait { p.listing?.find(".hidden") == nil }
        p.goTyped(l + "/Music"); check("typed path", wait { p.location.path.hasSuffix("/Music") })
        go(p, l)

        // Selecting
        cursor("data.json"); key("insert"); key("insert"); check("Insert marks and moves on", p.listing?.selected.count == 2, "\(p.listing?.selected ?? [])")
        main.run(.unmarkAll); check("unmark all", p.listing?.selected.isEmpty == true)
        key("num+"); sheet("select group"); field().stringValue = "*.txt;*.md"; press(); check("select by pattern", Set(p.listing?.selected ?? []) == ["Notes.txt", "Report.md"])
        main.run(.invert); check("invert", p.listing?.selected.contains("Notes.txt") == false && p.listing?.selected.contains("old.log") == true)
        main.run(.unmarkAll)
        p.setFilter("json"); check("quick filter", wait(2) { p.listing?.find("Notes.txt") == nil && p.listing?.find("data.json") != nil })
        p.setFilter(""); wait(2) { p.listing?.find("Notes.txt") != nil }

        // Creating and renaming
        key("f7"); sheet("new folder"); field().stringValue = "Made/Inside"; press(); idle(); check("F7 creates folders", has(l + "/Made/Inside"))
        cursor("old.log"); main.run(.rename); check("inline rename starts", p.renaming)
        (main.window.firstResponder as? NSTextView)?.string = "new.log"
        main.window.makeFirstResponder(p.table); idle()
        check("inline rename", has(l + "/new.log") && !has(l + "/old.log"))
        write(l + "/appeared.txt", "x"); check("changes from outside show up", wait(4) { p.listing?.find("appeared.txt") != nil })

        for i in 0..<40 { write(l + "/burst\(i)", "x"); pump(0.013) }
        check("a burst of changes is not lost", wait(4) { (0..<40).allSatisfy { p.listing?.find("burst\($0)") != nil } })
        for i in 0..<40 { try! fm.removeItem(atPath: l + "/burst\(i)") }
        check("nor are deletions", wait(4) { (0..<40).allSatisfy { p.listing?.find("burst\($0)") == nil } })

        // Keys that mean something else while text is being edited
        check("⌘A selects files in a panel", main.textMeaning(.markAll) == nil)
        main.run(.goTo); pump(0.05)
        let everything = NSMenuItem(); everything.representedObject = Command.markAll.rawValue
        check("⌘A selects text in a field", main.textMeaning(.markAll)?.0 == #selector(NSText.selectAll(_:)) && main.validateMenuItem(everything))
        main.window.makeFirstResponder(p.table); pump(0.05)

        // Centre buttons
        let mid = main.centre
        check("centre buttons sit between the panels", !mid.isHidden && mid.frame.minX >= main.left.view.frame.maxX && mid.frame.maxX <= main.right.view.frame.minX && mid.frame.width > 30, "\(mid.frame)")
        mid.buttons[.markAll]!.performClick(nil); check("centre: select all", p.listing!.selected.count == p.listing!.count - 1)
        cursor("Notes.txt"); main.run(.mark); mid.buttons[.invert]!.performClick(nil); check("centre: invert", p.listing!.selected == ["Notes.txt"])
        mid.buttons[.unmarkAll]!.performClick(nil); check("centre: select nothing", p.listing!.selected.isEmpty)
        pick(mid.menu(at: 0), tr("Remove {}", tr("“{}”", tr("Select All")))); check("centre buttons can be changed", mid.buttons[.markAll] == nil && settings.toolbar == ButtonBar.standard); pick(mid.menu(at: nil), tr("Use Standard Buttons"))
        let halves = { abs(self.main.left.view.frame.width - self.main.right.view.frame.width) }, before = halves()
        for w in [900.0, 1500, 1240] { main.window.setContentSize(.init(width: w, height: 760)); pump(0.05) }
        check("resizing keeps the proportion", abs(halves() - before) < 6, "\(before) \(halves())")
        // A real click goes through the window, which decides what lies under the pointer
        func click(_ b: NSView, _ at: NSPoint? = nil) {
            let w = main.window, p = b.convert(at ?? NSPoint(x: b.bounds.midX, y: b.bounds.midY), to: nil)
            func e(_ t: NSEvent.EventType) -> NSEvent { NSEvent.mouseEvent(with: t, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: t == .leftMouseDown ? 1 : 0)! }
            NSApp.postEvent(e(.leftMouseUp), atStart: false)
            w.sendEvent(e(.leftMouseDown)); pump(0.1)
        }
        for (name, b) in [("centre", mid), ("toolbar", bar)] {
            let missed = b.buttons.flatMap { c, v in [NSPoint(x: 2, y: 2), .init(x: v.bounds.midX, y: v.bounds.midY), .init(x: v.bounds.maxX - 2, y: v.bounds.maxY - 2)].compactMap { at -> String? in
                let root = main.window.contentView!, hit = root.hitTest(root.superview!.convert(v.convert(at, to: nil), from: nil))
                return hit === v ? nil : "\(c) \(at): \(hit.map { "\(type(of: $0))" } ?? "nothing")"
            } }
            check("every \(name) button is under the pointer", missed.isEmpty, "\(missed)")
        }
        for lock in [true, false] {
            Store.shared.update { $0.lockBars = lock }; pump(0.1)
            click(mid.buttons[.markAll]!); check("click select all, locked \(lock)", p.listing!.selected.count == p.listing!.count - 1, "\(p.listing!.selected.count)")
            click(mid.buttons[.unmarkAll]!); check("click select nothing, locked \(lock)", p.listing!.selected.isEmpty)
            click(mid.buttons[.invert]!); check("click invert, locked \(lock)", p.listing!.selected.count == p.listing!.count - 1)
            click(mid.buttons[.unmarkAll]!)
        }
        // Every other centre button, by a real click as well
        let start = (main.left.location, main.right.location)
        click(mid.buttons[.selectGroup]!); sheet("click select group"); press(1)
        for (c, name) in [(Command.copy, "copy"), (.move, "move")] { cursor("Notes.txt"); click(mid.buttons[c]!); sheet("click \(name)"); press(1) }
        check("cancelled copies leave the file", has(l + "/Notes.txt"))
        cursor("Notes.txt"); click(mid.buttons[.openInOther]!); check("click open in other panel, on a file", wait(3) { main.right.location == start.0 })
        go(main.right, r); click(mid.buttons[.samePath]!); check("click same folder", wait(3) { main.right.location == start.0 })
        go(main.right, r); click(mid.buttons[.swapPanels]!); check("click swap panels", wait(3) { main.left.location.path == r && main.right.location == start.0 })
        click(mid.buttons[.swapPanels]!); check("click swaps back", wait(3) { main.left.location == start.0 && main.right.location.path == r })
        let shown = NSApp.windows.filter(\.isVisible)
        click(mid.buttons[.compareFolders]!); check("click compare folders", wait(3) { NSApp.windows.contains { $0.isVisible && !shown.contains($0) } })
        NSApp.windows.filter { $0.isVisible && !shown.contains($0) }.forEach { $0.close() }
        main.window.makeKeyAndOrderFront(nil); go(main.right, start.1.path); main.window.makeFirstResponder(p.table); pump(0.1)
        // Between the buttons, the column still resizes the panels
        let root = main.window.contentView!, empty = root.hitTest(root.superview!.convert(mid.convert(.init(x: mid.bounds.midX, y: 3), to: nil), from: nil))
        check("the rest of the column is the divider", empty is NSSplitView, "\(empty.map { "\(type(of: $0))" } ?? "nothing")")
        // Real mouse events, posted ahead for the loop that follows the pointer
        func drag(_ from: ButtonBar, _ c: Command, _ to: NSPoint) {
            let b = from.buttons[c]!, a = b.convert(NSPoint(x: b.bounds.midX, y: b.bounds.midY), to: nil), w = main.window
            func e(_ t: NSEvent.EventType, _ p: NSPoint) -> NSEvent { NSEvent.mouseEvent(with: t, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)! }
            for x in [e(.leftMouseDragged, .init(x: (a.x + to.x) / 2, y: (a.y + to.y) / 2)), e(.leftMouseDragged, to), e(.leftMouseUp, to)] { NSApp.postEvent(x, atStart: false) }
            b.mouseDown(with: e(.leftMouseDown, a)); pump(0.1)
        }
        func top(_ b: ButtonBar, _ c: Command) -> NSPoint { let v = b.buttons[c]!; return v.convert(.init(x: 3, y: v.isFlipped ? 3 : v.bounds.maxY - 3), to: nil) }
        let old = (settings.toolbar, settings.centre)
        drag(mid, .invert, top(mid, .markAll)); check("drag a button within the centre bar", settings.centre.prefix(3) == ["invert", "markAll", "unmarkAll"] && settings.toolbar == old.0, "\(settings.centre)")
        drag(mid, .invert, top(bar, .refresh)); check("drag a button to the toolbar", settings.toolbar.first == "invert" && !settings.centre.contains("invert"), "\(settings.toolbar.prefix(3))")
        drag(bar, .copy, top(mid, .markAll)); check("no bar has a button twice", settings.centre.first == "copy" && settings.centre.count { $0 == "copy" } == 1 && !settings.toolbar.contains("copy"), "\(settings.centre)")
        let now = settings.centre
        drag(mid, .markAll, .init(x: 200, y: 200)); check("dropped elsewhere, a button stays", settings.centre == now)
        pick(mid.menu(at: nil), tr("Use Standard Buttons")); pick(bar.menu(at: nil), tr("Use Standard Buttons")); pick(mid.menu(at: nil), tr("Lock Buttons"))
        check("the buttons are back and locked", settings.lockBars && settings.toolbar == old.0 && settings.centre == old.1)
        main.run(.toggleCentre); check("centre buttons can be hidden", mid.isHidden && main.right.view.frame.minX - main.left.view.frame.maxX < 3); main.run(.toggleCentre); pump(0.1)
        check("every button explains itself", ButtonBar.available.allSatisfy { $0.tip.contains("\n") }, "\(ButtonBar.available.filter { !$0.tip.contains("\n") })")
        check("hovering keeps the tooltip", mid.buttons[.copy]!.toolTip == Command.copy.tip)

        // Copying
        cursor("photo.jpg"); key("f5"); sheet("copy"); shot("copy", Sheet.current!.window); press(); idle(); check("F5 copies", read(r + "/photo.jpg") == "not a picture")
        check("the other panel shows the copy", wait(3) { q.listing?.find("photo.jpg") != nil })
        cursor("Notes.txt"); key("f5"); sheet("copy"); press()
        check("conflict is asked", wait(4) { Sheet.current != nil && !OperationManager.shared.active.isEmpty }); shot("conflict", Sheet.current?.window ?? main.window)
        check("nothing replaced while asking", read(r + "/Notes.txt") == "a different note\n")
        press(1); idle(); check("keep both", read(r + "/Notes.txt") == "a different note\n" && (try! fm.contentsOfDirectory(atPath: r)).filter { $0.hasPrefix("Notes") }.count == 2)
        cursor("Notes.txt"); key("f5"); sheet("copy"); press(); wait(4) { Sheet.current != nil }; press(0); idle(); check("replace", read(r + "/Notes.txt") == "hello\nworld\n")
        cursor("data.json"); key("f5"); sheet("copy"); field().stringValue = r + "/renamed.json"; press(); idle(); check("copy under a new name", has(r + "/renamed.json"))
        cursor("Projects"); key("f5"); sheet("copy"); press(); idle(); check("copy a folder", has(r + "/Projects/deep/two.swift"))
        cursor("appeared.txt"); key("f6"); sheet("move"); press(); idle(); check("F6 moves", has(r + "/appeared.txt") && !has(l + "/appeared.txt"))
        for (from, to) in [("Projects", "By F6"), ("By F6", "projects"), ("projects", "Projects")] {
            cursor(from); key("f6"); sheet("rename with F6")
            check("F6 shows \(from) with its name", field().stringValue == r + "/" + from)
            field().stringValue = to; press(); idle()
        }
        check("F6 with only a name renames", (try! fm.contentsOfDirectory(atPath: l)).contains("Projects") && !has(l + "/By F6") && has(l + "/Projects/deep"))
        p.goToPlace("/"); check("the volume of the other panel opens its folder", wait { p.location.path == r && p.listing?.find("Notes.txt") != nil })
        cursor("Notes.txt"); key("f6"); sheet("same folder"); check("in the same folder F6 shows only the name", field().stringValue == "Notes.txt"); press(1)
        p.goToPlace("/"); check("and then the volume itself", wait { p.location.path == "/" })
        p.go(Location(l)); check("back in the first folder", wait { p.location.path == l && p.listing?.find("Notes.txt") != nil })

        var said = ""
        OperationManager.warnOfSpace(needed: 64_000_000_000, free: 12_000_000_000, on: main.window) { said = $0 }
        sheet("space warning"); shot("space", Sheet.current!.window); press(2); check("space warning can cancel", said == "cancel")

        // Deleting (never the Trash here: it belongs to the user)
        key("tab"); cursor("appeared.txt"); main.run(.deletePermanently); sheet("delete"); shot("delete", Sheet.current!.window); press(1); check("cancel keeps the file", has(r + "/appeared.txt"))
        main.run(.deletePermanently); sheet("delete"); press(0); idle(); check("permanent delete", !has(r + "/appeared.txt"))
        cursor("photo.jpg"); key("f8"); sheet("trash asks first"); press(1); check("trash cancelled", has(r + "/photo.jpg")); key("tab")

        // Archives
        for n in ["Notes.txt", "Projects"] { p.listing.map { $0.select($0.find(n)!, true) } }
        p.marksChanged(); main.run(.pack); sheet("pack"); shot("pack", Sheet.current!.window)
        field().stringValue = "bundle"; press(); idle(); check("create ZIP", has(r + "/bundle.zip")); main.run(.unmarkAll)
        key("tab"); cursor("bundle.zip"); key("return"); check("archives open like folders", wait { q.location.isArchive && q.listing?.find("Projects") != nil })
        cursor("Projects"); key("return"); check("folder in archive", wait { q.location.inner == "Projects" && q.listing?.find("deep") != nil }); shot("archive", main.window)
        go(p, l + "/Made"); main.right.focus(); cursor("one.swift"); key("f5"); sheet("extract"); press(); idle(); check("extract from archive", read(l + "/Made/one.swift") == "print(1)\n")
        cursor("one.swift"); key("f8"); sheet("delete in archive"); press(); idle(); check("delete inside archive", wait(4) { q.listing?.find("one.swift") == nil })
        write(l + "/Made/added.txt", "added"); main.left.focus(); cursor("added.txt"); key("f5"); sheet("add"); press(); idle(); check("add to archive", wait(4) { q.listing?.find("added.txt") != nil })
        q.goUp(); wait { q.location.inner == "" }; q.goUp(); check("leave the archive", wait { !q.location.isArchive }); pump(0.1); check("cursor on the archive", q.cursorRow?.name == "bundle.zip")
        // Password
        go(p, l); cursor("Report.md"); main.run(.pack); sheet("pack"); field(0).stringValue = "secret"
        for f in all(NSSecureTextField.self, Sheet.current?.window.contentView) { f.stringValue = "pw" }
        press(); idle(); main.right.focus(); cursor("secret.zip"); key("return"); wait { q.location.isArchive && q.listing?.find("Report.md") != nil }
        go(p, l + "/Made/Inside"); main.right.focus(); cursor("Report.md"); key("f5"); sheet("extract"); press()
        check("password asked", wait(4) { Sheet.current != nil && OperationManager.shared.active.isEmpty }); field().stringValue = "bad"; press()
        check("wrong password asked again", wait(4) { Sheet.current != nil }); field().stringValue = "pw"; press(); idle(); check("extract with password", read(l + "/Made/Inside/Report.md")?.hasPrefix("# Report") == true)
        q.goUp(); wait { !q.location.isArchive }; go(p, l); main.left.focus()

        // Tabs
        main.run(.newTab); check("new tab", p.tabs.count == 2); go(p, l + "/Music"); shot("tabs", main.window)
        main.run(.nextTab); check("tabs keep their folder", wait { p.location.path == self.l }); main.run(.nextTab); main.run(.closeTab); check("close tab", p.tabs.count == 1 && wait { p.location.path == self.l })
        main.run(.lockTab); check("lock a tab", p.tab.locked && p.state.locked == [0] && p.tabBar.items.count == 1)
        p.go(Location(l + "/Music")); check("a locked tab opens folders beside it", wait { p.tabs.count == 2 && p.location.path == self.l + "/Music" } && p.tabs[0].location.path == l && !p.tab.locked)
        pump(0.2); shot("locked", main.window); main.run(.nextTab); check("the locked tab kept its folder", wait { p.location.path == self.l })
        p.go(Location(l + "/Music")); check("an open folder gets no second tab", wait { p.location.path == self.l + "/Music" } && p.tabs.count == 2)
        p.closeTab(0); sheet("locked tab stays"); press(); check("a locked tab does not close", p.tabs.count == 2)
        pick(p.tabBar.items[0].menu(), tr("Unlock Tab")); check("unlock from the tab's menu", !p.tabs[0].locked)
        main.run(.closeTab); check("back to one tab", p.tabs.count == 1 && wait { p.location.path == self.l })
        main.run(.swapPanels); check("swap", wait { p.location.path == self.r && q.location.path == self.l }); main.run(.swapPanels); wait { p.location.path == self.l }; pump(0.2)
        main.left.focus()

        foundChecks()
        adminChecks()
        undoChecks()
        workspaceChecks()
        addonChecks()
        paneChecks()
        previewChecks()
        windows(p, q)
        languageChecks(); settingsChecks(); lookChecks(); updateChecks()
        // Session
        main.saveSession(); let saved = read(base + "/settings.json") ?? ""; check("session is saved", saved.contains("bifold-ui"))
    }

    func newest() -> NSWindow { NSApp.windows.filter { $0.isVisible && $0 !== main.window }.last! }
    func windows(_ p: Panel, _ q: Panel) {
        let s = SearchWindow(l, main); s.present(); s.fill(name: "*.swift", text: "needle"); s.toggle(); check("search in content", wait(4) { s.resultCount == 1 }); pump(0.2); shot("search", s.window); s.window.close()
        write(r + "/Projects/deep/two.swift", "needle changed\n")
        let c = SyncWindow(l, r, main); c.present(); check("compare", wait(4) { !c.changes.isEmpty }); shot("sync", c.window)
        check("no deletions proposed by default", !c.changes.contains { $0.hasPrefix("delete") })
        c.apply(); idle(); check("synchronise copies both ways", has(l + "/only-right.txt") && read(l + "/Projects/deep/two.swift") == "needle changed\n"); c.window.close()
        for i in 1...3 { write(l + "/batch/pic\(i).jpeg", "\(i)") }
        let n = RenameWindow((1...3).map { l + "/batch/pic\($0).jpeg" }, main); n.present(); n.set(pattern: "Trip [C]"); check("rename preview", n.newNames == ["Trip 1.jpeg", "Trip 2.jpeg", "Trip 3.jpeg"], "\(n.newNames)"); shot("rename", n.window)
        all(NSButton.self, n.window.contentView).first { $0.title == tr("Rename") }?.performClick(nil); pump(0.2); check("batch rename", has(l + "/batch/Trip 2.jpeg") && !has(l + "/batch/pic2.jpeg"))
        let k = ChecksumWindow(paths: [l + "/Notes.txt", l + "/Report.md"]); k.present(); pump(0.4); shot("checksums", k.window); k.window.close()
        write(l + "/batch/copy.txt", "hello\nworld\n")
        let d = DuplicatesWindow(l, main); d.present(); pump(0.6); shot("duplicates", d.window); d.window.close()
        write(l + "/films/long/one.mov", String(repeating: "x", count: 3_000_000)); write(l + "/films/two.mov", String(repeating: "x", count: 1_500_000)); write(l + "/sounds/a.wav", String(repeating: "x", count: 900_000))
        let u = UsageWindow(l, main); u.present(); check("space is added up", wait { u.node?.items.first?.name == "films" }); pump(0.1)
        check("areas match the sizes", u.map.areas.count > 1 && zip(u.map.areas, u.map.areas.dropFirst()).allSatisfy { $0.1.width * $0.1.height >= $1.1.width * $1.1.height * 0.99 } && u.map.areas.allSatisfy { u.map.bounds.insetBy(dx: -1, dy: -1).contains($0.1) }, "\(u.map.areas.map(\.1)) \(u.map.bounds)")
        u.map.select(u.map.areas[0].0); check("the picture selects in the list", u.chosen?.name == "films"); shot("usage", u.window)
        u.open(u.node!.items[0]); check("a folder opens", u.node?.path == l + "/films" && u.node?.items.map(\.name) == ["long", "two.mov"])
        all(NSButton.self, u.window.contentView).first { $0.title == tr("Enclosing Folder") }?.performClick(nil); check("and goes back", u.node?.path == l && u.chosen?.name == "films")
        let whole = u.node!.size, films = u.node!.items[0].size; u.node!.items[0].remove(); check("removed items no longer count", u.node!.size == whole - films); u.window.close()
        let i = InfoWindow([l + "/Notes.txt"], main); i.present(); pump(0.3); shot("info", i.window); i.window.close()
        Viewer.show(l + "/Report.md"); pump(0.3); let v = newest(); check("viewer shows text", all(NSTextView.self, v.contentView).contains { $0.string.contains("Text with words") }); shot("viewer", v); v.close()
        write(l + "/big.txt", String(repeating: "A line of a large file.\n", count: 200_000)); let t0 = Date(); Viewer.show(l + "/big.txt"); pump(0.05); check("large files open quickly", Date().timeIntervalSince(t0) < 1.5, "\(Date().timeIntervalSince(t0))"); newest().close()
        let h = HistoryWindow.show(main); pump(0.2); check("the history lists what was done", h.list.count > 5 && h.list.contains { $0.undone }); h.select(0); pump(0.1); shot("history", h.window); h.window.close()
        let x = External.arguments("-g \"%1\" --dir=%P %N 100%%", path: "/a b/c;rm.txt", panel: "/p q"); check("program arguments", x == ["-g", "/a b/c;rm.txt", "--dir=/p q", "c;rm.txt", "100%"], "\(x)")
        write(base + "/tool.sh", "#!/bin/sh\nprintf '%s|%s' \"$1\" \"$2\" > \"$2/out.txt\"\n"); try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: base + "/tool.sh")
        try? External.run(Association(program: base + "/tool.sh", arguments: "%N %P"), l + "/Notes.txt", panel: r); check("external program runs", wait(3) { (self.read(self.r + "/out.txt") ?? "") == "Notes.txt|" + self.r })
    }
    /// Search results as a panel of their own.
    func foundChecks() {
        let p = main.left!, q = main.right!
        for f in ["one/a.dat", "one/deep/b.dat", "two/a.dat", "two/c.dat", "two/rest.txt"] { write(l + "/hunt/" + f, f) }
        try! fm.createDirectory(atPath: r + "/caught", withIntermediateDirectories: true)
        go(p, l); go(q, r + "/caught"); p.focus()
        let s = SearchWindow(l + "/hunt", main); s.present(); check("nothing to list before a search", !s.list.isEnabled)
        s.fill(name: "*.dat", text: ""); s.toggle(); check("search by name", wait(4) { s.resultCount == 4 } && s.list.isEnabled); pump(0.2); shot("search-list", s.window)
        s.list.performClick(nil); check("the results are in the active panel", wait { p.location.found != nil && p.listing?.count == 5 } && p.isActive, "\(p.location) \(p.listing?.count ?? -1)"); s.window.close()
        check("its tab and path say what it is", p.location.name == tr("Search results") && main.window.title == tr("Search results") && p.location.parent?.0.path == l + "/hunt")
        pump(0.2); shot("found", main.window)
        let c = p.table.tableColumns.firstIndex { $0.identifier.rawValue == "name" }!
        check("a row shows the name and then the folder", (p.table.view(atColumn: c, row: p.listing!.find("one/deep/b.dat")!, makeIfNecessary: true) as? FileCell)?.textField?.stringValue == "b.dat  —  one/deep")
        check("nothing is dropped between folders", p.dropFolder(nil) == nil)
        main.run(.newFile); sheet("new file among results"); press(); check("no file is made there", Sheet.current == nil)
        cursor("two/c.dat"); main.run(.openInOther); check("the other panel shows where a file is", wait { q.location.path == self.l + "/hunt/two" && q.cursorRow?.name == "c.dat" }); go(q, r + "/caught"); p.focus()
        cursor("two/c.dat"); main.rename("two/c.dat", to: "see.dat", in: p); check("renaming keeps it in the list", wait { p.listing?.find("two/see.dat") != nil } && p.cursorRow?.name == "two/see.dat" && has(l + "/hunt/two/see.dat"))
        main.saveSession(); check("the session keeps only the folder", settings.left.tabs[p.activeTab] == Location(l + "/hunt"))
        // Two of the same name must not replace each other, whatever is set.
        let before = settings.conflict; Store.shared.update { $0.conflict = "replace" }
        main.run(.markAll); key("f6"); sheet("move all"); press(); check("the same name twice asks", wait(3) { all(NSButton.self, Sheet.current?.window.contentView).contains { $0.title == tr("Keep Both") } })
        all(NSButton.self, Sheet.current?.window.contentView).first { $0.title == tr("Keep Both") }?.performClick(nil); idle()
        check("all were moved", (try! fm.contentsOfDirectory(atPath: r + "/caught")).count == 4 && has(l + "/hunt/two/rest.txt"), "\(try! fm.contentsOfDirectory(atPath: r + "/caught"))")
        check("moved files leave the list", wait { p.listing?.count == 1 }); Store.shared.update { $0.conflict = before }
        main.run(.undo); sheet("undo"); press(); idle(); check("Undo brings them back into it", wait { p.listing?.count == 5 })
        main.run(.back); check("Back leaves the results", wait { p.location == Location(self.l) }); main.run(.forward); check("Forward returns to them", wait { p.location.found != nil && p.listing?.count == 5 })
        go(p, l); go(q, r); try? fm.removeItem(atPath: l + "/hunt"); try? fm.removeItem(atPath: r + "/caught")
    }
    /// The helper runs without rights here, so what is refused is allowed in between.
    func adminChecks() {
        let p = main.left!, q = main.right!, shut = l + "/shut"
        setenv("BIFOLD_ADMIN_TEST", Bundle.main.executablePath!, 1)
        func mode(_ m: Int) { try! fm.setAttributes([.posixPermissions: m], ofItemAtPath: shut) }
        func offers() -> Bool { all(NSButton.self, Sheet.current?.window.contentView).contains { $0.title == tr("Continue as Administrator") } }
        try! fm.createDirectory(atPath: shut, withIntermediateDirectories: true); write(shut + "/in.txt", "in"); write(r + "/give.txt", "give")
        go(p, r); go(q, shut); mode(0o555); p.focus(); cursor("give.txt")
        key("f5"); sheet("copy"); press(); check("a refused copy offers an administrator", wait(4) { offers() }); if let w = Sheet.current?.window { pump(0.2); shot("admin-offer", w) }
        press(1); check("Cancel leaves it", !has(shut + "/give.txt") && !Admin.active)
        cursor("give.txt"); key("f5"); sheet("copy"); press(); wait(4) { offers() }; mode(0o755); press(); idle()
        check("the helper copies", wait(4) { self.has(shut + "/give.txt") } && Admin.active); check("the title says so", wait { self.main.window.subtitle == tr("Administrator access") })
        let i = main.menuItem(.admin); _ = main.validateMenuItem(i); check("so does the menu", i.state == .on)
        mode(0o555); q.focus(); key("f7"); sheet("new folder"); all(NSTextField.self, Sheet.current?.window.contentView).first { $0.isEditable }?.stringValue = "made"; press(); check("so does a refused folder", wait(3) { offers() }); mode(0o755); press(); idle(); check("and it is made", wait(3) { self.has(shut + "/made") })
        main.run(.admin); check("the rights are given back", wait(3) { !Admin.active } && main.window.subtitle.isEmpty)
        go(p, l); go(q, r); p.focus(); mode(0); cursor("shut"); main.run(.openItem); check("a closed folder offers it too", wait(3) { offers() } && p.location.path == l); mode(0o755); press(); check("and opens then", wait(4) { p.location.path == shut && p.listing != nil })
        main.run(.admin); wait(3) { !Admin.active }; unsetenv("BIFOLD_ADMIN_TEST")
        go(p, l); try? fm.removeItem(atPath: shut); try? fm.removeItem(atPath: r + "/give.txt"); p.focus()
    }
    /// Moves and renames only: they need no Trash.
    func undoChecks() {
        go(main.left, l); main.left.focus()
        write(l + "/undo/plan.txt", "new plan"); write(r + "/plan.txt", "old plan"); go(main.left, l + "/undo"); main.right.reload(); cursor("plan.txt")
        key("f6"); sheet("move"); press(); check("replacing asks", wait(3) { all(NSButton.self, Sheet.current?.window.contentView).contains { $0.title == tr("Replace") } }); press(); idle()
        check("the move replaced a file", read(r + "/plan.txt") == "new plan" && !has(l + "/undo/plan.txt"))
        let item = main.menuItem(.undo); check("the menu says what Undo means", { _ = main.validateMenuItem(item); return item.title.contains("plan.txt") }(), item.title)
        main.run(.undo); sheet("undo"); pump(0.3); if let w = Sheet.current?.window { shot("undo", w) }; press(1); pump(0.2); check("Cancel undoes nothing", read(r + "/plan.txt") == "new plan")
        main.run(.undo); sheet("undo"); press(); idle()
        check("Undo brings both back", read(r + "/plan.txt") == "old plan" && read(l + "/undo/plan.txt") == "new plan")
        main.run(.redo); sheet("redo"); press(); idle(); check("Redo", read(r + "/plan.txt") == "new plan" && !has(l + "/undo/plan.txt"))
        main.run(.undo); sheet("undo again"); press(); idle(); check("and back again", read(r + "/plan.txt") == "old plan")
        // As after a restart
        Store.shared.startHistory(); check("the history is still there", Past.all().contains { $0.title.contains("plan.txt") })
        write(l + "/undo/plan.txt", "edited"); cursor("plan.txt")
        var old = settings; old.toolbar.removeAll { $0 == "undo" || $0 == "togglePreview" }; old.revision = 0
        let f = base + "/old.json"; _ = try? Engine.call("save_settings", ["path": f, "value": jsonObject(old)]); try? Store.shared.load(from: f); check("older toolbars get the button", settings.toolbar.contains("undo") && settings.toolbar.contains("togglePreview"))
        go(main.left, l)
    }
    func workspaceChecks() {
        func pick(_ title: String) { let m = main.workspaceMenu(); if let i = m.items.first(where: { $0.title == title && $0.isEnabled }) { _ = i.target?.perform(i.action, with: i) } else { check("menu has \(title)", false, "\(m.items.map(\.title))") } }
        func name(_ s: String) { sheet("name"); all(NSTextField.self, Sheet.current?.window.contentView).first { $0.isEditable }?.stringValue = s }
        let p = main.left!, q = main.right!
        go(p, l); go(q, r); let before = main.workspace
        check("no workspaces at first", main.workspaceMenu().items.first?.title == tr("No workspaces yet"))
        pick(tr("Save as Workspace…")); name(" "); press(); check("a workspace needs a name", settings.workspaces.isEmpty)
        pick(tr("Save as Workspace…")); name(" Plain "); shot("workspace", Sheet.current!.window); press(); check("a workspace is saved", settings.workspaces.map(\.name) == ["Plain"] && settings.workspace == "Plain")
        p.focus(); main.run(.newTab); go(p, l + "/Music"); main.run(.lockTab); go(q, r + "/Projects"); let photos = main.workspace
        pick(tr("Save as Workspace…")); name("Photos"); press(); check("a second one", settings.workspaces.count == 2)
        pick("Plain"); check("opening one brings its tabs", wait { p.tabs.count == 1 && p.location.path == l && q.location.path == r && p.listing != nil && q.listing != nil } && main.workspace.shows(before))
        pick("Photos"); check("and the other, with its lock", wait { p.listing != nil && q.listing != nil } && main.workspace.shows(photos) && p.tab.locked)
        check("the files are those of the folder", wait { q.listing?.find("deep") != nil })
        check("nothing to save when nothing changed", main.workspaceMenu().items.first { $0.title == tr("Save Changes to “{}”", "Photos") }?.isEnabled == false)
        pick(tr("Back to the Tabs Before")); check("back to the tabs before", main.workspace.shows(before) && settings.workspace == "Plain")
        q.focus(); main.run(.newTab); pick(tr("Save Changes to “{}”", "Plain")); check("changes are saved on request only", settings.workspaces[0].right.tabs.count == 2)
        pick(tr("Save as Workspace…")); name("Photos"); press(); sheet("replace a workspace"); press(1); check("Cancel replaces nothing", settings.workspaces[1].left == photos.left)
        var gone = photos; gone.left.tabs[0] = Location(l + "/not there"); gone.left.active = 0; main.openWorkspace(gone); pump(0.5); check("a missing folder does no harm", p.tabs.count == 2 && settings.workspaces[1].shows(photos), "\(p.location.path)"); if Sheet.current != nil { press() }
        pick("Plain"); wait { q.tabs.count == 2 }; let f = base + "/ws.json"; try? Store.shared.write(to: f); Store.shared.update { $0.workspaces = [] }; try? Store.shared.load(from: f); check("workspaces are in the settings", settings.workspaces.count == 2)
        pick(tr("Remove “{}”…", "Plain")); sheet("remove"); press(); check("removed, tabs stay", settings.workspaces.map(\.name) == ["Photos"] && settings.workspace.isEmpty && q.tabs.count == 2)
        q.closeTab(q.activeTab); go(p, l); go(q, r); p.focus()
    }
    /// Commands of the person's own, the palette, misleading names and continuing a copy.
    /// The pane beside the panels.
    func paneChecks() {
        let p = main.left!, q = main.right!, v = main.preview
        for (n, s) in [("page.txt", "first line\n"), ("long.txt", String(repeating: "0123456789\n", count: 40_000)), ("in.zip.txt", "x")] { write(l + "/pane/" + n, s) }
        let img = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 40, pixelsHigh: 30, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        try! img.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: l + "/pane/dot.png"))
        mkfifo(l + "/pane/pipe", 0o600)
        try! fm.createDirectory(atPath: l + "/pane/inside", withIntermediateDirectories: true)
        go(p, l + "/pane"); go(q, r); p.focus(); cursor("page.txt")
        check("the preview pane is off at first", v.isHidden && !settings.showPreview)
        let share = p.view.frame.width / (p.view.frame.width + q.view.frame.width)
        main.run(.togglePreview); pump(0.2)
        check("it can be switched on", !v.isHidden && v.frame.width >= 200 && main.toolbar.buttons[.togglePreview]?.isOn == true, "\(v.frame)")
        check("the panels make room evenly", abs(p.view.frame.width / (p.view.frame.width + q.view.frame.width) - share) < 0.02 && q.view.frame.width >= 260, "\(p.view.frame) \(q.view.frame)")
        check("it shows the text under the cursor", wait(4) { v.text.string == "first line\n" } && v.name.stringValue == "page.txt")
        func click(_ side: Panel, _ n: String) {
            let t = side.table, c = t.rect(ofRow: side.listing!.find(n)!), at = t.convert(NSPoint(x: c.minX + 60, y: c.midY), to: nil), w = main.window
            func e(_ k: NSEvent.EventType) -> NSEvent { NSEvent.mouseEvent(with: k, location: at, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)! }
            NSApp.postEvent(e(.leftMouseUp), atStart: false); w.sendEvent(e(.leftMouseDown))
        }
        click(p, "dot.png"); check("a click shows a picture", wait(4) { (v.picture?.previewItem as? NSURL)?.path == self.l + "/pane/dot.png" && v.picture?.window != nil })
        pump(0.5); check("the panel keeps the keyboard", main.window.firstResponder === p.table)
        click(p, "long.txt"); check("of a long file, the beginning", wait(4) { v.text.string.count > 1000 } && v.text.string.count < 200_000 && v.info.stringValue.contains(tr("only the beginning is shown")))
        shot("preview-pane", main.window)
        click(p, "pipe"); check("a pipe is not read", wait(4) { v.note.stringValue == tr("There is nothing to show for this item.") })
        click(p, "inside"); check("a folder shows itself", wait(4) { (v.picture?.previewItem as? NSURL)?.path == self.l + "/pane/inside" })
        click(q, "only-right.txt"); check("it follows into the other panel", wait(4) { v.text.string == "r" })
        p.focus(); cursor("page.txt"); check("and back with the keyboard", wait(4) { v.text.string == "first line\n" })
        write(l + "/pane/page.txt", "changed on disk\n"); check("a change on disk shows", wait(6) { v.text.string == "changed on disk\n" })
        try! fm.removeItem(atPath: l + "/pane/page.txt"); check("a deleted file leaves it", wait(6) { v.name.stringValue != "page.txt" && !v.text.string.contains("changed") })
        p.table.moveCursor(to: 0); check("nothing chosen, nothing shown", wait(2) { v.name.stringValue.isEmpty && v.note.stringValue == tr("Select a file to see it here.") })
        main.window.layoutIfNeeded(); let shut = all(IconButton.self, v).first { $0.accessibilityIdentifier() == "close-preview" }
        check("its close button stays at the right", shut.map { v.convert($0.bounds, from: $0).maxX > v.bounds.width - 20 } == true, "\(shut.map { v.convert($0.bounds, from: $0) } ?? .zero) of \(v.bounds.width)")
        main.window.setFrame(.init(x: 60, y: 60, width: 800, height: 500), display: true); pump(0.2)
        check("it fits a small window", p.view.frame.width >= 250 && q.view.frame.width >= 250 && v.frame.width >= 200 && v.frame.maxX <= 801, "\(p.view.frame.width) \(q.view.frame.width) \(v.frame)")
        main.window.setFrame(.init(x: 60, y: 60, width: 1240, height: 760), display: true); pump(0.2)
        main.run(.togglePreview); pump(0.2)
        check("it can be switched off", v.isHidden && main.toolbar.buttons[.togglePreview]?.isOn == false && abs(q.view.convert(q.view.bounds, to: nil).maxX - 1240) < 2, "\(q.view.frame)")
        let w = settings.previewWidth; main.run(.togglePreview); pump(0.2); check("its width is remembered", abs(v.frame.width - w) < 2, "\(v.frame.width) \(w)"); main.run(.togglePreview)
        go(p, l); try? fm.removeItem(atPath: l + "/pane")
    }
    /// Quick Look stays open and follows real clicks in both panels.
    func previewChecks() {
        let p = main.left!, q = main.right!
        go(p, l); go(q, r)
        // Quick Look closes by itself in an app that is not in front.
        for _ in 0..<5 where !(NSApp.isActive && main.window.isKeyWindow) { NSApp.activate(ignoringOtherApps: true); main.window.makeKeyAndOrderFront(nil); wait(2) { NSApp.isActive && self.main.window.isKeyWindow } }
        check("the test is in front", NSApp.isActive && main.window.isKeyWindow, "another app holds the front; run it again"); p.focus(); cursor("Notes.txt"); main.run(.quickLook)
        let look = QLPreviewPanel.shared()!
        func shows(_ side: Panel, _ n: String) -> Bool { look.isVisible && (look.currentPreviewItem?.previewItemURL)??.path == side.tab.location.path + "/" + n }
        check("Quick Look opens", wait(5) { shows(p, "Notes.txt") })
        func click(_ side: Panel, _ n: String) {
            let t = side.table, i = side.listing!.find(n)!, c = t.rect(ofRow: i), at = t.convert(NSPoint(x: c.minX + 60, y: c.midY), to: nil), w = main.window
            func e(_ k: NSEvent.EventType) -> NSEvent { NSEvent.mouseEvent(with: k, location: at, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)! }
            w.makeKeyAndOrderFront(nil); NSApp.postEvent(e(.leftMouseUp), atStart: false); w.sendEvent(e(.leftMouseDown)); pump(0.6)
        }
        for n in ["photo.jpg", "data.json", "Notes.txt"] { click(p, n); check("Quick Look follows a click on \(n)", wait(3) { shows(p, n) }, "\(look.isVisible) \(String(describing: look.currentPreviewItem?.previewItemURL))") }
        click(q, "only-right.txt"); check("Quick Look follows into the other panel", wait(3) { shows(q, "only-right.txt") }, "\(look.isVisible) \(String(describing: look.currentPreviewItem?.previewItemURL))")
        p.focus(); check("Quick Look follows the keyboard to the other panel", wait(3) { shows(p, "Notes.txt") })
        main.run(.quickLook); check("Quick Look closes", wait(3) { !look.isVisible })
    }
    func addonChecks() {
        let p = main.left!, q = main.right!
        go(p, l); go(q, r); p.focus()
        func button(_ t: String, _ w: NSWindow?) -> NSButton? { all(NSButton.self, w?.contentView).first { $0.title == t } }
        // Goes through the window, which decides what lies under the pointer
        func click(_ v: NSView) {
            let w = v.window!, at = v.convert(NSPoint(x: v.bounds.midX, y: v.bounds.midY), to: nil)
            func e(_ t: NSEvent.EventType) -> NSEvent { NSEvent.mouseEvent(with: t, location: at, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)! }
            NSApp.postEvent(e(.leftMouseUp), atStart: false)
            w.sendEvent(e(.leftMouseDown)); pump(0.1)
        }
        func fields() -> [NSTextField] { all(NSTextField.self, Sheet.current?.window.contentView).filter(\.isEditable) }
        func says(_ s: String) -> Bool { all(NSTextField.self, Sheet.current?.window.contentView).contains { $0.stringValue.contains(s) } }
        let script = base + "/own.sh"
        write(script, "#!/bin/sh\nfor f in \"$@\"; do echo \"got $(basename \"$f\")\"; done\ntouch \"$PWD/ran.txt\"\n"); try! fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: script)

        // The page, with real clicks
        main.run(.addons); pump(0.2); let w = newest(); check("the Add-ons page opens", w.title == tr("Settings") && button(tr("Add…"), w) != nil)
        click(button(tr("Add…"), w)!); sheet("add a command"); fields()[0].stringValue = "List"; fields()[1].stringValue = "/no/such/program"; shot("addon", Sheet.current!.window)
        press(); check("a missing program is refused", wait(3) { says("/no/such/program") && settings.addons.isEmpty })
        fields()[1].stringValue = "/bin/sh"; fields()[2].stringValue = "-c \"cat %1\""; press(); check("names stay out of scripts", wait(3) { says(tr("Names of files cannot stand inside a script: a name could contain commands. Put the script into a file, and give it the names as arguments")) } && settings.addons.isEmpty)
        fields()[1].stringValue = script; fields()[2].stringValue = "%F"
        let keys = all(Recorder.self, Sheet.current?.window.contentView)[0]
        func type(_ k: String, _ code: UInt16, _ m: NSEvent.ModifierFlags) { _ = keys.performKeyEquivalent(with: NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: m, timestamp: 0, windowNumber: keys.window!.windowNumber, context: nil, characters: k, charactersIgnoringModifiers: k, isARepeat: false, keyCode: code)!) }
        click(keys); type("c", 8, [.command, .option]); check("keys are recorded", keys.recorded?.text == "cmd+alt+c")
        button(tr("Show that it is running, and what it wrote"), Sheet.current?.window)?.state = .on
        press(); check("keys in use are refused", wait(3) { says(tr("Copy Path")) && settings.addons.isEmpty })
        let again = all(Recorder.self, Sheet.current?.window.contentView)[0]; click(again)
        _ = again.performKeyEquivalent(with: NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [.command, .option], timestamp: 0, windowNumber: again.window!.windowNumber, context: nil, characters: "j", charactersIgnoringModifiers: "j", isARepeat: false, keyCode: 38)!)
        press(); pump(0.2)
        guard let a = settings.addons.first else { return check("the command is saved", false) }
        check("the command is saved", a.on && a.output && a.key == "cmd+alt+j" && settings.toolbar.last == a.id, "\(a)")
        shot("settings-add-ons", newest()); newest().close(); main.window.makeKeyAndOrderFront(nil); p.focus(); pump(0.2)

        // Button, key, menu and context menu
        for n in ["Notes.txt", "data.json"] { p.listing!.select(p.listing!.find(n)!, true) }; p.marksChanged()
        let full = main.window.frame; main.window.setFrame(.init(x: 40, y: 60, width: 1500, height: 760), display: true); pump(0.2)
        let b = main.toolbar.button(a.id); check("its button is there", b?.isHidden == false && b?.isEnabled == true && b?.toolTip?.contains(script) == true, b?.toolTip ?? "none"); shot("own-button", main.window)
        if let b { click(b) }
        check("a click runs it on the selected files", wait(5) { says("List") } && all(NSTextView.self, Sheet.current?.window.contentView).contains { $0.string == "got Notes.txt\ngot data.json" || $0.string == "got data.json\ngot Notes.txt" }, "\(all(NSTextView.self, Sheet.current?.window.contentView).map(\.string))")
        shot("own-output", Sheet.current?.window ?? main.window); press(); check("in the folder of the panel", wait(3) { p.listing?.find("ran.txt") != nil }); main.window.setFrame(full, display: true)
        try? fm.removeItem(atPath: l + "/ran.txt"); p.focus(); key("cmd+alt+j"); check("its keys run it", wait(5) { self.has(self.l + "/ran.txt") && Sheet.current != nil }); press(); idle()
        check("it is in the Tools menu", NSApp.mainMenu!.items.contains { $0.submenu?.items.contains { $0.title == "List" && $0.keyEquivalent == "j" } == true })
        check("and in the menu of a file", p.menu(forRow: 1).items.contains { $0.title == "List" })
        try? fm.removeItem(atPath: l + "/ran.txt"); p.reload()

        // Failure, switching off and on, import, removal
        write(script, "#!/bin/sh\necho went wrong >&2\nexit 4\n"); main.run(a); check("a failure is shown", wait(5) { says("4") } && all(NSTextView.self, Sheet.current?.window.contentView).contains { $0.string == "went wrong" }); press(); idle(); check("and in the history", Past.all().first?.problems.count == 1)
        write(script, "#!/bin/sh\nsleep 30\n"); main.run(a); check("long work shows that it runs", wait(3) { !OperationManager.shared.strip.isHidden }); check("quitting need not wait for it", OperationManager.shared.active.allSatisfy(\.outlives))
        let t0 = Date(); OperationManager.shared.active.first?.job?.cancel(); idle(); check("and can be stopped", Date().timeIntervalSince(t0) < 5 && Sheet.current == nil)
        let f = base + "/addons.json"; try? Store.shared.write(to: f); try? Store.shared.load(from: f); check("imported commands are switched off", settings.addons.first?.on == false && main.toolbar.button(a.id)?.isEnabled == false)
        check("and in no menu", !p.menu(forRow: 1).items.contains { $0.title == "List" }); var threw = false
        main.run(settings.addons[0]); threw = wait(3) { Sheet.current != nil }; press(); idle(); check("and do not run", threw)
        SettingsWindow.show(tab: "Add-ons"); let s = newest(); let list = all(NSTableView.self, s.contentView)[0]; list.selectRowIndexes([0], byExtendingSelection: false); pump(0.1)
        click(button(tr("Switch On or Off"), s)!); sheet("switching on asks"); check("and shows the program", says(script)); press(1); check("Cancel leaves it off", settings.addons[0].on == false)
        list.selectRowIndexes([0], byExtendingSelection: false); click(button(tr("Switch On or Off"), s)!); press(); check("switched on", settings.addons[0].on)
        all(NSTableView.self, s.contentView)[0].selectRowIndexes([0], byExtendingSelection: false); pump(0.1); click(button(tr("Remove…"), s)!); sheet("remove a command"); press(); check("removed with its button", settings.addons.isEmpty && !settings.toolbar.contains(a.id)); s.close()

        // Help
        main.window.makeKeyAndOrderFront(nil); p.focus(); key("f1"); check("F1 opens the help", wait(3) { HelpWindow.current != nil })
        if let h = HelpWindow.current {
            let changed = Notification(name: NSControl.textDidChangeNotification), topics = (try? Engine.call("help") as? JSON)?["topics"] as? [JSON] ?? []
            check("the help has every topic", topics.count == 21 && h.table.rows == 21, "\(h.table.rows)")
            shot("help", h.window)
            for (i, t) in topics.enumerated() {
                h.table.table.selectRowIndexes([i], byExtendingSelection: false)
                let steps = t["steps"] as? [String] ?? [], known = (t["commands"] as? [String] ?? []).filter { Command(rawValue: $0) == nil }
                if steps.isEmpty || !steps.allSatisfy(h.text.string.contains) || !known.isEmpty { check("the help shows \(t["id"] ?? "")", false, "\(known)") }
                if h.watch.isHidden != !(t["video"] is String) { check("the button for the video of \(t["id"] ?? "")", false) }
            }
            Store.shared.update { $0.shortcuts["copy"] = ["cmd+alt+9"] }
            h.search.stringValue = "f5"; h.controlTextDidChange(changed); check("the help is searched", h.table.rows > 0 && h.table.rows < 20, "\(h.table.rows)")
            h.search.stringValue = ""; h.controlTextDidChange(changed); h.table.table.selectRowIndexes([3], byExtendingSelection: false)
            check("the help shows the keys as they are set", h.text.string.contains(Shortcut("cmd+alt+9")!.display)); Store.shared.update { $0.shortcuts = [:] }
            h.search.stringValue = "qqzzqq"; h.controlTextDidChange(changed); check("nothing found in the help", h.table.rows == 0 && h.text.string.contains(tr("Nothing found. Try another word.")) && h.watch.isHidden)
            var opened: [String] = []; let was = HelpWindow.browse; HelpWindow.browse = { opened.append($0) }
            h.search.stringValue = "google"; h.controlTextDidChange(changed); h.watch.run(); HelpWindow.browse = was
            let video = topics.first { $0["id"] as? String == "google" }?["video"] as? String
            check("the video opens at the topic", opened == [video].compactMap { $0 }, "\(opened)")
            h.window.close(); check("the help closes", HelpWindow.current == nil)
        }
        // Palette
        main.window.makeKeyAndOrderFront(nil); p.focus(); key("cmd+shift+p"); check("the palette opens", wait(3) { Palette.current != nil })
        if let c = Palette.current {
            check("it lists every command", c.shown.count >= Command.allCases.count - 1)
            c.search.stringValue = "sel al"; c.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification)); if Language.current == "en" { check("letters find a command", c.shown.first?.id == "markAll", "\(c.shown.prefix(3).map(\.title))") }; shot("palette", c.window)
            c.search.stringValue = tr("Select All"); c.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification))
            _ = c.control(c.search, textView: NSTextView(), doCommandBy: #selector(NSResponder.insertNewline(_:)))
            check("Return runs it", wait(3) { Palette.current == nil && p.listing!.selected.count == p.listing!.count - 1 }); main.run(.unmarkAll)
        }
        main.run(.palette); check("the last one comes first", Palette.current?.shown.first?.id == "markAll")
        if let c = Palette.current { _ = c.control(c.search, textView: NSTextView(), doCommandBy: #selector(NSResponder.cancelOperation(_:))) }; check("Escape closes it", Palette.current == nil)

        // Names and types
        let evil = "invoice\u{202e}fdp.command", odd = l + "/odd"
        write(odd + "/" + evil, "#!/bin/sh\ntouch \(base)/opened\n"); write(odd + "/photo.jpg.exe", "x"); write(odd + "/wrong.jpg", "%PDF-1.4"); write(odd + "/fine.txt", "x"); go(p, odd); shot("disguised", main.window)
        let i = p.listing!.find(evil)!; check("a misleading name is marked", p.listing![i]!.isDisguised && !p.listing![p.listing!.find("fine.txt")!]!.isDisguised)
        let cell = p.table.view(atColumn: p.table.column(withIdentifier: .init("name")), row: i, makeIfNecessary: true) as? FileCell
        check("and its hidden signs are visible", cell?.textField?.stringValue == "invoice[U+202E]fdp.command" && cell?.toolTip != nil, cell?.textField?.stringValue ?? "")
        cursor(evil); key("return"); sheet("opening asks"); shot("disguised-open", Sheet.current!.window); press(0); pump(0.3); check("Cancel opens nothing", !has(base + "/opened"))
        main.run(.unmarkAll); p.focus(); p.table.moveCursor(to: 0); main.run(.inspect)
        if let n = NSApp.windows.compactMap({ $0.delegate as? InspectWindow }).last {
            check("names and types are checked", wait(5) { n.done } && n.findings.count == 3 && n.findings.filter(\.danger).count == 2, "\(n.findings)"); shot("inspect", n.window); n.window.close()
        } else { check("the list of names and types opens", false) }
        go(p, l)

        // Continuing
        write(l + "/many/a.txt", "a"); write(l + "/many/b.txt", "new"); write(l + "/many/c.txt", "c"); write(r + "/many/b.txt", "old"); p.reload(); main.window.makeKeyAndOrderFront(nil); p.focus(); cursor("many")
        key("f5"); sheet("copy"); press(); sheet("conflict"); press(3 + 1); idle(); check("cancelled in the middle", has(r + "/many/a.txt") && read(r + "/many/b.txt") == "old" && !has(r + "/many/c.txt"))
        let h = HistoryWindow.show(main); h.select(0); pump(0.1); check("the history offers to continue", h.more.isEnabled && h.chosen?.canContinue == true); shot("continue", h.window)
        click(h.more); sheet("the open question comes back"); press(0); idle(); check("the rest is copied", read(r + "/many/b.txt") == "new" && read(r + "/many/c.txt") == "c"); h.select(0); pump(0.1); check("and nothing is left to continue", !h.more.isEnabled); h.window.close()
        // As after a power failure
        let e = Past.all()[0], dir = base + "/history/\(e.id)"; if var j = (try? JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: dir + ".json")))) as? JSON {
            j["end"] = NSNull(); try? JSONSerialization.data(withJSONObject: j).write(to: URL(fileURLWithPath: dir + ".json")); write(dir + ".plan", "{\"pairs\":[[\"\(l)/many\",\"\(r)/many\"]],\"moving\":false}")
        }
        try? fm.removeItem(atPath: r + "/many/c.txt"); Past.offerToContinue(main); sheet("an interrupted copy is noticed"); shot("interrupted", Sheet.current?.window ?? main.window); press(); idle(); check("and continued", read(r + "/many/c.txt") == "c", Past.all()[0].result)
        Past.offerToContinue(main); check("asked only once", Sheet.current == nil)
        for x in ["odd", "many", "ran.txt"] { try? fm.removeItem(atPath: l + "/" + x) }; try? fm.removeItem(atPath: r + "/many"); go(p, l); go(q, r); p.focus()
    }
    /// In another language, no menu says the same as in English, apart from a few words that are the same in both.
    func languageChecks() {
        func titles(_ m: NSMenu) -> [String] { m.items.flatMap { [$0.title] + ($0.submenu.map { [$0.title] + titles($0) } ?? []) }.filter { !$0.isEmpty } }
        AppMenu.install(main); let here = titles(NSApp.mainMenu!), code = Language.current
        Language.use(["en"]); AppMenu.install(main); let english = titles(NSApp.mainMenu!); check("menus in English", english.contains("File") && english.contains("Go to Folder…"), "\(english)")
        // macOS adds these; they follow the language only in the packaged app.
        let system = ["NSMenuItem", "Bifold", "AutoFill", "Contact…", "Passwords…", "Credit Card…", "Start Dictation…", "Emoji & Symbols", "Close All", main.window.title]
        let same = zip(here, english).filter { $0 == $1 && !system.contains($0) }.map(\.0)
        check("menus in “\(code)”", here.count == english.count && (code == "en" || same.count < 3), "\(same)")
        Language.use(["xx", "pt-BR"]); check("a regional language is found", Language.current == "pt" && tr("{} of {}", 1, 2) == "1 de 2")
        Language.use(["xx"]); check("an unknown language gives English", Language.current == "en" && tr("Cancel") == "Cancel")
        check("values can change places", { Language.use(["es"]); return tr("All {} in “{}” can be read and match their checksums.", "3", "a").hasPrefix("3 en “a”") }())
        Language.use(["uk"]); check("three forms of a plural", [1, 3, 5, 12, 22].map { count($0, "file") } == ["1 файл", "3 файли", "5 файлів", "12 файлів", "22 файли"], "\([1, 3, 5].map { count($0, "file") })")
        Language.use(["zh-Hans-PT"]); check("Chinese has one form", [1, 3].map { count($0, "file") } == ["1 个文件", "3 个文件"])
        Language.use(["zh-Hant-TW", "ja-JP"]); check("traditional Chinese goes to the next language", Language.current == "ja")
        Language.use(["hi"]); check("Hindi counts nought as one", [0, 1, 3].map { count($0, "file") } == ["0 फ़ाइल", "1 फ़ाइल", "3 फ़ाइलें"])
        Language.use(["lt"]); check("and in Lithuanian", [1, 3, 10, 21].map { count($0, "item") } == ["1 elementas", "3 elementai", "10 elementų", "21 elementas"])
        Language.use([code]); AppMenu.install(main)
    }
    /// With a release folder of its own, and a file that only looks like a disk image.
    func updateChecks() {
        let site = base + "/site", app = base + "/Bifold.app/Contents/MacOS/Bifold", list = try! String(contentsOfFile: #filePath.replacingOccurrences(of: "macos/Sources/UITest/main.swift", with: "engine/core/tests/update/update.txt"), encoding: .utf8)
        let key = "RWSotgOau2PN0aUqZa09Zd0IQe50hyikMP9ZcCIJs0z0KTB1y3oEe7LV", title = { Sheet.current?.window.accessibilityLabel() }
        write(site + "/latest/download/update.txt", list); write(site + "/download/v9.8.7/Bifold-9.8.7-macos-arm64.dmg", "a stand-in for macos-arm64.dmg\n"); write(app, "the one in use")
        var opened: [URL] = [], left = false
        (Updates.exe, Updates.version, Updates.open, Updates.quit) = (app, "0.6.0", { opened.append($0) }, { left = true })
        Updates.from = ["base": "file://" + site, "key": key]
        Updates.start(main, firstTime: true); pump(0.2); check("somebody new is not asked about versions", Sheet.current == nil && settings.updates.isEmpty)
        Updates.start(main, firstTime: false); sheet("looking for versions is asked"); shot("update-ask", Sheet.current!.window); press(1); check("no means no", settings.updates == "never" && settings.nextLook == 0)
        Updates.start(main, firstTime: false); idle(); check("and is not asked again", Sheet.current == nil && settings.nextLook == 0)
        Store.shared.update { $0.updates = "daily" }
        Updates.start(main, firstTime: false); check("a new version is told at the start", wait { title() == tr("Bifold {} is available", "9.8.7") }); shot("update", Sheet.current!.window)
        press(2); check("not now means not for days", settings.nextLook > Date().timeIntervalSince1970 + 3 * 86400); Updates.start(main, firstTime: false); idle(); check("and nobody is bothered before", Sheet.current == nil)
        Updates.version = "9.8.7"; main.run(.update); check("the newest version says so", wait { title() == tr("Bifold {} is the newest version", "9.8.7") }); shot("update-none", Sheet.current!.window); press(); idle()
        Updates.version = "0.6.0"; Updates.from = ["base": "file://" + site + "/nothing", "key": key]
        main.run(.update); check("without a connection the one who asks is told", wait { title() == tr("Bifold could not look for a new version") }); shot("update-offline", Sheet.current!.window); press()
        Store.shared.update { $0.nextLook = 0 }; Updates.start(main, firstTime: false); idle(); check("and nobody else", Sheet.current == nil && settings.nextLook == 0)
        Updates.from = ["base": "file://" + site, "key": key]
        main.run(.update); wait { Sheet.current != nil }; press(1); check("what is new is on GitHub", opened.map(\.host) == ["github.com"] && title() == tr("Bifold {} is available", "9.8.7"))
        press(0); check("what cannot be opened changes nothing", wait(20) { title() == tr("Bifold was not updated") } && read(app) == "the one in use" && !left); shot("update-failed", Sheet.current!.window); press(); idle()
        check("nothing is left beside the app", ((try? fm.contentsOfDirectory(atPath: base)) ?? []).allSatisfy { !$0.hasPrefix(".Bifold-update") }); check("updates stay out of the history", !Past.all().contains { $0.title.contains("Bifold") })
        Updates.exe = base + "/elsewhere"; main.run(.update); wait { Sheet.current != nil }; press(0); check("a copy that cannot replace itself leads to GitHub", opened.count == 2 && Sheet.current == nil); shot("update-page", main.window)
    }
    /// The colour in the middle of a point of a view
    func pixel(_ v: NSView, _ p: NSPoint) -> String {
        guard let b = v.bitmapImageRepForCachingDisplay(in: v.bounds) else { return "" }
        v.cacheDisplay(in: v.bounds, to: b)
        let k = CGFloat(b.pixelsWide) / v.bounds.width
        return b.colorAt(x: Int(p.x * k), y: Int((v.isFlipped ? p.y : v.bounds.height - p.y) * k))?.hex ?? ""
    }
    func lookChecks() {
        main.run(.fonts); pump(0.2)
        guard let page = SettingsWindow.shared?.look else { return check("the page for fonts and colours", false) }
        func pick(_ s: String) { page.scheme.selectItem(at: Look.schemes.firstIndex { $0.0 == s } ?? 0); page.scheme.sendAction(page.scheme.action, to: page.scheme.target); pump(0.2) }
        let before = settings.fontSize
        pick("night"); check("a scheme fills in its colours", settings.look.scheme == "night" && page.wells.map(\.color.hex) == ["#ffa53a", "#0a1a3c", "#0f2148", "#fff27a", "#2a4a8c"], "\(page.wells.map(\.color.hex))")
        shot("look", newest())
        let t = main.active.table
        if t.numberOfRows > 5 {
            t.moveCursor(to: 0); pump(0.2)
            // A captured picture has a colour profile of its own, so rows are compared with each other.
            let c = (0...4).map { t.rowView(atRow: $0, makeIfNecessary: true).map { pixel($0, .init(x: 1, y: 2)) } ?? "none" }
            check("the lists show it", t.backgroundColor.hex == "#0a1a3c" && c[1] == c[3] && c[2] == c[4] && Set(c).count == 3, "\(c)")
        }
        shot("look-night", main.window)
        page.wells[1].color = NSColor(hex: "#ff9040")!; page.wells[1].sendAction(page.wells[1].action, to: page.wells[1].target); pump(0.1)
        check("a changed colour makes it the person's own", settings.look.scheme == "own" && settings.look.colours.back == "#ff9040" && page.scheme.value == "own"); check("and what cannot be read is said", !page.warning.isHidden)
        pick("paper"); check("a scheme can be read again", page.warning.isHidden && settings.look.colours.back == "#ff9040"); shot("look-paper", main.window)
        if let i = page.font.itemTitles.firstIndex(of: "Menlo") { page.font.selectItem(at: i); page.font.sendAction(page.font.action, to: page.font.target) }
        Store.shared.update { $0.fontSize = 18 }; pump(0.2); check("the font is used", Look.font(18).familyName == "Menlo" && t.rowHeight >= 25); shot("look-font", main.window)
        pick(""); Store.shared.update { $0.look = Look(); $0.fontSize = before }; pump(0.1); check("back to the system's", Look.now.shown == nil && t.backgroundColor == .controlBackgroundColor)
        newest().close()
    }
    func settingsChecks() {
        for t in ["General", "Appearance", "Files", "Programs", "Shortcuts", "Add-ons"] { SettingsWindow.show(tab: t); pump(0.2); shot("settings-\(t.lowercased())", newest()) }
        Store.shared.update { $0.shortcuts["makeDir"] = ["ctrl+m"] }; check("shortcuts can be changed", Command.lookup(Shortcut("ctrl+m")!) == .makeDir && Command.lookup(Shortcut("f7")!) == nil)
        let out = base + "/export.json"; try? Store.shared.write(to: out); Store.shared.update { $0.shortcuts = [:]; $0.density = "compact" }
        try? Store.shared.load(from: out); check("export and import", settings.shortcuts["makeDir"] == ["ctrl+m"] && settings.density == "regular")
        write(base + "/bad.json", "{\"x\": "); var threw = false; do { try Store.shared.load(from: base + "/bad.json") } catch { threw = true }; check("a damaged file is refused", threw && settings.shortcuts["makeDir"] == ["ctrl+m"])
        var seen: [Shortcut: Command] = [:]
        Store.shared.update { $0.shortcuts = [:] }
        for c in Command.allCases { for s in c.shortcuts { if let o = seen[s] { check("\(s.text) is used once", false, "\(o) and \(c)") }; seen[s] = c } }
        newest().close()
    }
}

/// The command pictures as plain pixels (BGRA, premultiplied) for the Windows app.
@MainActor func atlas(_ dir: String) {
    let all = Command.allCases.filter { $0.symbol != nil }.map(\.rawValue) + (0..<Tile.count).map { "tile\($0)" }
    var data = Data()
    // 20 points at every scaling step of Windows, from 80 % to 400 %
    for px in [16, 20, 25, 30, 35, 40, 45, 50, 60, 80] {
        for c in all {
            let g = CGContext(data: nil, width: px, height: px, bitsPerComponent: 8, bytesPerRow: px * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)!
            NSGraphicsContext.current = NSGraphicsContext(cgContext: g, flipped: false)
            if let n = c.hasPrefix("tile") ? Int(c.dropFirst(4)) : nil {
                g.scaleBy(x: CGFloat(px) / 18, y: CGFloat(px) / 18)
                Tile.draw(n, "")
            } else { Command(rawValue: c)?.icon(CGFloat(px))?.draw(in: .init(x: 0, y: 0, width: px, height: px)) }
            data.append(Data(bytes: g.data!, count: px * px * 4))
        }
    }
    try! data.write(to: URL(fileURLWithPath: dir + "/icons.raw"))
    try! all.joined(separator: "\n").write(toFile: dir + "/icons.txt", atomically: true, encoding: .utf8)
}

MainActor.assumeIsolated {
    Language.start()
    NSApplication.shared.setActivationPolicy(.accessory)
    NSApp.finishLaunching()
    let t = Test()
    if let d = ProcessInfo.processInfo.environment["BIFOLD_ATLAS"] { atlas(d); exit(0) }
    if let d = ProcessInfo.processInfo.environment["BIFOLD_TOUR"] { t.tour(d) } else if let d = ProcessInfo.processInfo.environment["BIFOLD_DEMO"] { t.demo(d) } else { t.run() }
    try? fm.removeItem(atPath: base)
    print("\(t.passed) passed, \(t.failures) failed")
    exit(t.failures == 0 ? 0 : 1)
}

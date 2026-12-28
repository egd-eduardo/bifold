// Pictures of every window for the tutorial videos, in the language of BIFOLD_LANGUAGE.
// BIFOLD_TOUR names a folder with sample files, made by the scripts of the video.
import AppKit
@testable import BifoldUI

/// Windows are drawn as if in front, whatever the person at the Mac is doing meanwhile.
extension NSWindow { @objc var tourYes: Bool { true } }
extension NSApplication { @objc var tourActive: Bool { true } }
private func lookActive() {
    let yes = class_getInstanceMethod(NSWindow.self, #selector(getter: NSWindow.tourYes))!
    for s in [#selector(getter: NSWindow.isKeyWindow), #selector(getter: NSWindow.isMainWindow)] { method_setImplementation(class_getInstanceMethod(NSWindow.self, s)!, method_getImplementation(yes)) }
    method_setImplementation(class_getInstanceMethod(NSApplication.self, #selector(getter: NSApplication.isActive))!, method_getImplementation(class_getInstanceMethod(NSApplication.self, #selector(getter: NSApplication.tourActive))!))
}

extension Test {
    private func pickWorkspace(_ title: String) { let m = main.workspaceMenu(); if let i = m.items.first(where: { $0.title == title }) { _ = i.target?.perform(i.action, with: i) } }
    private func text(_ i: Int, _ s: String) { field(i).stringValue = s }

    /// The bar of tabs sometimes comes out black, when it was not drawn yet: then once more.
    private func settingsShot(_ tab: String) {
        for _ in 0..<12 {
            SettingsWindow.show(tab: tab); pump(0.3); shot("settings-\(tab.lowercased())", newest())
            guard let shots, let b = NSBitmapImageRep(data: (try? Data(contentsOf: URL(fileURLWithPath: "\(shots)/settings-\(tab.lowercased())-light.png"))) ?? Data()) else { return }
            var black = 0
            for y in stride(from: 0, to: b.pixelsHigh / 4, by: 4) { for x in stride(from: 0, to: b.pixelsWide, by: 4) { if let c = b.colorAt(x: x, y: y), c.alphaComponent > 0.9, c.brightnessComponent < 0.03 { black += 1 } } }
            if black < 150 { return }
            newest().close(); pump(0.3)
        }
        check("the tabs of \(tab) are drawn", false)
    }

    func tour(_ d: String) {
        let projects = d + "/Projects", photos = d + "/Photos/Summer 2026", backup = d + "/Backup"
        lookActive(); Engine.start(); Store.shared.startHistory()
        Store.shared.update { ($0.left, $0.right) = (PanelState(tabs: [Location(projects)]), PanelState(tabs: [Location(backup)])) }
        main = MainWindow(); main.window.setFrameAutosaveName(""); main.window.setFrame(.init(x: 60, y: 60, width: 1240, height: 720), display: true); main.show()
        let p = main.left!, q = main.right!
        wait { p.listing != nil && q.listing != nil }; p.focus(); cursor("Notes.md"); shot("main", main.window)

        // Selecting, copying, conflict, undo
        for n in ["Budget 2027.csv", "Contract.pdf"] { p.listing?.select(p.listing!.find(n)!, true) }; p.marksChanged(); shot("selected", main.window)
        key("f5"); sheet("copy"); shot("copy", Sheet.current!.window); press(1); main.run(.unmarkAll)
        key("f7"); sheet("folder"); shot("folder", Sheet.current!.window); press(1)
        cursor("Notes.md"); key("f5"); sheet("copy"); press(); wait(4) { all(NSButton.self, Sheet.current?.window.contentView).contains { $0.title == tr("Replace") } }; shot("conflict", Sheet.current!.window); press(); idle()
        main.run(.undo); sheet("undo"); pump(0.3); shot("undo", Sheet.current!.window); press(); idle()
        main.run(.selectGroup); sheet("group"); shot("group", Sheet.current!.window); press(1)
        main.run(.filter); pump(0.3); shot("filter", main.window); main.window.makeFirstResponder(p.table); key("escape"); pump(0.2); p.focus()

        // Looking inside
        cursor("Notes.md"); Viewer.show(projects + "/Notes.md"); pump(0.4); shot("viewer", newest()); newest().close()
        let i = InfoWindow([projects + "/Contract.pdf"], main); i.present(); pump(0.4)
        for f in all(NSTextField.self, i.window.contentView) where f.stringValue.contains(NSUserName()) { f.stringValue = "anna · group staff" }
        shot("info", i.window); i.window.close()
        go(p, photos); p.focus(); cursor("Beach.jpg"); main.run(.togglePreview); pump(2)
        // Quick Look draws outside this program, so that a picture of the window lacks it: the same photo in the same place.
        let v = main.preview; let photo = NSImageView(image: NSImage(contentsOfFile: photos + "/Beach.jpg")!); photo.imageScaling = .scaleProportionallyUpOrDown; photo.frame = v.picture?.frame ?? v.bounds; v.addSubview(photo)
        shot("preview", main.window); photo.removeFromSuperview(); main.run(.togglePreview); pump(0.3)

        // Tabs and workspaces
        go(p, projects); p.focus(); main.run(.newTab); go(p, photos); main.run(.newTab); go(p, d + "/Films"); main.run(.lockTab); pump(0.2); shot("tabs", main.window)
        pickWorkspace(tr("Save as Workspace…")); sheet("workspace"); all(NSTextField.self, Sheet.current?.window.contentView).first { $0.isEditable }?.stringValue = tr("Photos"); shot("workspace", Sheet.current!.window); press(); pump(0.2)
        main.run(.lockTab); main.run(.closeTab); main.run(.closeTab); go(p, projects); p.focus()

        // Archives
        cursor("Website"); main.run(.pack); sheet("pack"); shot("pack", Sheet.current!.window); text(0, "Website"); press(); idle()
        q.focus(); q.reload(); cursor("Website.zip"); key("return"); wait { q.location.isArchive && q.listing?.find("Website") != nil }; cursor("Website"); key("return"); wait { q.location.inner == "Website" }; pump(0.2); shot("archive", main.window)
        go(q, backup); cursor("Website.zip"); main.run(.unpack); sheet("unpack"); shot("unpack", Sheet.current!.window); press(1); p.focus()

        // Tools
        let s = SearchWindow(d, main); s.present(); s.fill(name: "*.md", text: "garden"); s.toggle(); wait(5) { s.resultCount > 0 }; pump(0.4); shot("search", s.window); s.window.close()
        let c = SyncWindow(projects, backup, main); c.present(); wait(6) { !c.changes.isEmpty }; pump(0.2); shot("sync", c.window); c.window.close()
        let n = RenameWindow((try! fm.contentsOfDirectory(atPath: d + "/Photos/Camera")).sorted().filter { $0.hasPrefix("IMG") }.map { d + "/Photos/Camera/" + $0 }, main); n.present(); n.set(pattern: "Trip [C]"); pump(0.2); shot("rename", n.window); n.window.close()
        let k = ChecksumWindow(paths: [projects + "/Contract.pdf", projects + "/Notes.md"]); k.present(); pump(0.5); shot("checksums", k.window); k.window.close()
        let u = DuplicatesWindow(d + "/Photos", main); u.present(); pump(1); shot("duplicates", u.window); u.window.close()
        let e = UsageWindow(d, main); e.present(); wait { (e.node?.items.count ?? 0) > 2 }; pump(0.3); if let a = e.map.areas.first { e.map.select(a.0) }; shot("usage", e.window); e.window.close()
        cursor("Contract.pdf"); main.run(.split); sheet("split"); shot("split", Sheet.current!.window); press(1)

        // Commands
        main.window.makeKeyAndOrderFront(nil); p.focus(); main.run(.palette); wait(3) { Palette.current != nil }
        if let c = Palette.current { c.search.stringValue = String(tr("Select All").prefix(3)); c.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification)); shot("palette", c.window); _ = c.control(c.search, textView: NSTextView(), doCommandBy: #selector(NSResponder.cancelOperation(_:))) }
        main.run(.addons); pump(0.3); let w = newest(); all(NSButton.self, w.contentView).first { $0.title == tr("Add…") }?.performClick(nil); sheet("add-on"); text(0, "Zip for mail"); text(1, "/usr/bin/zip"); text(2, "Mail.zip %F"); shot("addon", Sheet.current!.window); press(1); w.close()

        // Misleading names
        go(p, d + "/Downloads"); p.focus(); shot("disguised", main.window); cursor("Invoice.pdf.exe"); key("return"); sheet("asks"); shot("disguised-open", Sheet.current!.window); press(0); pump(0.3)
        main.run(.unmarkAll); p.focus(); p.table.moveCursor(to: 0); main.run(.inspect); if let n = NSApp.windows.compactMap({ $0.delegate as? InspectWindow }).last { wait(5) { n.done }; shot("inspect", n.window); n.window.close() }
        let h = HistoryWindow.show(main); h.select(0); pump(0.2); shot("history", h.window); h.window.close()

        // Settings and updates
        for t in ["General", "Appearance", "Files", "Programs", "Shortcuts", "Add-ons"] { settingsShot(t) }; newest().close()
        Updates.start(main, firstTime: false); if wait(2, { Sheet.current != nil }) { shot("update-ask", Sheet.current!.window); press(1) }
        go(p, projects); p.focus()
        if let r = ProcessInfo.processInfo.environment["BIFOLD_RCLONE"] { tourServers(r, d) }
    }
    private func tourServers(_ rclone: String, _ d: String) {
        let p = main.left!
        Servers.secret = { "only for these tests, not secret" }; Servers.installed = []
        main.run(.connect); sheet("setup"); shot("setup", Sheet.current!.window); press(1); pump(0.2)
        Servers.installed = [rclone]
        for id in Service.all.map(\.id) { ConnectSheet.show(main, id); wait { ConnectSheet.current != nil }; shot("connect-\(id)", Sheet.current!.window); press(1); pump(0.1) }
        ConnectSheet.show(main, "drive", values: ["name": "My Drive"]); wait { ConnectSheet.current != nil }; let form = ConnectSheet.current!, google = base + "/client.json"
        form.explain(); pump(0.2); shot("google-steps", Sheet.current!.window)
        // Where each step stands, from the top, as parts of the height
        if let shots, let v = Sheet.current?.window.contentView?.superview {
            let at = all(NSButton.self, v).filter { $0.title == tr("Open") }.map { b -> Double in let r = b.convert(b.bounds, to: v); return 1 - r.midY / v.bounds.height }.sorted()
            try? JSONSerialization.data(withJSONObject: at).write(to: URL(fileURLWithPath: shots + "/google-steps.json"))
        }
        press(1); pump(0.2)
        write(google, "{\"installed\":{\"client_id\":\"1234567890-example.apps.googleusercontent.com\",\"client_secret\":\"only-an-example\"}}"); form.load(google); pump(0.3); shot("google", Sheet.current!.window); press(1); pump(0.2)
        let s = Process(), port = 20000 + Int(getpid()) % 20000
        s.executableURL = URL(fileURLWithPath: rclone); s.arguments = ["serve", "sftp", "--config", "/dev/null", "--addr", "127.0.0.1:\(port)", "--user", "anna", "--pass", "test only", d + "/Server"]
        (s.standardOutput, s.standardError) = (FileHandle.nullDevice, FileHandle.nullDevice); try! s.run(); defer { s.terminate() }; pump(1)
        ConnectSheet.show(main); wait { ConnectSheet.current != nil }
        for (k, v) in [("name", "Office"), ("host", "127.0.0.1"), ("port", "\(port)"), ("user", "anna"), ("pass", "test only")] { ConnectSheet.current?.set(k, v) }
        press(); wait(15) { Sheet.current?.window.accessibilityLabel() == tr("Is this the right server?") }; shot("hostkey", Sheet.current!.window); press()
        check("connected", wait(20) { p.location.path == "remote://Office" && (p.listing?.count ?? 0) > 1 }); idle(); shot("server", main.window)
    }
}

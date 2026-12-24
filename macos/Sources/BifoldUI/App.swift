import AppKit

@MainActor
public final class AppDelegate: NSObject, NSApplicationDelegate {
    public private(set) var main: MainWindow!
    public func applicationDidFinishLaunching(_: Notification) {
        Engine.start()
        // Explanations appear sooner than the system's one and a half seconds.
        UserDefaults.standard.register(defaults: ["NSInitialToolTipDelay": 250])
        main = MainWindow()
        main.show()
        NSApp.activate(ignoringOtherApps: true)
    }
    public func applicationShouldTerminate(_: NSApplication) -> NSApplication.TerminateReply {
        let n = OperationManager.shared.active.count
        if n > 0 {
            let a = NSAlert()
            a.messageText = "\(count(n, "operation")) still running"
            a.informativeText = "If you quit now, the work stops. Files already finished stay in place and no half-written files are left behind."
            a.addButton(withTitle: "Keep Working")
            a.addButton(withTitle: "Stop and Quit")
            if a.runModal() == .alertFirstButtonReturn { return .terminateCancel }
            OperationManager.shared.active.forEach { $0.job?.cancel() }
            // Give the engine a moment to remove temporary files.
            waitForJobs(50)
            return .terminateLater
        }
        return .terminateNow
    }
    private func waitForJobs(_ tries: Int) {
        if OperationManager.shared.active.isEmpty || tries == 0 { return NSApp.reply(toApplicationShouldTerminate: true) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { MainActor.assumeIsolated { self.waitForJobs(tries - 1) } }
    }
    public func applicationWillTerminate(_: Notification) {
        main?.saveSession()
        Temp.clean()
    }
    /// Folders dropped on the Dock icon or opened with Bifold.
    public func application(_: NSApplication, open urls: [URL]) {
        for u in urls { main?.active.goTyped(u.path) }
    }
    @objc func about(_: Any?) {
        let style = NSMutableParagraphStyle()
        style.alignment = .center
        let text = NSAttributedString(string: "Created by Eduardo Dias.\nMany parts were made using AI.", attributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: NSColor.labelColor, .paragraphStyle: style])
        NSApp.orderFrontStandardAboutPanel(options: [.credits: text])
    }
    public func applicationSupportsSecureRestorableState(_: NSApplication) -> Bool { true }
}

@MainActor
enum AppMenu {
    static func install(_ m: MainWindow) {
        let bar = NSMenu()
        func add(_ t: String, _ items: [NSMenuItem]) -> NSMenu {
            let s = NSMenu(title: t)
            items.forEach(s.addItem)
            let i = NSMenuItem()
            i.submenu = s
            bar.addItem(i)
            return s
        }
        func std(_ t: String, _ a: Selector, _ k: String = "", _ mods: NSEvent.ModifierFlags = .command) -> NSMenuItem {
            let i = NSMenuItem(title: t, action: a, keyEquivalent: k)
            i.keyEquivalentModifierMask = mods
            return i
        }
        let services = NSMenuItem(title: "Services", action: nil, keyEquivalent: "")
        services.submenu = NSMenu()
        NSApp.servicesMenu = services.submenu
        // ⌘, and ⌘Q are what people look for here, whatever comes first in the list.
        func app(_ c: Command) -> NSMenuItem {
            let i = m.menuItem(c)
            if let s = c.shortcuts.first(where: { $0.flags.contains(.command) }) { (i.keyEquivalent, i.keyEquivalentModifierMask) = (s.menuEquivalent ?? "", s.flags) }
            return i
        }
        _ = add("Bifold", [
            std("About Bifold", #selector(AppDelegate.about(_:))), .separator(), app(.settings), .separator(), services, .separator(),
            std("Hide Bifold", #selector(NSApplication.hide(_:)), "h"), std("Hide Others", #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option]),
            std("Show All", #selector(NSApplication.unhideAllApplications(_:))), .separator(), app(.quit),
        ])
        for (t, items) in Command.menus {
            let s = add(t, items.map { $0.map(m.menuItem) ?? .separator() })
            if t == "File" {
                _ = add("Edit", [
                    std("Undo", Selector(("undo:")), "z"), std("Redo", Selector(("redo:")), "z", [.command, .shift]), .separator(),
                    std("Cut", #selector(NSText.cut(_:)), "x"), std("Copy", #selector(NSText.copy(_:)), "c"), std("Paste", #selector(NSText.paste(_:)), "v"),
                    std("Move Copied Items Here", #selector(FileTable.pasteAndMove(_:)), "v", [.command, .option]), .separator(),
                    find("Find Next", 2, "g"),
                ])
            }
            if t == "View" {
                s.addItem(.separator())
                s.addItem(std("Enter Full Screen", #selector(NSWindow.toggleFullScreen(_:)), "f", [.command, .control]))
            }
        }
        NSApp.windowsMenu = add("Window", [std("Minimise", #selector(NSWindow.performMiniaturize(_:)), "m"), std("Zoom", #selector(NSWindow.performZoom(_:))), .separator(), std("Close", #selector(NSWindow.performClose(_:)), "w")])
        NSApp.helpMenu = add("Help", [m.menuItem(.shortcuts)])
        NSApp.mainMenu = bar
    }
    private static func find(_ t: String, _ tag: Int, _ k: String) -> NSMenuItem {
        let i = NSMenuItem(title: t, action: #selector(NSTextView.performFindPanelAction(_:)), keyEquivalent: k)
        i.tag = tag
        return i
    }
}

@MainActor
public enum Main {
    public static func run() {
        let app = NSApplication.shared
        let d = AppDelegate()
        app.delegate = d
        app.setActivationPolicy(.regular)
        withExtendedLifetime(d) { app.run() }
    }
}

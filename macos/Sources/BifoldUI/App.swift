import AppKit
import CBifold

@MainActor
public final class AppDelegate: NSObject, NSApplicationDelegate {
    public private(set) var main: MainWindow!
    public func applicationDidFinishLaunching(_: Notification) {
        Engine.start()
        let firstTime = !FileManager.default.fileExists(atPath: Store.file)
        Store.shared.startHistory()
        // Explanations appear sooner than the system's one and a half seconds.
        UserDefaults.standard.register(defaults: ["NSInitialToolTipDelay": 250])
        main = MainWindow()
        main.show()
        NSApp.activate(ignoringOtherApps: true)
        Past.offerToContinue(main)
        Updates.start(main, firstTime: firstTime)
    }
    public func applicationShouldTerminate(_: NSApplication) -> NSApplication.TerminateReply {
        let n = OperationManager.shared.active.count { !$0.outlives }
        if n > 0 {
            let a = NSAlert()
            a.messageText = tr("{} still running", count(n, "operation"))
            a.informativeText = tr("If you quit now, the work stops. Files already finished stay in place and no half-written files are left behind.")
            a.addButton(withTitle: tr("Keep Working"))
            a.addButton(withTitle: tr("Stop and Quit"))
            if a.runModal() == .alertFirstButtonReturn { return .terminateCancel }
            OperationManager.shared.active.filter { !$0.outlives }.forEach { $0.job?.cancel() }
            // Give the engine a moment to remove temporary files.
            waitForJobs(50)
            return .terminateLater
        }
        return .terminateNow
    }
    private func waitForJobs(_ tries: Int) {
        if OperationManager.shared.active.allSatisfy(\.outlives) || tries == 0 { return NSApp.reply(toApplicationShouldTerminate: true) }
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
        let text = NSAttributedString(string: tr("Created by Eduardo Dias.\nMany parts were made using AI."), attributes: [.font: NSFont.systemFont(ofSize: 11), .foregroundColor: NSColor.labelColor, .paragraphStyle: style])
        NSApp.orderFrontStandardAboutPanel(options: [.credits: text])
    }
    public func applicationSupportsSecureRestorableState(_: NSApplication) -> Bool { true }
}

@MainActor
enum AppMenu {
    static func install(_ m: MainWindow) {
        let bar = NSMenu()
        // The other systems underline a letter of these; “_” stands before it.
        func menuTitle(_ t: String) -> String { tr(t).replacingOccurrences(of: "_", with: "") }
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
        let services = NSMenuItem(title: tr("Services"), action: nil, keyEquivalent: "")
        services.submenu = NSMenu()
        NSApp.servicesMenu = services.submenu
        // ⌘, and ⌘Q are what people look for here, whatever comes first in the list.
        func app(_ c: Command) -> NSMenuItem {
            let i = m.menuItem(c)
            if let s = c.shortcuts.first(where: { $0.flags.contains(.command) }) { (i.keyEquivalent, i.keyEquivalentModifierMask) = (s.menuEquivalent ?? "", s.flags) }
            return i
        }
        _ = add("Bifold", [
            std(tr("About Bifold"), #selector(AppDelegate.about(_:))), app(.update), .separator(), app(.settings), .separator(), services, .separator(),
            std(tr("Hide Bifold"), #selector(NSApplication.hide(_:)), "h"), std(tr("Hide Others"), #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option]),
            std(tr("Show All"), #selector(NSApplication.unhideAllApplications(_:))), .separator(), app(.quit),
        ])
        for (t, items) in Command.menus {
            let s = add(menuTitle("_" + t), items.map { $0.map(m.menuItem) ?? .separator() })
            if t == "File" {
                _ = add(menuTitle(tr("_Edit")), [
                    app(.undo), app(.redo), app(.operations), .separator(),
                    std(tr("Cut"), #selector(NSText.cut(_:)), "x"), std(tr("Copy"), #selector(NSText.copy(_:)), "c"), std(tr("Paste"), #selector(NSText.paste(_:)), "v"),
                    std(tr("Move Copied Items Here"), #selector(FileTable.pasteAndMove(_:)), "v", [.command, .option]), .separator(),
                    find(tr("Find Next"), 2, "g"),
                ])
            }
            if t == "Tools" { Addon.active.map(m.menuItem).forEach(s.addItem) }
            if t == "View" {
                s.addItem(.separator())
                s.addItem(std(tr("Enter Full Screen"), #selector(NSWindow.toggleFullScreen(_:)), "f", [.command, .control]))
            }
        }
        NSApp.windowsMenu = add(menuTitle(tr("_Window")), [std(tr("Minimise"), #selector(NSWindow.performMiniaturize(_:)), "m"), std(tr("Zoom"), #selector(NSWindow.performZoom(_:))), .separator(), std(tr("Close"), #selector(NSWindow.performClose(_:)), "w")])
        NSApp.helpMenu = add(menuTitle(tr("_Help")), [m.menuItem(.help), m.menuItem(.shortcuts)])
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
    /// Ends the program if it was started as the helper of a running Bifold.
    public nonisolated static func serve() {
        let code = bf_admin_serve()
        if code >= 0 { exit(code) }
    }
    public static func run() {
        Language.start()
        let app = NSApplication.shared
        let d = AppDelegate()
        app.delegate = d
        app.setActivationPolicy(.regular)
        withExtendedLifetime(d) { app.run() }
    }
}

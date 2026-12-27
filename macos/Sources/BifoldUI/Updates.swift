import AppKit

/// Newer versions of Bifold: the questions about them, and what follows.
/// The engine finds, checks and installs them.
@MainActor
enum Updates {
    /// This app, and where newer ones come from. Tests put others here.
    static var exe = Bundle.main.executablePath ?? ""
    static var version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? ""
    static var from: JSON?
    static var open: (URL) -> Void = { NSWorkspace.shared.open($0) }
    static var quit: () -> Void = { NSApp.terminate(nil) }

    private static let day = 24.0 * 60 * 60
    private static let page = URL(string: "https://github.com/egd-eduardo/bifold/releases/latest")!
    private static var place: String { (Store.file as NSString).deletingLastPathComponent + "/updates" }
    private static var now: Double { Date().timeIntervalSince1970 }
    private static func args(_ more: JSON) -> JSON { more.merging(from.map { ["from": $0] } ?? [:]) { a, _ in a } }

    /// When Bifold opens. Whoever has just met it is not asked yet.
    static func start(_ m: MainWindow, firstTime: Bool) {
        _ = try? Engine.call("started", ["exe": exe, "dir": place])
        guard !firstTime else { return }
        whenFree {
            if settings.updates.isEmpty { return ask(m) }
            // A clock that was wrong for a while must not put it off for years.
            if settings.updates == "daily", settings.nextLook <= now || settings.nextLook > now + 8 * day { look(m, asked: false) }
        }
    }
    /// Never on top of another question
    private static func whenFree(_ f: @escaping @MainActor () -> Void) {
        if Sheet.current == nil { return f() }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { MainActor.assumeIsolated { whenFree(f) } }
    }
    /// Once. The answer can be changed in Settings.
    static func ask(_ m: MainWindow) {
        Sheet.show(on: m.window, tr("Look for new versions?"), tr("Bifold can look on GitHub once a day, when it opens. GitHub sees the address of your internet connection, as every website does. Bifold sends nothing about you or your files, and installs nothing without asking.\n\nYou can change this in Settings, or look yourself with “Check for Updates”."),
                   buttons: [tr("Look Daily"), tr("Do Not Look")], symbol: "arrow.down.circle") {
            let yes = $0 == 0
            Store.shared.update { $0.updates = yes ? "daily" : "never" }
            if yes { look(m, asked: false) }
        }
    }
    /// `asked`: somebody waits for the answer. Otherwise only good news is told.
    static func look(_ m: MainWindow, asked: Bool) {
        let failed: (EngineError) -> Bool = { e in
            if asked { Sheet.error(on: m.window, tr("Bifold could not look for a new version"), e) }
            return true
        }
        // Quitting need not wait for it.
        OperationManager.shared.run(tr("Check for updates"), "find_update", args(["exe": exe, "now": version]), window: m.window, retry: failed, outlives: true, quiet: !asked) { r in
            guard let r else { return }
            Store.shared.update { $0.nextLook = now + day }
            if let u = r as? JSON { asked ? offer(m, u) : whenFree { offer(m, u) } } else if asked {
                Sheet.show(on: m.window, tr("Bifold {} is the newest version", version), buttons: ["OK"], symbol: "checkmark.circle") { _ in }
            }
        }
    }
    static func offer(_ m: MainWindow, _ u: JSON) {
        let new = u["version"] as? String ?? "", size = (u["size"] as? NSNumber)?.int64Value ?? 0, itself = u["way"] as? String == "app"
        let what = itself ? tr("Bifold downloads {} and checks that it comes from the author. Then it closes, and opens again as the new version. Your tabs and settings stay.", bytes(size)) : tr("This copy cannot replace itself. The new version is on GitHub.")
        Sheet.show(on: m.window, tr("Bifold {} is available", new), tr("You have version {}.", version) + "\n\n" + what,
                   buttons: itself ? [tr("Update"), tr("What Is New"), tr("Not Now")] : [tr("Open GitHub"), tr("Not Now")], symbol: "arrow.down.circle") {
            switch $0 {
            case 0 where itself: fetch(m, u, new)
            case 0: open(page)
            case 1 where itself:
                open(page)
                offer(m, u)
            // Not every day again
            default: Store.shared.update { $0.nextLook = now + 7 * day }
            }
        }
    }
    private static func fetch(_ m: MainWindow, _ u: JSON, _ new: String) {
        OperationManager.shared.run(tr("Download Bifold {}", new), "fetch_update", args(["update": u, "dir": place]), window: m.window, retry: { failed(m, $0) }) { r in
            if let file = r as? String { install(m, u, new, file) }
        }
    }
    private static func failed(_ m: MainWindow, _ e: EngineError) -> Bool {
        Sheet.error(on: m.window, tr("Bifold was not updated"), e)
        return true
    }
    private static func install(_ m: MainWindow, _ u: JSON, _ new: String, _ file: String) {
        guard OperationManager.shared.active.allSatisfy(\.outlives) else {
            return Sheet.show(on: m.window, tr("Other work is still running"), tr("The new version is downloaded. When the work has finished, choose “Check for Updates” again to install it."), buttons: ["OK"]) { _ in }
        }
        OperationManager.shared.run(tr("Install Bifold {}", new), "install_update", ["update": u, "file": file, "exe": exe], window: m.window, retry: { failed(m, $0) }) { r in
            guard r != nil else { return }
            do {
                try Engine.call("reopen", ["exe": exe])
                quit()
            } catch { Sheet.error(on: m.window, tr("Bifold was not updated"), error) }
        }
    }
}

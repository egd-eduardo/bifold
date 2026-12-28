import AppKit

struct Column: Codable, Equatable {
    var id: String
    var width: Double
    var visible: Bool
    static let titles = ["name": "Name", "ext": "Extension", "size": "Size", "modified": "Date Modified", "created": "Date Created", "mode": "Permissions"]
}
/// Which program views or edits files of certain types.
struct Association: Codable, Equatable {
    var extensions = ""
    var forEditing = false
    var program = ""
    var arguments = "%1"
}
struct PanelState: Codable, Equatable {
    var tabs: [Location] = []
    var active = 0
    /// Positions of the locked tabs. Optional, as older settings do not have it.
    var locked: [Int]?
}
/// Both panels with all their tabs, under a name.
struct Workspace: Codable, Equatable {
    var name = ""
    var left = PanelState()
    var right = PanelState()
    var split = 0.5
    func shows(_ o: Workspace) -> Bool { left == o.left && right == o.right }
}

struct Settings: Codable, Equatable {
    var bifold = 1
    /// Such as "pt"; empty for the language of the Mac.
    var language = ""
    var theme = "system"
    var density = "regular"
    var fontSize = 13.0
    var look = Look()
    var showHidden = false
    var showFunctionBar = true
    var showToolbar = true
    var toolbar = ButtonBar.standard
    var showCentre = true
    /// The file under the cursor, beside the panels.
    var showPreview = false
    var previewWidth = 320.0
    var centre = ButtonBar.centre
    /// Buttons stay where they are.
    var lockBars = true
    var spaceOpensQuickLook = false
    var columns = [
        Column(id: "name", width: 300, visible: true), Column(id: "ext", width: 60, visible: false),
        Column(id: "size", width: 80, visible: true), Column(id: "modified", width: 150, visible: true),
        Column(id: "created", width: 150, visible: false), Column(id: "mode", width: 90, visible: false),
    ]
    var sortKey = "name"
    var sortDescending = false
    var startLeft = ""
    var startRight = ""
    var left = PanelState()
    var right = PanelState()
    var split = 0.5
    var favourites: [String] = []
    var workspaces: [Workspace] = []
    /// The one opened or saved last; empty for none.
    var workspace = ""
    /// What was open before a workspace took its place. Without tabs: nothing.
    var beforeWorkspace = Workspace()
    /// Names only, for the menu; how to connect is kept elsewhere, encrypted.
    var servers: [String] = []
    var confirmTrash = true
    var conflict = "ask"
    var verifyCopies = false
    /// For undoing what replaced them.
    var keepReplaced = true
    /// How far these settings have followed the program.
    var revision = 0
    /// Whether to look for new versions: "daily" or "never"; empty until somebody was asked.
    var updates = ""
    /// Not before this time, in seconds since 1970
    var nextLook = 0.0
    var openArchives = true
    var archiveFormat = "zip"
    var archiveLevel = 6
    var searchHidden = false
    var searchArchives = false
    var searchLimit = 10_000
    var editor = ""
    var associations: [Association] = []
    var shortcuts: [String: [String]] = [:]
    /// Commands of the person's own.
    var addons: [Addon] = []

    var rowHeight: CGFloat { ["compact": 20, "comfortable": 28][density] ?? 24 }
}

@MainActor
public final class Store {
    public static let shared = Store()
    static let changed = Notification.Name("BifoldSettingsChanged")

    /// Overridable so that tests never touch a person's real settings.
    public nonisolated(unsafe) static var file: String = {
        ProcessInfo.processInfo.environment["BIFOLD_SETTINGS"]
            ?? NSHomeDirectory() + "/Library/Application Support/Bifold/settings.json"
    }()

    private(set) var value: Settings
    private var saving = false

    private init() {
        value = Self.merge((try? Engine.call("load_settings", ["path": Self.file])) ?? [:])
    }
    /// Take known, well-formed keys and defaults for the rest, so one bad or
    /// unknown entry never discards the whole file.
    private static func merge(_ any: Any) -> Settings {
        let given = any as? JSON ?? [:]
        var all = jsonObject(Settings()) as? JSON ?? [:]
        for (k, v) in given where all[k] != nil {
            var trial = all
            trial[k] = v
            if fromJSON(Settings.self, trial) != nil { all = trial }
        }
        var s = fromJSON(Settings.self, all) ?? Settings()
        for c in Settings().columns where !s.columns.contains(where: { $0.id == c.id }) { s.columns.append(c) }
        s.columns.removeAll { Column.titles[$0.id] == nil }
        // These buttons came later than some people's toolbar.
        if s.revision < 1, !s.toolbar.contains("undo"), let i = s.toolbar.firstIndex(of: "operations") { s.toolbar.insert("undo", at: i) }
        if s.revision < 2, !s.toolbar.contains("togglePreview"), let i = s.toolbar.firstIndex(of: "quickLook") { s.toolbar.insert("togglePreview", at: i + 1) }
        s.revision = 2
        return s
    }

    /// What was done is remembered beside the settings.
    func startHistory() {
        let dir = (Self.file as NSString).deletingLastPathComponent + "/history"
        do { try Engine.call("configure_history", ["dir": dir, "keep": value.keepReplaced]) } catch { NSLog("Bifold: there is no history: \(error.localizedDescription)") }
    }
    func update(notify: Bool = true, _ f: (inout Settings) -> Void) {
        let old = value
        f(&value)
        guard value != old else { return }
        if value.keepReplaced != old.keepReplaced { startHistory() }
        if notify { NotificationCenter.default.post(name: Self.changed, object: nil) }
        guard !saving else { return }
        saving = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { MainActor.assumeIsolated { self.saveNow() } }
    }
    func saveNow() {
        saving = false
        do { try write(to: Self.file) } catch { NSLog("Bifold: settings were not saved: \(error.localizedDescription)") }
    }
    func write(to path: String) throws { try Engine.call("save_settings", ["path": path, "value": jsonObject(value)]) }
    func load(from path: String) throws {
        let v = Self.merge(try Engine.call("import_settings", ["path": path]))
        update { $0 = v }
    }
}
@MainActor var settings: Settings { Store.shared.value }

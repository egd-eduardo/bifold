import AppKit
import CryptoKit
import Security

/// Connections to servers. The engine does the work with rclone, which is
/// fetched once, when someone first asks for a connection.
enum Servers {
    static let version = "1.76.1"
    #if arch(arm64)
    private static let build = (name: "osx-arm64", sha256: "f8a11796fca19cf93e8f2ea9975c63ce976b48975af3f3ccf734441479eac292")
    #else
    private static let build = (name: "osx-amd64", sha256: "e87e6578a46f1f4fc6c47f06cc998b738c6ef4499ead8409f1a85fef63386213")
    #endif
    /// Tests replace these, so that they touch neither the network nor the keychain.
    nonisolated(unsafe) static var source = URL(string: "https://downloads.rclone.org/v\(version)/rclone-v\(version)-\(build.name).zip")!
    nonisolated(unsafe) static var sha256 = build.sha256
    nonisolated(unsafe) static var secret: () throws -> String = keychainSecret
    nonisolated(unsafe) static var installed = ["/opt/homebrew/bin/rclone", "/usr/local/bin/rclone"]
    static var folder: String { ((Store.file as NSString).deletingLastPathComponent as NSString).appendingPathComponent(tr("Servers")) }
    private static var own: String { "\(folder)/rclone-\(version)/rclone" }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var ready = false
    static let notSetUp = "not_set_up"

    /// Make the engine ready. Call from a background queue: it may wait for the keychain.
    static func prepare() throws {
        lock.lock()
        defer { lock.unlock() }
        guard !ready else { return }
        var last = EngineError(kind: notSetUp, message: tr("Connections to servers are not set up yet.\nChoose Go › Connect to Server to begin."))
        for p in [own] + installed where FileManager.default.isExecutableFile(atPath: p) {
            do {
                try Engine.call("configure_remotes", ["program": p, "dir": folder, "secret": try secret()])
                ready = true
                return
            } catch let e as EngineError { last = EngineError(kind: e.kind == "unsupported" ? notSetUp : e.kind, message: e.message) }
        }
        throw last
    }

    /// Download rclone, check that it is exactly the file it should be, and unpack it.
    static func install(_ done: @escaping @MainActor (EngineError?) -> Void) -> URLSessionTask {
        let t = URLSession(configuration: .ephemeral).downloadTask(with: source) { file, reply, error in
            var failure: EngineError?
            do {
                if let error { throw error }
                guard let file, (reply as? HTTPURLResponse)?.statusCode ?? 200 == 200 else { throw EngineError(message: tr("The download is not available at the moment.")) }
                try unpack(file, sha256: sha256)
            } catch { failure = error as? EngineError ?? EngineError(kind: (error as? URLError)?.code == .cancelled ? "cancelled" : "io", message: error.localizedDescription) }
            DispatchQueue.main.async { [failure] in MainActor.assumeIsolated { done(failure) } }
        }
        t.resume()
        return t
    }
    static func unpack(_ zip: URL, sha256: String) throws {
        let data = try Data(contentsOf: zip, options: .mappedIfSafe)
        guard SHA256.hash(data: data).map({ String(format: "%02x", $0) }).joined() == sha256 else {
            throw EngineError(kind: "unsafe", message: tr("The download is not the expected file, so it was not used."))
        }
        let fm = FileManager.default, work = "\(folder)/unpack-\(UUID().uuidString)"
        try fm.createDirectory(atPath: work, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        defer { try? fm.removeItem(atPath: work) }
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        p.arguments = ["-x", "-k", zip.path, work]
        try p.run()
        p.waitUntilExit()
        guard p.terminationStatus == 0, let inner = try fm.contentsOfDirectory(atPath: work).first(where: { fm.fileExists(atPath: "\(work)/\($0)/rclone") }) else {
            throw EngineError(message: tr("The download could not be unpacked."))
        }
        let home = (own as NSString).deletingLastPathComponent
        try fm.createDirectory(atPath: home, withIntermediateDirectories: true)
        if fm.fileExists(atPath: own) { try fm.removeItem(atPath: own) }
        try fm.moveItem(atPath: "\(work)/\(inner)/rclone", toPath: own)
        try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: own)
    }

    /// The key to the saved sign-in details. It exists only in the user's keychain.
    static func keychainSecret() throws -> String {
        let item: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "Bifold", kSecAttrAccount as String: "Server connections"]
        var found: CFTypeRef?
        let s = SecItemCopyMatching(item.merging([kSecReturnData as String: true]) { a, _ in a } as CFDictionary, &found)
        if s == errSecSuccess, let d = found as? Data { return String(decoding: d, as: UTF8.self) }
        guard s == errSecItemNotFound else { throw refused(s) }
        var random = [UInt8](repeating: 0, count: 32)
        guard SecRandomCopyBytes(kSecRandomDefault, random.count, &random) == errSecSuccess else { throw EngineError(message: tr("No secure random number is available.")) }
        let new = Data(random).base64EncodedString()
        let a = SecItemAdd(item.merging([kSecValueData as String: Data(new.utf8), kSecAttrLabel as String: "Bifold server connections"]) { a, _ in a } as CFDictionary, nil)
        guard a == errSecSuccess else { throw refused(a) }
        return new
    }
    private static func refused(_ s: OSStatus) -> EngineError {
        EngineError(kind: "permission_denied", message: tr("Bifold needs its entry in your keychain to open your connections. {}", SecCopyErrorMessageString(s, nil) as String? ?? ""))
    }

    /// Cloud folders that their own apps keep on this Mac. They need no connection.
    static func localClouds() -> [(String, String)] {
        let fm = FileManager.default, base = NSHomeDirectory() + "/Library/CloudStorage", icloud = NSHomeDirectory() + "/Library/Mobile Documents/com~apple~CloudDocs"
        let others = ((try? fm.contentsOfDirectory(atPath: base)) ?? []).filter { !$0.hasPrefix(".") }.sorted().map { ($0.replacingOccurrences(of: "-", with: " – "), "\(base)/\($0)") }
        return (fm.fileExists(atPath: icloud) ? [("iCloud Drive", icloud)] : []) + others
    }
}

/// A kind of server and what it asks for.
struct Service {
    struct Field {
        let key: String, title: String
        var hint = "", value = "", secret = false, optional = false
        var choices: [(String, String)] = []
    }
    let id: String, title: String, kind: String
    var fields: [Field] = []
    var fixed: [String: String] = [:]
    /// Signs in on the provider's own page, in the browser.
    var browser = false

    static let all = [
        Service(id: "sftp", title: "SFTP (SSH server)", kind: "sftp", fields: [
            Field(key: "host", title: tr("Server"), hint: "server.example.com"), Field(key: "port", title: tr("Port"), value: "22"), Field(key: "user", title: tr("User name")),
            Field(key: "pass", title: tr("Password"), hint: tr("Empty to use a key"), secret: true, optional: true),
            Field(key: "key_file", title: tr("Key file"), hint: tr("~/.ssh/id_ed25519, or empty for the SSH agent"), optional: true), Field(key: "key_file_pass", title: tr("Key passphrase"), secret: true, optional: true),
            Field(key: "folder", title: tr("Start in"), hint: tr("Your home folder; / for the whole server"), optional: true),
        ]),
        Service(id: "drive", title: "Google Drive", kind: "drive", fields: [
            Field(key: "client_id", title: tr("Own client ID"), hint: tr("Optional"), optional: true), Field(key: "client_secret", title: tr("Client secret"), hint: tr("Optional"), secret: true, optional: true),
        ], fixed: ["scope": "drive"], browser: true),
        Service(id: "onedrive", title: "OneDrive", kind: "onedrive", browser: true),
        Service(id: "dropbox", title: "Dropbox", kind: "dropbox", browser: true),
        Service(id: "s3", title: tr("S3 storage"), kind: "s3", fields: [
            Field(key: "provider", title: tr("Provider"), choices: [("AWS", "Amazon S3"), ("Cloudflare", "Cloudflare R2"), ("Wasabi", "Wasabi"), ("DigitalOcean", "DigitalOcean Spaces"), ("Minio", "MinIO"), (tr("Other"), tr("Other"))]),
            Field(key: "endpoint", title: tr("Endpoint"), hint: tr("Empty for Amazon"), optional: true), Field(key: "region", title: tr("Region"), hint: "eu-west-1", optional: true),
            Field(key: "access_key_id", title: tr("Access key ID")), Field(key: "secret_access_key", title: tr("Secret access key"), secret: true),
            Field(key: "folder", title: tr("Bucket"), hint: tr("Empty to list all buckets"), optional: true),
        ], fixed: ["directory_markers": "true", "no_check_bucket": "true"]),
        Service(id: "webdav", title: tr("WebDAV and Nextcloud"), kind: "webdav", fields: [
            Field(key: "url", title: tr("Address"), hint: "https://cloud.example.com/remote.php/dav/files/name"),
            Field(key: "vendor", title: tr("Server type"), choices: [("nextcloud", "Nextcloud"), ("owncloud", "ownCloud"), ("other", tr("Other"))]),
            Field(key: "user", title: tr("User name")), Field(key: "pass", title: tr("Password"), secret: true),
        ]),
        Service(id: "ftp", title: "FTP", kind: "ftp", fields: [
            Field(key: "host", title: tr("Server"), hint: "ftp.example.com"), Field(key: "port", title: tr("Port"), value: "21"), Field(key: "user", title: tr("User name")), Field(key: "pass", title: tr("Password"), secret: true),
            Field(key: "explicit_tls", title: tr("Encryption"), choices: [("true", tr("Required (TLS)")), ("false", tr("None – password is sent readable"))]),
            Field(key: "folder", title: tr("Start in"), optional: true),
        ]),
    ]
}

/// Go › Connect to Server.
@MainActor
final class ConnectSheet: NSObject {
    private let main: MainWindow
    private let kind: NSPopUpButton, name = field("", tr("How it is called in Bifold"))
    private let box = NSView()
    private(set) var inputs: [String: NSControl] = [:]
    private(set) static var current: ConnectSheet?

    static func show(_ m: MainWindow, _ service: String = "sftp", values: [String: String] = [:]) {
        DispatchQueue.global(qos: .userInitiated).async {
            let r = Result { try Servers.prepare() }
            DispatchQueue.main.async { MainActor.assumeIsolated {
                switch r {
                case .success: ConnectSheet(m, service, values).present()
                case .failure(let e as EngineError) where e.kind == Servers.notSetUp: offerSetup(m) { show(m, service, values: values) }
                case .failure(let e): Sheet.error(on: m.window, tr("Connections are not available"), e)
                }
            } }
        }
    }
    private static func offerSetup(_ m: MainWindow, _ then: @escaping () -> Void) {
        Sheet.show(on: m.window, tr("Set up connections to servers?"), tr("Bifold connects with rclone {}, a free, open source program. It is downloaded once from rclone.org (33 MB) and checked before use. Bifold downloads nothing else.", Servers.version),
                   buttons: [tr("Download"), tr("Cancel")], symbol: "network") { b in
            guard b == 0 else { return }
            let bar = NSProgressIndicator()
            bar.isIndeterminate = true
            bar.startAnimation(nil)
            var task: URLSessionTask?
            Sheet.show(on: m.window, tr("Downloading rclone…"), content: bar, buttons: [tr("Cancel")], symbol: "arrow.down.circle") { _ in task?.cancel() }
            let sheet = Sheet.current
            task = Servers.install { e in
                task = nil
                if Sheet.current === sheet { sheet?.end(0) }
                if let e { if e.kind != "cancelled" { Sheet.error(on: m.window, tr("Connections could not be set up"), e) } } else { then() }
            }
        }
    }

    private init(_ m: MainWindow, _ service: String, _ values: [String: String]) {
        main = m
        kind = popup(Service.all.map { ($0.id, $0.title) }, service)
        super.init()
        kind.target = self
        kind.action = #selector(changed)
        box.widthAnchor.constraint(equalToConstant: 440).isActive = true
        rebuild()
        for (k, v) in values { set(k, v) }
    }
    private var service: Service { Service.all.first { $0.id == kind.value } ?? Service.all[0] }
    func set(_ key: String, _ v: String) {
        if key == "name" { name.stringValue = v } else if let p = inputs[key] as? NSPopUpButton { p.selectItem(at: p.itemArray.firstIndex { $0.representedObject as? String == v } ?? 0) } else { inputs[key]?.stringValue = v }
    }
    @objc private func changed() {
        rebuild()
        guard let w = kind.window else { return }
        w.layoutIfNeeded()
        w.setContentSize(w.contentView?.fittingSize ?? w.frame.size)
    }
    private func rebuild() {
        box.subviews.forEach { $0.removeFromSuperview() }
        inputs = [:]
        var rows: [(String, NSView)] = [(tr("Service:"), kind), (tr("Name:"), name)]
        for f in service.fields {
            let v: NSControl
            if !f.choices.isEmpty { v = popup(f.choices, f.choices[0].0) } else if f.secret { v = NSSecureTextField(string: "") } else { v = field(f.value, f.hint) }
            if f.secret { (v as? NSTextField)?.placeholderString = f.hint }
            inputs[f.key] = v
            rows.append((f.title + ":", v))
        }
        var all: [NSView] = [form(rows)]
        let note: String? = switch service.id {
        case "drive": tr("Your browser opens to sign in at Google. Without a client ID of your own, access goes through one that all rclone users share. Google limits new sign-ins through it, so it may refuse yours (“rate limit”), and has announced that it will stop working.")
        case "onedrive", "dropbox": tr("Your browser opens to sign in. Bifold never sees your password.")
        case "ftp": tr("FTP is old and often unprotected. Prefer SFTP where the server offers it.")
        default: nil
        }
        if service.id == "drive" { all.insert(stack([ActionButton(tr("Load Google’s File…")) { [weak self] in self?.pick() }, ActionButton(tr("Get a Client ID…")) { [weak self] in self?.explain() }]), at: 1) }
        if let note { all.append(label(note, size: 11, color: .secondaryLabelColor, wrap: true)) }
        let s = stack(all, .vertical, spacing: 12)
        box.fill(s)
        all.forEach { $0.widthAnchor.constraint(equalTo: s.widthAnchor).isActive = true }
    }
    private func present() {
        Self.current = self
        Sheet.show(on: main.window, tr("Connect to Server"), content: box, buttons: [tr("Connect"), tr("Cancel")], width: 520, symbol: "network", focus: name) { b in
            Self.current = nil
            if b == 0 { self.start() }
        }
    }
    // MARK: A client ID of one's own at Google

    /// Google's pages in the order they are needed, and what to do there
    static let steps = [
        ("https://console.cloud.google.com/projectcreate", tr("1. Create a project. Any name will do. On each page that follows, check that its name is shown at the top: Google may switch to an older project.")),
        ("https://console.cloud.google.com/apis/library/drive.googleapis.com", tr("2. Switch on the Google Drive API with “Enable”.")),
        ("https://console.cloud.google.com/auth/overview", tr("3. Choose “Get started”. Enter a name and your own address, and choose “External”.")),
        ("https://console.cloud.google.com/auth/branding", tr("4. Enter https://github.com/egd-eduardo/bifold as the home page and https://github.com/egd-eduardo/bifold#promises as the privacy policy. Add github.com under “Authorized domains” and save.")),
        ("https://console.cloud.google.com/auth/audience", tr("5. Choose “Publish app” and confirm; otherwise the sign-in ends after a week. If the button is grey, step 4 is not complete.")),
        ("https://console.cloud.google.com/auth/clients", tr("6. Create a client of the type “Desktop app” and download its JSON file. Then load it here.")),
    ]
    /// Close the form for a moment; what was typed stays in it.
    private func aside() { if Self.current === self { Sheet.current?.end(-1) } }
    func explain() {
        aside()
        let rows: [NSView] = Self.steps.map { url, text in
            let open = ActionButton(tr("Open")) { if let u = URL(string: url) { NSWorkspace.shared.open(u) } }
            open.setAccessibilityLabel(tr("Open") + ": " + text)
            open.setContentHuggingPriority(.required, for: .horizontal)
            open.setContentCompressionResistancePriority(.required, for: .horizontal)
            let what = label(text, wrap: true)
            what.isSelectable = true
            what.setContentHuggingPriority(.init(1), for: .horizontal)
            let row = stack([what, open], spacing: 12)
            row.distribution = .fill
            return row
        }
        let all = stack(rows + [label(tr("When you sign in, Google warns that it has not verified the app. That is expected, because the app is your own. Bifold keeps the details encrypted. Delete the downloaded file afterwards, or keep it safe: it contains a secret. If the first sign-in fails, wait a few minutes and try again: Google’s settings can take a while."), size: 11, color: .secondaryLabelColor, wrap: true)], .vertical, spacing: 10)
        all.arrangedSubviews.forEach { $0.widthAnchor.constraint(equalTo: all.widthAnchor).isActive = true }
        Sheet.show(on: main.window, tr("Your own client ID for Google Drive"), tr("With a client ID of your own, only you count towards Google’s limits. It is free and is set up once, on Google’s pages:"), content: all,
                   buttons: [tr("Load Google’s File…"), tr("Back")], width: 600, symbol: "key") { if $0 == 0 { self.pick() } else { self.present() } }
    }
    private func pick() {
        aside()
        let p = NSOpenPanel()
        p.allowedContentTypes = [.json]
        p.directoryURL = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first
        guard p.runModal() == .OK, let u = p.url else { return present() }
        load(u.path)
    }
    func load(_ path: String) {
        aside()
        _ = Job("google_client", ["path": path]) { r in
            switch r {
            case .failure(let e): self.again(tr("The file could not be used"), e.message)
            case .success(let v):
                for (k, v) in v as? [String: String] ?? [:] { self.set(k, v) }
                self.present()
            }
        }
    }
    private func again(_ title: String, _ message: String) {
        Sheet.show(on: main.window, title, message, buttons: [tr("Go Back"), tr("Cancel")], symbol: "exclamationmark.triangle") { if $0 == 0 { self.present() } }
    }
    private func start() {
        let s = service
        var p: JSON = s.fixed, folder = ""
        for f in s.fields {
            var v = (inputs[f.key] as? NSPopUpButton)?.value ?? inputs[f.key]?.stringValue ?? ""
            if !f.secret || s.id == "drive" { v = v.trimmingCharacters(in: .whitespacesAndNewlines) }
            if v.isEmpty {
                if f.optional { continue }
                return again(tr("{} is missing", f.title), tr("Fill it in to connect."))
            }
            if f.key == "folder" { folder = v } else { p[f.key] = f.key == "key_file" ? (v as NSString).expandingTildeInPath : v }
        }
        if s.id == "drive", (p["client_id"] == nil) != (p["client_secret"] == nil) {
            return again(tr("{} is missing", s.fields[p["client_id"] == nil ? 0 : 1].title), tr("Fill in both, or leave both empty."))
        }
        var title = name.stringValue.trimmingCharacters(in: .whitespaces)
        if title.isEmpty { title = p["host"] as? String ?? s.title.components(separatedBy: " (")[0] }
        if Self.readable(p) {
            return Sheet.show(on: main.window, tr("Send the password unprotected?"), tr("The address begins with http://, so everyone on the way to the server can read your password and files. Use https:// if the server offers it."), buttons: [tr("Go Back"), tr("Connect Anyway")], symbol: "lock.open") {
                if $0 == 0 { self.present() } else { self.connect(title, s, p, folder) }
            }
        }
        guard s.id == "sftp" else { return connect(title, s, p, folder) }
        guard let host = p["host"] as? String, let port = Int(p["port"] as? String ?? ""), (1 ... 65535).contains(port) else { return again(tr("The port is not valid"), tr("It is a number, usually 22.")) }
        if p["pass"] == nil, p["key_file"] == nil { p["key_use_agent"] = "true" }
        _ = Job("host_key", ["host": host, "port": port]) { r in
            switch r {
            case .failure(let e): self.again(tr("“{}” did not answer", host), e.message)
            case .success(let v):
                let k = v as? JSON ?? [:]
                (p["host_keys"], p["host_key_algorithms"]) = (k["key"], k["algorithms"])
                Sheet.show(on: self.main.window, tr("Is this the right server?"), tr("“{}” identifies itself with this key:\n\n{}\n\nCompare it with what the server’s owner told you. Bifold remembers it, and refuses to connect if it ever changes.", host, k["fingerprint"] as? String ?? ""),
                           buttons: [tr("Trust and Connect"), tr("Cancel")], symbol: "key") { if $0 == 0 { self.connect(title, s, p, folder) } }
            }
        }
    }
    /// A password would cross the network as it is. This computer itself is fine.
    static func readable(_ p: JSON) -> Bool {
        guard let u = (p["url"] as? String).flatMap({ URLComponents(string: $0) }), u.scheme?.lowercased() != "https" else { return false }
        return !["localhost", "127.0.0.1", "::1", "[::1]"].contains(u.host ?? "")
    }
    private func connect(_ name: String, _ s: Service, _ p: JSON, _ folder: String) {
        let title = s.browser ? tr("Waiting for you to sign in to {} in your browser", s.title) : tr("Connect to “{}”", name)
        OperationManager.shared.run(title, "connect", ["name": name, "kind": s.kind, "params": p, "folder": folder], window: main.window, retry: { e in
            self.again(tr("“{}” could not be connected", name), e.message)
            return true
        }) { v in
            guard let path = v as? String else { return }
            Store.shared.update { if !$0.servers.contains(name) { $0.servers.append(name) } }
            self.main.active.go(Location(path))
        }
    }
}

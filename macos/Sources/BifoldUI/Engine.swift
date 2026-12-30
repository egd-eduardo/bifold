import CBifold
import Foundation

public typealias JSON = [String: Any]

public struct EngineError: LocalizedError {
    public let kind: String
    public let message: String
    public let path: String?
    /// Refused to this account, but an administrator may do it.
    public let admin: Bool
    init(_ any: Any?) {
        let d = any as? JSON ?? [:]
        kind = d["kind"] as? String ?? "io"
        message = d["message"] as? String ?? tr("Unknown error")
        path = d["path"] as? String
        admin = d["admin"] as? Bool ?? false
    }
    init(kind: String = "io", message: String) {
        (self.kind, self.message, self.path, admin) = (kind, message, nil, false)
    }
    public var errorDescription: String? { path.map { "\(message)\n\($0)" } ?? message }
    var needsPassword: Bool { kind == "password_required" || kind == "wrong_password" }
}

private func encode(_ v: Any) -> String {
    let d = try? JSONSerialization.data(withJSONObject: v, options: [.fragmentsAllowed])
    return d.map { String(decoding: $0, as: UTF8.self) } ?? "null"
}
private func decode(_ p: UnsafePointer<CChar>) -> Any? {
    try? JSONSerialization.jsonObject(with: Data(bytes: p, count: strlen(p)), options: [.fragmentsAllowed])
}
private func unwrap(_ p: UnsafeMutablePointer<CChar>?) throws -> Any {
    guard let p else { throw EngineError(message: tr("No reply from the engine")) }
    defer { bf_free(p) }
    let d = decode(p) as? JSON ?? [:]
    if let e = d["err"] { throw EngineError(e) }
    return d["ok"] ?? NSNull()
}
func jsonObject<T: Encodable>(_ v: T) -> Any {
    (try? JSONEncoder().encode(v)).flatMap { try? JSONSerialization.jsonObject(with: $0, options: [.fragmentsAllowed]) } ?? NSNull()
}
func fromJSON<T: Decodable>(_ type: T.Type, _ v: Any) -> T? {
    (try? JSONSerialization.data(withJSONObject: v, options: [.fragmentsAllowed])).flatMap { try? JSONDecoder().decode(type, from: $0) }
}

public enum Engine {
    @discardableResult
    public static func call(_ op: String, _ args: JSON = [:]) throws -> Any {
        try unwrap(bf_call(encode(args.merging(["op": op]) { a, _ in a })))
    }
    /// Lets the engine use the system Trash without linking AppKit itself.
    public static func start() {
        bf_set_trash { path, place in
            guard let path else { return strdup(tr("Invalid path")) }
            do {
                var at: NSURL?
                try FileManager.default.trashItem(at: URL(fileURLWithPath: String(cString: path)), resultingItemURL: &at)
                // So that it can be brought back.
                if let p = at?.path { place?.pointee = strdup(p) }
                return nil
            } catch {
                return strdup(error.localizedDescription)
            }
        }
    }
}

/// Work running in the engine. All callbacks arrive on the main queue.
@MainActor
public final class Job {
    private var id: UInt64 = 0
    private(set) var paused = false
    var onProgress: ((Progress) -> Void)?
    var onAsk: ((Question) -> Void)?
    var onItems: (([JSON]) -> Void)?
    private let onEnd: (Result<Any, EngineError>) -> Void

    struct Progress {
        var phase = "", current = ""
        var itemsTotal = 0, itemsDone = 0, bytesTotal: Int64 = 0, bytesDone: Int64 = 0, speed: Int64 = 0
        var eta: Int?
        var fraction: Double? {
            if bytesTotal > 0 { return min(1, Double(bytesDone) / Double(bytesTotal)) }
            return itemsTotal > 0 ? min(1, Double(itemsDone) / Double(itemsTotal)) : nil
        }
        init(_ d: JSON) {
            func n(_ k: String) -> Int64 { (d[k] as? NSNumber)?.int64Value ?? 0 }
            (phase, current) = (d["phase"] as? String ?? "", d["current"] as? String ?? "")
            (itemsTotal, itemsDone) = (Int(n("items_total")), Int(n("items_done")))
            (bytesTotal, bytesDone, speed) = (n("bytes_total"), n("bytes_done"), n("bytes_per_sec"))
            eta = (d["eta_secs"] as? NSNumber)?.intValue
        }
    }
    struct Question {
        let isConflict: Bool, isSpace: Bool, canReplace: Bool
        let source: String, target: String, message: String
        let sourceSize: Int64, targetSize: Int64, sourceTime: Int64, targetTime: Int64
        init(_ d: JSON) {
            func n(_ k: String) -> Int64 { (d[k] as? NSNumber)?.int64Value ?? 0 }
            func s(_ k: String) -> String { d[k] as? String ?? "" }
            (isConflict, isSpace, canReplace) = (s("kind") == "conflict", s("kind") == "space", d["can_replace"] as? Bool ?? false)
            (source, target, message) = (s("source"), s("target"), s("message"))
            (sourceSize, targetSize, sourceTime, targetTime) = (n("source_size"), n("target_size"), n("source_mtime"), n("target_mtime"))
        }
    }

    public init(_ op: String, _ args: JSON, onEnd: @escaping (Result<Any, EngineError>) -> Void) {
        self.onEnd = onEnd
        let context = Unmanaged.passRetained(self).toOpaque() // balanced on "done"/"failed"
        id = bf_job_start(encode(args.merging(["op": op]) { a, _ in a }), { context, _, json in
            guard let context, let json, let e = decode(json) as? JSON, let name = e["event"] as? String else { return }
            let job = Unmanaged<Job>.fromOpaque(context)
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    let ends = name == "done" || name == "failed"
                    (ends ? job.takeRetainedValue() : job.takeUnretainedValue()).handle(name, e["data"])
                }
            }
        }, context)
    }
    private func handle(_ event: String, _ data: Any?) {
        switch event {
        case "progress": onProgress?(Progress(data as? JSON ?? [:]))
        case "items": onItems?(data as? [JSON] ?? [])
        case "ask": onAsk.map { $0(Question(data as? JSON ?? [:])) } ?? answer("skip")
        case "done": onEnd(.success(data ?? NSNull()))
        default: onEnd(.failure(EngineError(data)))
        }
    }
    func togglePause() {
        paused.toggle()
        paused ? bf_job_pause(id) : bf_job_resume(id)
    }
    public func cancel() { bf_job_cancel(id) }
    func answer(_ action: String, all: Bool = false) { bf_job_answer(id, encode(["action": action, "all": all])) }
}

public struct Location: Sendable, Codable, Equatable {
    public var path: String
    public var inner: String?
    /// Search results: a list of files below `path`, kept by the engine until Bifold quits.
    public var found: Int?
    public init(_ path: String, inner: String? = nil) { (self.path, self.inner) = (path, inner) }

    static let servers = "remote://"
    var isArchive: Bool { inner != nil }
    /// On a server, or the list of servers itself.
    var isRemote: Bool { path.hasPrefix(Self.servers) }
    var isServerList: Bool { path == Self.servers }
    /// Its items are files on this Mac.
    var isLocal: Bool { !isArchive && !isRemote }
    /// An ordinary folder on this Mac, which files can be put into.
    var isFolder: Bool { isLocal && found == nil }
    /// What to remember for the next start.
    var lasting: Location { Location(path, inner: inner) }
    var name: String {
        if isServerList { return tr("Servers") }
        if found != nil { return tr("Search results") }
        if let inner, !inner.isEmpty { return (inner as NSString).lastPathComponent }
        return path == "/" ? FileManager.default.displayName(atPath: "/") : (path as NSString).lastPathComponent
    }
    /// The enclosing folder and the name of this one in it.
    var parent: (Location, String)? {
        if found != nil { return (Location(path), "") }
        if let inner {
            if inner.isEmpty { return (Location((path as NSString).deletingLastPathComponent), (path as NSString).lastPathComponent) }
            return (Location(path, inner: (inner as NSString).deletingLastPathComponent), (inner as NSString).lastPathComponent)
        }
        if isRemote {
            guard !isServerList, let cut = path.lastIndex(of: "/") else { return nil }
            let up = String(path[..<cut])
            return (Location(up.hasPrefix(Self.servers) ? up : Self.servers), String(path[path.index(after: cut)...]))
        }
        return path == "/" ? nil : (Location((path as NSString).deletingLastPathComponent), (path as NSString).lastPathComponent)
    }
    func child(_ name: String) -> Location {
        if let inner { return Location(path, inner: inner.isEmpty ? name : "\(inner)/\(name)") }
        return Location(path == "/" || isServerList ? "\(path)\(name)" : "\(path)/\(name)")
    }
    var display: String { found != nil ? tr("Search results in {}", path) : inner.map { $0.isEmpty ? path : "\(path)/\($0)" } ?? path }
}

struct Row {
    let name: String, size: Int64, mtime: Int64, btime: Int64, mode: UInt32, flags: Int32, selected: Bool
    func has(_ f: Int) -> Bool { flags & Int32(f) != 0 }
    var isDir: Bool { has(BF_DIR) }
    var isParent: Bool { has(BF_PARENT) }
    var isLink: Bool { has(BF_SYMLINK) }
    var isHidden: Bool { has(BF_HIDDEN) }
    var sizeKnown: Bool { has(BF_SIZE_KNOWN) }
    /// The name was made to mislead.
    var isDisguised: Bool { has(BF_DISGUISED) }
    /// Found files have the folder they are in before their name.
    var ownName: String { name.contains("/") ? (name as NSString).lastPathComponent : name }
    var ext: String { isDir ? "" : (name as NSString).pathExtension }
}
private let BF_DIR = 1, BF_SYMLINK = 2, BF_HIDDEN = 4, BF_PARENT = 16, BF_SIZE_KNOWN = 128, BF_DISGUISED = 512

struct Stats {
    var files = 0, dirs = 0, bytes: Int64 = 0, selFiles = 0, selDirs = 0, selBytes: Int64 = 0, hidden = 0
}

/// A folder's rows, held by the engine. Built on a background queue, then used
/// only from the main one.
final class Listing: @unchecked Sendable {
    private let p: OpaquePointer
    init(_ l: Location, password: String?) throws {
        var err: UnsafeMutablePointer<CChar>?
        guard let p = bf_listing_open(encode(jsonObject(l)), password, &err) else {
            defer { bf_free(err) }
            throw EngineError(err.flatMap { decode($0) })
        }
        self.p = p
    }
    deinit { bf_listing_close(p) }

    var count: Int { Int(bf_listing_count(p)) }
    subscript(row: Int) -> Row? {
        var r = BfRow()
        guard row >= 0, bf_listing_row(p, row, &r) else { return nil }
        let name = String(decoding: UnsafeRawBufferPointer(start: r.name, count: r.name_len), as: UTF8.self)
        return Row(name: name, size: Int64(clamping: r.size), mtime: r.mtime, btime: r.btime, mode: r.mode, flags: Int32(bitPattern: r.flags), selected: r.selected)
    }
    func select(_ row: Int, _ on: Bool) { bf_listing_select(p, row, on) }
    @discardableResult
    func call(_ op: String, _ args: JSON = [:]) throws -> Any {
        try unwrap(bf_listing_call(p, encode(args.merging(["op": op]) { a, _ in a })))
    }
    func find(_ name: String) -> Int? { (try? call("find", ["name": name])) as? Int }
    var selected: [String] { (try? call("selected")) as? [String] ?? [] }
    var stats: Stats {
        let d = (try? call("stats")) as? JSON ?? [:]
        func n(_ k: String) -> Int64 { (d[k] as? NSNumber)?.int64Value ?? 0 }
        return Stats(files: Int(n("files")), dirs: Int(n("dirs")), bytes: n("bytes"), selFiles: Int(n("selected_files")),
                     selDirs: Int(n("selected_dirs")), selBytes: n("selected_bytes"), hidden: Int(n("hidden_by_filter")))
    }
}

/// What a person types into a filter: wildcards if it has any, else plain text.
func criteria(_ text: String) -> JSON {
    let wild = text.contains { "*?;|[".contains($0) }
    return ["pattern": text, "mode": wild ? "wildcard" : "contains"]
}

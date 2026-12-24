import AppKit

private extension NSView {
    func wide(_ in: NSView) { widthAnchor.constraint(equalTo: `in`.widthAnchor).isActive = true }
}
@MainActor private func column(_ v: [NSView]) -> NSStackView {
    let s = stack(v, .vertical, spacing: 12)
    v.forEach { $0.wide(s) }
    return s
}
@MainActor private func spacer() -> NSView {
    let v = NSView()
    v.setContentHuggingPriority(.init(1), for: .horizontal)
    return v
}

// MARK: Find files

@MainActor
final class SearchWindow: ToolWindow {
    private unowned let main: MainWindow
    private let name = field("", "All files, or *.txt;*.md"), text = field("", "Anything"), root: NSTextField
    private let mode = popup([("wildcard", "Wildcards"), ("contains", "Contains"), ("regex", "Regular expression")], "wildcard")
    private let regex = check("Regular expression"), exact = check("Match case"), hidden = check("Hidden files", settings.searchHidden), archives = check("Inside archives (names only)", settings.searchArchives)
    private let min = field("", "any", width: 70), max = field("", "any", width: 70), days = field("", "any", width: 60), exts = field("", "any, or jpg png", width: 130)
    private let status = label("Press Return to search.", size: 12, color: .secondaryLabelColor)
    private let table = TextTable([.init(title: "Name", width: 220), .init(title: "Folder", width: 330), .init(title: "Size", width: 80, right: true), .init(title: "Date Modified", width: 150), .init(title: "Match", width: 320)])
    private var hits: [JSON] = []
    private var job: Job?
    private lazy var go = ActionButton("Search") { [weak self] in self?.toggle() }

    init(_ path: String, _ m: MainWindow) {
        (main, root) = (m, field(path))
        let v = NSView()
        super.init("Find Files", size: .init(width: 980, height: 600), content: v)
        let f = form([
            ("Name:", stack([name, mode])), ("Containing text:", stack([text, regex, exact])), ("Search in:", root),
            ("Only:", stack([label("size"), min, label("to"), max, label("KB,  changed in the last"), days, label("days,  types"), exts, spacer()])), ("Also search:", stack([hidden, archives, spacer()])),
        ])
        go.keyEquivalent = "\r"
        let show = ActionButton("Show in Panel") { [weak self] in self.map { $0.reveal($0.table.table.selectedRow) } }
        let view = ActionButton("View") { [weak self] in self?.view() }
        v.fill(column([f, table, stack([status, spacer(), view, show, go])]))
        table.text = { [weak self] r, c in
            guard let h = self?.hits[r], let p = h["path"] as? String else { return "" }
            let inner = h["inner"] as? String
            switch c {
            case 0: return ((inner?.trimmingCharacters(in: ["/"]) ?? p) as NSString).lastPathComponent
            case 1: return inner.map { "\(p) › \(($0 as NSString).deletingLastPathComponent)" } ?? (p as NSString).deletingLastPathComponent
            case 2: return h["is_dir"] as? Bool == true ? "–" : bytes((h["size"] as? NSNumber)?.int64Value ?? 0)
            case 3: return date((h["mtime"] as? NSNumber)?.int64Value ?? 0)
            default: return (h["line"] as? Int).map { "\($0): \(h["snippet"] as? String ?? "")" } ?? ""
            }
        }
        table.open = { [weak self] in self?.reveal($0) }
        window.initialFirstResponder = name
    }
    func toggle() {
        if let job { return job.cancel() }
        var c: JSON = ["pattern": name.stringValue, "mode": mode.value, "extensions": exts.stringValue.hasPrefix("any") ? "" : exts.stringValue]
        c["min_size"] = Int(min.stringValue).map { $0 * 1000 }
        c["max_size"] = Int(max.stringValue).map { $0 * 1000 }
        c["after"] = Int(days.stringValue).map { Int(Date().timeIntervalSince1970) - $0 * 86400 }
        hits = []
        table.rows = 0
        go.title = "Stop"
        status.stringValue = "Searching…"
        Store.shared.update(notify: false) { ($0.searchHidden, $0.searchArchives) = (hidden.on, archives.on) }
        let q: JSON = ["roots": [(root.stringValue as NSString).expandingTildeInPath], "criteria": c, "text": text.stringValue, "text_regex": regex.on, "text_case_sensitive": exact.on,
                       "include_hidden": hidden.on, "in_archives": archives.on, "max_results": settings.searchLimit]
        job = Job("search", ["query": q]) { [weak self] r in
            guard let self else { return }
            job = nil
            go.title = "Search"
            switch r {
            case .success(let v):
                let d = v as? JSON ?? [:]
                status.stringValue = "\(count(hits.count, "result")) in \(count(d["scanned"] as? Int ?? 0, "item"))"
                    + (d["truncated"] as? Bool == true ? " (stopped at the limit set in Settings)" : "") + ((d["unreadable"] as? Int).flatMap { $0 > 0 ? " · \(count($0, "item")) could not be read" : nil } ?? "")
            case .failure(let e): status.stringValue = e.kind == "cancelled" ? "Stopped. \(count(hits.count, "result")) so far." : e.message
            }
        }
        job?.onItems = { [weak self] in
            guard let self else { return }
            hits += $0
            let s = table.table.selectedRowIndexes
            table.table.noteNumberOfRowsChanged()
            table.rows = hits.count
            table.table.selectRowIndexes(s, byExtendingSelection: false)
            status.stringValue = "Searching… \(count(hits.count, "result"))"
        }
    }
    private func location(_ r: Int) -> (Location, String)? {
        guard let h = hits[safe: r], let p = h["path"] as? String else { return nil }
        return Location(p, inner: (h["inner"] as? String)?.trimmingCharacters(in: ["/"])).parent
    }
    private func reveal(_ r: Int) {
        guard let (l, n) = location(r) else { return NSSound.beep() }
        main.window.makeKeyAndOrderFront(nil)
        main.active.focus()
        main.active.go(l, select: n)
    }
    private func view() {
        guard let h = hits[safe: table.table.selectedRow], h["inner"] == nil, h["is_dir"] as? Bool == false, let p = h["path"] as? String else { return NSSound.beep() }
        main.launch(p, edit: false)
    }
    override func closing() { job?.cancel() }
    var resultCount: Int { hits.count }
    func fill(name n: String, text t: String) { (name.stringValue, text.stringValue) = (n, t) }
}

// MARK: Compare and synchronise

@MainActor
final class SyncWindow: ToolWindow {
    private unowned let main: MainWindow
    private let left: String, right: String
    private let content = check("Compare content (slower, exact)"), hidden = check("Hidden files", settings.showHidden), sub = check("Subfolders", true), same = check("Show identical files")
    private let direction = popup([("both", "Update both sides (never deletes)"), ("update_right", "Update right →"), ("update_left", "← Update left"), ("mirror_right", "Mirror to right → (deletes extra files)"), ("mirror_left", "← Mirror to left (deletes extra files)")], "both")
    private let status = label("", size: 12, color: .secondaryLabelColor)
    private let table = TextTable([.init(title: "Name", width: 330), .init(title: "Left", width: 220), .init(title: "Action", width: 130), .init(title: "Right", width: 220)])
    private(set) var pairs: [JSON] = []
    private(set) var changes: [String] = []
    private var shown: [Int] = []
    private var job: Job?
    private lazy var run = ActionButton("Synchronise…") { [weak self] in self?.confirm() }
    private static let actions = [("none", "Skip"), ("copy_right", "Copy →"), ("copy_left", "← Copy"), ("delete_left", "Delete left"), ("delete_right", "Delete right")]

    init(_ l: String, _ r: String, _ m: MainWindow) {
        (left, right, main) = (l, r, m)
        let v = NSView()
        super.init("Compare and Synchronise", size: .init(width: 960, height: 600), content: v)
        let paths = stack([label((l as NSString).abbreviatingWithTildeInPath, weight: .medium), label("⇄", color: .secondaryLabelColor), label((r as NSString).abbreviatingWithTildeInPath, weight: .medium), spacer()])
        let again = ActionButton("Compare Again") { [weak self] in self?.compare0() }
        run.keyEquivalent = "\r"
        v.fill(column([paths, stack([direction, sub, hidden, content, same, spacer()], spacing: 14), table, stack([status, spacer(), again, run])]))
        (direction.target, direction.action) = (self, #selector(propose))
        (same.target, same.action) = (self, #selector(filter))
        for b in [content, hidden, sub] { (b.target, b.action) = (self, #selector(compare)) }
        table.text = { [weak self] r, c in
            guard let self, let p = pairs[safe: shown[r]] else { return "" }
            if c == 0 { return p["rel"] as? String ?? "" }
            guard c != 2, let s = p[c == 1 ? "left" : "right"] as? JSON else { return "" }
            return s["is_dir"] as? Bool == true ? "Folder" : "\(bytes((s["size"] as? NSNumber)?.int64Value ?? 0)) · \(date((s["mtime"] as? NSNumber)?.int64Value ?? 0))"
        }
        table.color = { [weak self] r, c in
            guard let self, c != 0, let s = pairs[safe: shown[r]]?["state"] as? String else { return .labelColor }
            return s == (c == 1 ? "left_newer" : "right_newer") ? .controlAccentColor : .secondaryLabelColor
        }
        table.table.rowHeight = 26
        table.custom = { [weak self] r, c in
            guard c == 2, let self else { return nil }
            let i = shown[r], p = pairs[i]
            // Offer only what is possible for this pair.
            let ok = Self.actions.filter { a, _ in
                a == "none" || p["state"] as? String != "type_mismatch" && (a.hasSuffix("left") && a.hasPrefix("delete") || a == "copy_right" ? p["left"] is JSON : p["right"] is JSON)
            }
            let b = popup(ok, changes[i])
            b.controlSize = .small
            b.isBordered = false
            b.font = .systemFont(ofSize: 12, weight: changes[i] == "none" ? .regular : .medium)
            b.tag = i
            (b.target, b.action) = (self, #selector(picked))
            b.setAccessibilityLabel("Action for \(p["rel"] as? String ?? "")")
            return b
        }
        compare0()
    }
    @objc private func compare() { compare0() }
    private func compare0() {
        job?.cancel()
        status.stringValue = "Comparing…"
        run.isEnabled = false
        let o: JSON = ["recursive": sub.on, "content": content.on, "include_hidden": hidden.on]
        var mine: Job?
        mine = Job("compare", ["left": left, "right": right, "options": o]) { [weak self] r in
            guard let self, job === mine else { return }
            job = nil
            switch r {
            case .success(let v):
                pairs = v as? [JSON] ?? []
                propose()
            case .failure(let e): status.stringValue = e.localizedDescription
            }
        }
        job = mine
        job?.onProgress = { [weak self] p in if self?.job != nil { self?.status.stringValue = "Comparing… \(count(p.itemsDone, "item"))" } }
    }
    @objc private func propose() {
        let states = pairs.map { $0["state"] as? String ?? "same" }
        changes = (try? Engine.call("propose", ["states": states, "direction": direction.value])) as? [String] ?? states.map { _ in "none" }
        filter()
    }
    @objc private func filter() {
        shown = pairs.indices.filter { same.on || pairs[$0]["state"] as? String != "same" }
        table.rows = shown.count
        summarise()
    }
    @objc private func picked(_ b: NSPopUpButton) {
        changes[b.tag] = b.value
        summarise()
    }
    private var copies: Int { changes.filter { $0.hasPrefix("copy") }.count }
    private var deletes: Int { changes.filter { $0.hasPrefix("delete") }.count }
    private func summarise() {
        let differ = pairs.filter { $0["state"] as? String != "same" }.count
        status.stringValue = differ == 0 ? "The folders are identical." : "\(count(differ, "difference")) · \(copies.formatted()) to copy · \(deletes.formatted()) to delete"
        run.isEnabled = copies + deletes > 0
    }
    private func confirm() {
        let what = [copies > 0 ? "\(count(copies, "item")) will be copied, replacing older versions." : nil, deletes > 0 ? "\(count(deletes, "item")) will be moved to the Trash." : nil].compactMap { $0 }
        Sheet.show(on: window, "Apply these changes?", what.joined(separator: "\n"), buttons: ["Synchronise", "Cancel"], destructive: deletes > 0, symbol: "arrow.left.arrow.right") { if $0 == 0 { self.apply() } }
    }
    func apply() {
        let steps = zip(pairs, changes).filter { $1 != "none" }.map { ["pair": $0, "change": $1] as JSON }
        OperationManager.shared.run("Synchronise folders", "synchronise", ["left": left, "right": right, "steps": steps, "permanent": false], window: window, retry: nil) { [weak self] _ in
            self?.main.refresh()
            self?.compare()
        }
    }
    override func closing() { job?.cancel() }
}

// MARK: Batch rename

@MainActor
final class RenameWindow: ToolWindow, NSTextFieldDelegate {
    private unowned let main: MainWindow
    private let paths: [String]
    private let name = field("[N]"), ext = field("[E]", width: 90), find = field("", "Text to find"), replace = field("", "Replacement")
    private let regex = check("Regular expression"), exact = check("Match case")
    private let letters = popup([("keep", "Keep case"), ("lower", "lower case"), ("upper", "UPPER CASE"), ("title", "Title Case")], "keep")
    private let start = field("1", width: 50), step = field("1", width: 50), digits = field("1", width: 50)
    private let status = label("", size: 12, color: .secondaryLabelColor)
    private let table = TextTable([.init(title: "Current Name", width: 300), .init(title: "New Name", width: 300), .init(title: "Problem", width: 220)])
    private var plan: [JSON] = []
    private lazy var run = ActionButton("Rename") { [weak self] in self?.apply() }

    init(_ p: [String], _ m: MainWindow) {
        (paths, main) = (p, m)
        let v = NSView()
        super.init("Rename \(count(p.count, "Item"))", size: .init(width: 880, height: 560), content: v)
        let f = form([
            ("Name:", stack([name, label("."), ext])), ("Find:", stack([find, label("→"), replace])), ("", stack([regex, exact, letters, spacer()], spacing: 14)),
            ("Counter:", stack([label("start"), start, label("step"), step, label("digits"), digits, spacer()])),
        ])
        let help = label("[N] name · [N1-5] characters 1 to 5 · [E] extension · [C] counter · [P] folder · [Y] [M] [D] [h] [m] [s] date modified", size: 11, color: .tertiaryLabelColor)
        find.widthAnchor.constraint(equalTo: replace.widthAnchor).isActive = true
        run.keyEquivalent = "\r"
        v.fill(column([f, help, table, stack([status, spacer(), run])]))
        for t in [name, ext, find, replace, start, step, digits] { t.delegate = self }
        for b in [regex, exact] { (b.target, b.action) = (self, #selector(update)) }
        (letters.target, letters.action) = (self, #selector(update))
        table.text = { [weak self] r, c in self?.plan[r][["old", "new", "error"][c]] as? String ?? "" }
        table.color = { [weak self] r, c in
            guard let d = self?.plan[r] else { return .labelColor }
            return d["error"] is String ? .systemRed : c == 1 && d["old"] as? String != d["new"] as? String ? .controlAccentColor : .labelColor
        }
        update()
    }
    private var rule: JSON {
        ["name": name.stringValue, "ext": ext.stringValue, "find": find.stringValue, "replace": replace.stringValue, "regex": regex.on, "case_sensitive": exact.on, "case": letters.value,
         "start": Int(start.stringValue) ?? 1, "step": Int(step.stringValue) ?? 1, "digits": Swift.max(1, Int(digits.stringValue) ?? 1)]
    }
    func controlTextDidChange(_: Notification) { update() }
    @objc private func update() {
        do {
            plan = try Engine.call("preview_rename", ["paths": paths, "rule": rule]) as? [JSON] ?? []
            let bad = plan.filter { $0["error"] is String }.count, n = plan.filter { $0["old"] as? String != $0["new"] as? String }.count
            status.stringValue = bad > 0 ? "\(count(bad, "name")) cannot be used" : "\(count(n, "item")) will be renamed"
            run.isEnabled = bad == 0 && n > 0
        } catch {
            status.stringValue = error.localizedDescription
            run.isEnabled = false
        }
        table.rows = plan.count
    }
    private func apply() {
        do {
            try Engine.call("batch_rename", ["paths": paths, "rule": rule])
            main.refresh()
            window.close()
        } catch { Sheet.error(on: window, "Nothing was renamed", error) }
    }
    func set(pattern: String) {
        name.stringValue = pattern
        update()
    }
    var newNames: [String] { plan.compactMap { $0["new"] as? String } }
}

// MARK: Checksums

@MainActor
final class ChecksumWindow: ToolWindow {
    private let table = TextTable([.init(title: "File", width: 260), .init(title: "Checksum", width: 460), .init(title: "Result", width: 140)])
    private let status = label("", size: 12, color: .secondaryLabelColor)
    private let algorithm = popup([("sha256", "SHA-256"), ("sha512", "SHA-512"), ("sha1", "SHA-1"), ("md5", "MD5"), ("crc32", "CRC32")], "sha256")
    private let paths: [String]
    private var sums: [JSON] = []
    private var job: Job?

    convenience init(paths: [String]) { self.init(paths, nil) }
    convenience init(list: String) { self.init([], list) }
    private init(_ p: [String], _ list: String?) {
        paths = p
        let v = NSView()
        super.init(list == nil ? "Checksums" : "Verify Checksums", size: .init(width: 900, height: 400), content: v)
        let copy = ActionButton("Copy") { [weak self] in
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(self?.report ?? "", forType: .string)
        }
        let save = ActionButton("Save…") { [weak self] in self?.save() }
        v.fill(column([table, stack(list == nil ? [algorithm, status, spacer(), copy, save] : [status, spacer()])]))
        (algorithm.target, algorithm.action) = (self, #selector(again))
        table.text = { [weak self] r, c in
            guard let s = self?.sums[r] else { return "" }
            return [s["path"] as? String ?? "", s["sum"] as? String ?? "", s["error"] as? String ?? (s["ok"] as? Bool).map { $0 ? "Matches" : "Does not match" } ?? ""][c]
        }
        table.color = { [weak self] r, c in c == 2 ? (self?.sums[r]["ok"] as? Bool == true ? .systemGreen : .systemRed) : .labelColor }
        if let list { run("verify_checksums", ["path": list]) } else { again() }
    }
    @objc private func again() { run("checksums", ["paths": paths, "algorithm": algorithm.value]) }
    private func run(_ op: String, _ a: JSON) {
        job?.cancel()
        status.stringValue = "Reading…"
        var mine: Job?
        mine = Job(op, a) { [weak self] r in
            guard let self, job === mine else { return }
            job = nil
            switch r {
            case .success(let v):
                sums = v as? [JSON] ?? []
                table.rows = sums.count
                let bad = sums.filter { $0["ok"] as? Bool == false || $0["error"] is String }.count
                status.stringValue = bad > 0 ? "\(count(bad, "problem")) in \(count(sums.count, "file"))" : count(sums.count, "file")
            case .failure(let e): status.stringValue = e.localizedDescription
            }
        }
        job = mine
        job?.onProgress = { [weak self] p in if self?.job != nil { self?.status.stringValue = "Reading… \(Int((p.fraction ?? 0) * 100))%" } }
    }
    /// The format of `shasum`, relative to the first file's folder.
    private var report: String {
        let base = paths.first.map { ($0 as NSString).deletingLastPathComponent + "/" } ?? ""
        return sums.compactMap { s in (s["sum"] as? String).map { "\($0)  \((s["path"] as? String ?? "").replacingOccurrences(of: base, with: "", options: .anchored))\n" } }.joined()
    }
    private func save() {
        let p = NSSavePanel()
        p.directoryURL = paths.first.map { URL(fileURLWithPath: $0).deletingLastPathComponent() }
        p.nameFieldStringValue = "checksums.\(algorithm.value == "crc32" ? "txt" : algorithm.value)"
        p.beginSheetModal(for: window) { r in
            guard r == .OK, let u = p.url else { return }
            do { try self.report.write(to: u, atomically: true, encoding: .utf8) } catch { Sheet.error(on: self.window, "The file was not saved", error) }
        }
    }
    override func closing() { job?.cancel() }
}

// MARK: Duplicates

@MainActor
final class DuplicatesWindow: ToolWindow {
    private unowned let main: MainWindow
    private let table = TextTable([.init(title: "Name", width: 260), .init(title: "Folder", width: 460), .init(title: "Size", width: 90, right: true)])
    private let status = label("Searching…", size: 12, color: .secondaryLabelColor)
    private var rows: [(String, Int64, Int)] = []
    private var job: Job?
    init(_ root: String, _ m: MainWindow) {
        main = m
        let v = NSView()
        super.init("Duplicates in “\((root as NSString).lastPathComponent)”", size: .init(width: 880, height: 520), content: v)
        let show = ActionButton("Show in Panel") { [weak self] in self.map { $0.reveal($0.table.table.selectedRow) } }
        let trash = ActionButton("Move Selected to Trash…") { [weak self] in self?.trash() }
        v.fill(column([table, stack([status, spacer(), show, trash])]))
        table.table.usesAlternatingRowBackgroundColors = false
        table.text = { [weak self] r, c in
            guard let (p, s, _) = self?.rows[safe: r] else { return "" }
            return [(p as NSString).lastPathComponent, (p as NSString).deletingLastPathComponent, bytes(s)][c]
        }
        table.color = { [weak self] r, _ in (self?.rows[safe: r]?.2 ?? 0) % 2 == 0 ? .labelColor : .controlAccentColor }
        table.open = { [weak self] in self?.reveal($0) }
        job = Job("duplicates", ["roots": [root], "min_size": 1, "hidden": settings.showHidden]) { [weak self] r in
            guard let self else { return }
            job = nil
            switch r {
            case .success(let v):
                let g = v as? [JSON] ?? []
                var waste: Int64 = 0
                for (i, d) in g.enumerated() {
                    let p = d["paths"] as? [String] ?? [], s = (d["size"] as? NSNumber)?.int64Value ?? 0
                    rows += p.map { ($0, s, i) }
                    waste += s * Int64(p.count - 1)
                }
                table.rows = rows.count
                status.stringValue = g.isEmpty ? "There are no duplicates." : "\(count(g.count, "group")) of identical files, \(bytes(waste)) could be freed. Neighbouring groups alternate in colour."
            case .failure(let e): status.stringValue = e.message
            }
        }
        job?.onProgress = { [weak self] p in if self?.job != nil { self?.status.stringValue = "\(p.phase)… \((p.current as NSString).lastPathComponent)" } }
    }
    private func reveal(_ r: Int) {
        guard let p = rows[safe: r]?.0 else { return NSSound.beep() }
        main.window.makeKeyAndOrderFront(nil)
        main.active.focus()
        main.active.go(Location((p as NSString).deletingLastPathComponent), select: (p as NSString).lastPathComponent)
    }
    private func trash() {
        let sel = table.table.selectedRowIndexes
        guard !sel.isEmpty else { return NSSound.beep() }
        // Never let every copy of something disappear in one go.
        for g in Set(sel.map { rows[$0].2 }) where rows.indices.filter({ rows[$0].2 == g }).allSatisfy(sel.contains) {
            return Sheet.show(on: window, "Keep at least one copy", "All copies of “\((rows.first { $0.2 == g }!.0 as NSString).lastPathComponent)” are selected. Deselect the one you want to keep.", buttons: ["OK"], symbol: "exclamationmark.triangle") { _ in }
        }
        let paths = sel.map { rows[$0].0 }
        Sheet.show(on: window, "Move \(count(paths.count, "file")) to the Trash?", "At least one copy of each file is kept.", buttons: ["Move to Trash", "Cancel"], symbol: "trash") { [self] in
            guard $0 == 0 else { return }
            OperationManager.shared.run("Move \(count(paths.count, "duplicate")) to Trash", "delete", ["paths": paths, "permanent": false], window: self.window, retry: nil) { [weak self] _ in
                guard let self else { return }
                rows.removeAll { !FileManager.default.fileExists(atPath: $0.0) }
                table.rows = rows.count
                main.refresh()
            }
        }
    }
    override func closing() { job?.cancel() }
}

// MARK: Info

@MainActor
final class InfoWindow: ToolWindow {
    private unowned let main: MainWindow
    private let path: String
    private var boxes: [NSButton] = []
    private let hidden = check("Hidden"), modified = NSDatePicker()
    private let size = label("Calculating…")
    private var job: Job?
    private var before: (UInt32, Bool, Date) = (0, false, .distantPast)

    init(_ paths: [String], _ m: MainWindow) {
        (main, path) = (m, paths[0])
        let v = NSView()
        let one = paths.count == 1
        super.init(one ? (path as NSString).lastPathComponent : count(paths.count, "Item"), size: .init(width: 460, height: one ? 470 : 200), content: v)
        let icon = NSImageView(image: one ? NSWorkspace.shared.icon(forFile: path) : NSWorkspace.shared.icon(for: .folder))
        icon.widthAnchor.constraint(equalToConstant: 48).isActive = true
        icon.heightAnchor.constraint(equalToConstant: 48).isActive = true
        let url = URL(fileURLWithPath: path)
        let r = try? url.resourceValues(forKeys: [.localizedTypeDescriptionKey, .isHiddenKey])
        let a = (try? FileManager.default.attributesOfItem(atPath: path)) ?? [:]
        let mode = UInt32((a[.posixPermissions] as? NSNumber)?.intValue ?? 0)
        let when = a[.modificationDate] as? Date ?? Date()
        before = (mode, r?.isHidden ?? false, when)
        let head = stack([icon, stack([label(window.title, size: 16, weight: .semibold), label(one ? r?.localizedTypeDescription ?? "" : "Several items", color: .secondaryLabelColor)], .vertical, spacing: 2)], spacing: 12)
        size.font = .monospacedDigitSystemFont(ofSize: 13, weight: .regular)
        var rows: [(String, NSView)] = [("Size:", size)]
        if one {
            let where_ = label((path as NSString).deletingLastPathComponent)
            where_.isSelectable = true
            rows.append(("Where:", where_))
            if let t = try? FileManager.default.destinationOfSymbolicLink(atPath: path) { rows.append(("Links to:", label(t))) }
            rows.append(("Created:", label((a[.creationDate] as? Date).map { date(Int64($0.timeIntervalSince1970)) } ?? "–")))
            modified.datePickerElements = [.yearMonthDay, .hourMinuteSecond]
            modified.dateValue = when
            rows.append(("Modified:", modified))
            rows.append(("Owner:", label("\(a[.ownerAccountName] as? String ?? "–") · group \(a[.groupOwnerAccountName] as? String ?? "–")")))
            func caption(_ t: String) -> NSTextField {
                let l = label(t, size: 11, color: .secondaryLabelColor)
                l.setContentCompressionResistancePriority(.required, for: .horizontal)
                return l
            }
            let grid = NSGridView(views: [["", "Read", "Write", "Run / open"].map { caption($0) }] + ["Owner", "Group", "Everyone"].enumerated().map { i, who in
                [caption(who)] + (0..<3).map { k in
                    let b = check("", mode & (0o400 >> UInt32(i * 3 + k)) != 0)
                    b.setAccessibilityLabel("\(who) \(["read", "write", "run"][k])")
                    boxes.append(b)
                    return b
                }
            })
            grid.rowSpacing = 4
            grid.columnSpacing = 14
            rows.append(("Permissions:", grid))
            hidden.state = before.1 ? .on : .off
            rows.append(("", hidden))
        }
        let f = form(rows)
        let apply = ActionButton("Apply") { [weak self] in self?.apply() }
        apply.isHidden = !one
        let gap = NSView()
        gap.setContentHuggingPriority(.init(1), for: .vertical)
        v.fill(column([head, f, gap, stack([spacer(), apply])]))
        job = Job("measure", ["paths": paths]) { [weak self] r in
            guard case .success(let x) = r, let n = x as? [[NSNumber]] else {
                self?.size.stringValue = "–"
                return
            }
            let items = n.reduce(0) { $0 + $1[0].intValue }, total = n.reduce(Int64(0)) { $0 + $1[1].int64Value }
            self?.size.stringValue = bytes(total) + (total >= 1000 ? " (\(total.formatted()) bytes)" : "") + (items > 1 ? " in \(count(items, "item"))" : "")
        }
    }
    private func apply() {
        let mode = boxes.enumerated().reduce(before.0 & ~0o777) { $1.element.on ? $0 | 0o400 >> UInt32($1.offset) : $0 }
        var c: JSON = [:]
        if mode != before.0 { c["mode"] = mode }
        if hidden.on != before.1 { c["hidden"] = hidden.on }
        if abs(modified.dateValue.timeIntervalSince(before.2)) >= 1 { c["mtime"] = Int64(modified.dateValue.timeIntervalSince1970) }
        do {
            try Engine.call("set_attributes", ["path": path, "change": c])
            main.refresh()
            window.close()
        } catch { Sheet.error(on: window, "The changes were not applied", error) }
    }
    override func closing() { job?.cancel() }
}

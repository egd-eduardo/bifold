import AppKit

extension NSView {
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
    private let name = field("", tr("All files, or *.txt;*.md")), text = field("", tr("Anything")), root: NSTextField
    private let mode = popup([("wildcard", tr("Wildcards")), ("contains", tr("Contains")), ("regex", tr("Regular expression"))], "wildcard")
    private let regex = check(tr("Regular expression")), exact = check(tr("Match case")), hidden = check(tr("Hidden files"), settings.searchHidden), archives = check(tr("Inside archives (names only)"), settings.searchArchives)
    private let min = field("", tr("any"), width: 70), max = field("", tr("any"), width: 70), days = field("", tr("any"), width: 60), exts = field("", tr("any, or jpg png"), width: 160)
    private let status = label(tr("Press Return to search."), size: 12, color: .secondaryLabelColor)
    private let table = TextTable([.init(title: tr("Name"), width: 220), .init(title: tr("Folder"), width: 330), .init(title: tr("Size"), width: 80, right: true), .init(title: tr("Date Modified"), width: 150), .init(title: tr("Match"), width: 320)])
    private var hits: [JSON] = []
    private var job: Job?
    /// The folder the results are from
    private var searched = ""
    private(set) lazy var list = ActionButton(tr("List All in Panel")) { [weak self] in self?.listAll() }
    private lazy var go = ActionButton(tr("Search")) { [weak self] in self?.toggle() }

    init(_ path: String, _ m: MainWindow) {
        (main, root) = (m, field(path))
        let v = NSView()
        super.init(tr("Find Files"), size: .init(width: 980, height: 600), content: v)
        let f = form([
            (tr("Name:"), stack([name, mode])), (tr("Containing text:"), stack([text, regex, exact])), (tr("Search in:"), root),
            (tr("Only:"), stack([label(tr("size")), min, label(tr("to")), max, label(tr("KB,  changed in the last")), days, label(tr("days,  types")), exts, spacer()])), (tr("Also search:"), stack([hidden, archives, spacer()])),
        ])
        go.keyEquivalent = "\r"
        let show = ActionButton(tr("Show in Panel")) { [weak self] in self.map { $0.reveal($0.table.table.selectedRow) } }
        let view = ActionButton(tr("View")) { [weak self] in self?.view() }
        list.toolTip = tr("Shows the files found in the active panel, where you can select, copy, move and rename them together")
        list.isEnabled = false
        v.fill(column([f, table, stack([status, spacer(), view, show, list, go])]))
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
        list.isEnabled = false
        table.rows = 0
        searched = (root.stringValue as NSString).expandingTildeInPath
        go.title = tr("Stop")
        status.stringValue = tr("Searching…")
        Store.shared.update(notify: false) { ($0.searchHidden, $0.searchArchives) = (hidden.on, archives.on) }
        let q: JSON = ["roots": [searched], "criteria": c, "text": text.stringValue, "text_regex": regex.on, "text_case_sensitive": exact.on,
                       "include_hidden": hidden.on, "in_archives": archives.on, "max_results": settings.searchLimit]
        job = Job("search", ["query": q]) { [weak self] r in
            guard let self else { return }
            job = nil
            go.title = tr("Search")
            switch r {
            case .success(let v):
                let d = v as? JSON ?? [:]
                status.stringValue = tr("{} in {}", count(hits.count, "result"), count(d["scanned"] as? Int ?? 0, "item"))
                    + (d["truncated"] as? Bool == true ? " " + tr("(stopped at the limit set in Settings)") : "") + ((d["unreadable"] as? Int).flatMap { $0 > 0 ? " · " + tr("{} could not be read", count($0, "item")) : nil } ?? "")
            case .failure(let e): status.stringValue = e.kind == "cancelled" ? tr("Stopped. {} so far.", count(hits.count, "result")) : e.message
            }
        }
        job?.onItems = { [weak self] in
            guard let self else { return }
            hits += $0
            let s = table.table.selectedRowIndexes
            table.table.noteNumberOfRowsChanged()
            table.rows = hits.count
            list.isEnabled = hits.contains { $0["inner"] == nil }
            table.table.selectRowIndexes(s, byExtendingSelection: false)
            status.stringValue = tr("Searching… {}", count(hits.count, "result"))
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
    /// Files inside archives are not files of their own, so they stay here.
    private func listAll() {
        let files = hits.filter { $0["inner"] == nil }.compactMap { $0["path"] as? String }, inside = hits.count { $0["inner"] != nil }
        do {
            guard let l = fromJSON(Location.self, try Engine.call("keep_found", ["root": searched, "paths": files])) else { return }
            if inside > 0 { status.stringValue = tr("{} inside archives cannot be listed in a panel.", count(inside, "result")) }
            main.window.makeKeyAndOrderFront(nil)
            main.active.focus()
            main.active.go(l)
        } catch { Sheet.error(on: window, tr("The results could not be listed"), error) }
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
    private let content = check(tr("Compare content (slower, exact)")), hidden = check(tr("Hidden files"), settings.showHidden), sub = check(tr("Subfolders"), true), same = check(tr("Show identical files"))
    private let direction = popup([("both", tr("Update both sides (never deletes)")), ("update_right", tr("Update right →")), ("update_left", tr("← Update left")), ("mirror_right", tr("Mirror to right → (deletes extra files)")), ("mirror_left", tr("← Mirror to left (deletes extra files)"))], "both")
    private let status = label("", size: 12, color: .secondaryLabelColor)
    private let table = TextTable([.init(title: tr("Name"), width: 330), .init(title: tr("Left"), width: 220), .init(title: tr("Action"), width: 130), .init(title: tr("Right"), width: 220)])
    private(set) var pairs: [JSON] = []
    private(set) var changes: [String] = []
    private var shown: [Int] = []
    private var job: Job?
    private lazy var run = ActionButton(tr("Synchronise…")) { [weak self] in self?.confirm() }
    private static let actions = [("none", tr("Skip")), ("copy_right", tr("Copy →")), ("copy_left", tr("← Copy")), ("delete_left", tr("Delete left")), ("delete_right", tr("Delete right"))]

    init(_ l: String, _ r: String, _ m: MainWindow) {
        (left, right, main) = (l, r, m)
        let v = NSView()
        super.init(tr("Compare and Synchronise"), size: .init(width: 960, height: 600), content: v)
        let paths = stack([label((l as NSString).abbreviatingWithTildeInPath, weight: .medium), label("⇄", color: .secondaryLabelColor), label((r as NSString).abbreviatingWithTildeInPath, weight: .medium), spacer()])
        let again = ActionButton(tr("Compare Again")) { [weak self] in self?.compare0() }
        run.keyEquivalent = "\r"
        v.fill(column([paths, stack([direction, sub, hidden, content, same, spacer()], spacing: 14), table, stack([status, spacer(), again, run])]))
        (direction.target, direction.action) = (self, #selector(propose))
        (same.target, same.action) = (self, #selector(filter))
        for b in [content, hidden, sub] { (b.target, b.action) = (self, #selector(compare)) }
        table.text = { [weak self] r, c in
            guard let self, let p = pairs[safe: shown[r]] else { return "" }
            if c == 0 { return p["rel"] as? String ?? "" }
            guard c != 2, let s = p[c == 1 ? "left" : "right"] as? JSON else { return "" }
            return s["is_dir"] as? Bool == true ? tr("Folder") : "\(bytes((s["size"] as? NSNumber)?.int64Value ?? 0)) · \(date((s["mtime"] as? NSNumber)?.int64Value ?? 0))"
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
            b.setAccessibilityLabel(tr("Action for {}", p["rel"] as? String ?? ""))
            return b
        }
        compare0()
    }
    @objc private func compare() { compare0() }
    private func compare0() {
        job?.cancel()
        status.stringValue = tr("Comparing…")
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
        job?.onProgress = { [weak self] p in if self?.job != nil { self?.status.stringValue = tr("Comparing… {}", count(p.itemsDone, "item")) } }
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
        status.stringValue = differ == 0 ? tr("The folders are identical.") : tr("{} · {} to copy · {} to delete", count(differ, "difference"), number(copies), number(deletes))
        run.isEnabled = copies + deletes > 0
    }
    private func confirm() {
        let what = [copies > 0 ? tr("{} will be copied, replacing older versions.", count(copies, "item")) : nil, deletes > 0 ? tr("{} will be moved to the Trash.", count(deletes, "item")) : nil].compactMap { $0 }
        Sheet.show(on: window, tr("Apply these changes?"), what.joined(separator: "\n"), buttons: [tr("Synchronise"), tr("Cancel")], destructive: deletes > 0, symbol: "arrow.left.arrow.right") { if $0 == 0 { self.apply() } }
    }
    func apply() {
        let steps = zip(pairs, changes).filter { $1 != "none" }.map { ["pair": $0, "change": $1] as JSON }
        OperationManager.shared.run(tr("Synchronise folders"), "synchronise", ["left": left, "right": right, "steps": steps, "permanent": false], window: window, retry: nil) { [weak self] _ in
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
    private let name = field("[N]"), ext = field("[E]", width: 90), find = field("", tr("Text to find")), replace = field("", tr("Replacement"))
    private let regex = check(tr("Regular expression")), exact = check(tr("Match case"))
    private let letters = popup([("keep", tr("Keep case")), ("lower", tr("lower case")), ("upper", tr("UPPER CASE")), ("title", tr("Title Case"))], "keep")
    private let start = field("1", width: 50), step = field("1", width: 50), digits = field("1", width: 50)
    private let status = label("", size: 12, color: .secondaryLabelColor)
    private let table = TextTable([.init(title: tr("Current Name"), width: 300), .init(title: tr("New Name"), width: 300), .init(title: tr("Problem"), width: 220)])
    private var plan: [JSON] = []
    private lazy var run = ActionButton(tr("Rename")) { [weak self] in self?.apply() }

    init(_ p: [String], _ m: MainWindow) {
        (paths, main) = (p, m)
        let v = NSView()
        super.init(tr("Rename {}", count(p.count, "item")), size: .init(width: 880, height: 560), content: v)
        let f = form([
            (tr("Name:"), stack([name, label("."), ext])), (tr("Find:"), stack([find, label("→"), replace])), ("", stack([regex, exact, letters, spacer()], spacing: 14)),
            (tr("Counter:"), stack([label(tr("start")), start, label(tr("step")), step, label(tr("digits")), digits, spacer()])),
        ])
        let help = label(tr("[N] name · [N1-5] characters 1 to 5 · [E] extension · [C] counter · [P] folder · [Y] [M] [D] [h] [m] [s] date modified"), size: 11, color: .tertiaryLabelColor)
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
            status.stringValue = bad > 0 ? tr("{} cannot be used", count(bad, "name")) : tr("{} will be renamed", count(n, "item"))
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
        } catch { Sheet.error(on: window, tr("Nothing was renamed"), error) }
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
    private let table = TextTable([.init(title: tr("File"), width: 260), .init(title: tr("Checksum"), width: 460), .init(title: tr("Result"), width: 140)])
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
        super.init(list == nil ? tr("Checksums") : tr("Verify Checksums"), size: .init(width: 900, height: 400), content: v)
        let copy = ActionButton(tr("Copy")) { [weak self] in
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(self?.report ?? "", forType: .string)
        }
        let save = ActionButton(tr("Save…")) { [weak self] in self?.save() }
        v.fill(column([table, stack(list == nil ? [algorithm, status, spacer(), copy, save] : [status, spacer()])]))
        (algorithm.target, algorithm.action) = (self, #selector(again))
        table.text = { [weak self] r, c in
            guard let s = self?.sums[r] else { return "" }
            return [s["path"] as? String ?? "", s["sum"] as? String ?? "", s["error"] as? String ?? (s["ok"] as? Bool).map { $0 ? tr("Matches") : tr("Does not match") } ?? ""][c]
        }
        table.color = { [weak self] r, c in c == 2 ? (self?.sums[r]["ok"] as? Bool == true ? .systemGreen : .systemRed) : .labelColor }
        if let list { run("verify_checksums", ["path": list]) } else { again() }
    }
    @objc private func again() { run("checksums", ["paths": paths, "algorithm": algorithm.value]) }
    private func run(_ op: String, _ a: JSON) {
        job?.cancel()
        status.stringValue = tr("Reading…")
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
        job?.onProgress = { [weak self] p in if self?.job != nil { self?.status.stringValue = tr("Reading… {}%", Int((p.fraction ?? 0) * 100)) } }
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
            do { try self.report.write(to: u, atomically: true, encoding: .utf8) } catch { Sheet.error(on: self.window, tr("The file was not saved"), error) }
        }
    }
    override func closing() { job?.cancel() }
}

// MARK: Duplicates

@MainActor
final class DuplicatesWindow: ToolWindow {
    private unowned let main: MainWindow
    private let table = TextTable([.init(title: tr("Name"), width: 260), .init(title: tr("Folder"), width: 460), .init(title: tr("Size"), width: 90, right: true)])
    private let status = label(tr("Searching…"), size: 12, color: .secondaryLabelColor)
    private var rows: [(String, Int64, Int)] = []
    private var job: Job?
    init(_ root: String, _ m: MainWindow) {
        main = m
        let v = NSView()
        super.init(tr("Duplicates in “{}”", (root as NSString).lastPathComponent), size: .init(width: 880, height: 520), content: v)
        let show = ActionButton(tr("Show in Panel")) { [weak self] in self.map { $0.reveal($0.table.table.selectedRow) } }
        let trash = ActionButton(tr("Move Selected to Trash…")) { [weak self] in self?.trash() }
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
                status.stringValue = g.isEmpty ? tr("There are no duplicates.") : tr("{} of identical files, {} could be freed. Neighbouring groups alternate in colour.", count(g.count, "group"), bytes(waste))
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
            return Sheet.show(on: window, tr("Keep at least one copy"), tr("All copies of “{}” are selected. Deselect the one you want to keep.", (rows.first { $0.2 == g }!.0 as NSString).lastPathComponent), buttons: ["OK"], symbol: "exclamationmark.triangle") { _ in }
        }
        let paths = sel.map { rows[$0].0 }
        Sheet.show(on: window, tr("Move {} to the Trash?", count(paths.count, "file")), tr("At least one copy of each file is kept."), buttons: [tr("Move to Trash"), tr("Cancel")], symbol: "trash") { [self] in
            guard $0 == 0 else { return }
            OperationManager.shared.run(tr("Move {} to Trash", count(paths.count, "duplicate")), "delete", ["paths": paths, "permanent": false], window: self.window, retry: nil) { [weak self] _ in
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
    private let hidden = check(tr("Hidden")), modified = NSDatePicker()
    private let size = label(tr("Calculating…"))
    private var job: Job?
    private var before: (UInt32, Bool, Date) = (0, false, .distantPast)

    init(_ paths: [String], _ m: MainWindow) {
        (main, path) = (m, paths[0])
        let v = NSView()
        let one = paths.count == 1
        super.init(one ? (path as NSString).lastPathComponent : count(paths.count, "item"), size: .init(width: 460, height: one ? 470 : 200), content: v)
        let icon = NSImageView(image: one ? NSWorkspace.shared.icon(forFile: path) : NSWorkspace.shared.icon(for: .folder))
        icon.widthAnchor.constraint(equalToConstant: 48).isActive = true
        icon.heightAnchor.constraint(equalToConstant: 48).isActive = true
        let url = URL(fileURLWithPath: path)
        let r = try? url.resourceValues(forKeys: [.localizedTypeDescriptionKey, .isHiddenKey])
        let a = (try? FileManager.default.attributesOfItem(atPath: path)) ?? [:]
        let mode = UInt32((a[.posixPermissions] as? NSNumber)?.intValue ?? 0)
        let when = a[.modificationDate] as? Date ?? Date()
        before = (mode, r?.isHidden ?? false, when)
        modified.locale = Language.locale
        let head = stack([icon, stack([label(window.title, size: 16, weight: .semibold), label(one ? r?.localizedTypeDescription ?? "" : tr("Several items"), color: .secondaryLabelColor)], .vertical, spacing: 2)], spacing: 12)
        size.font = .monospacedDigitSystemFont(ofSize: 13, weight: .regular)
        var rows: [(String, NSView)] = [(tr("Size:"), size)]
        if one {
            let where_ = label((path as NSString).deletingLastPathComponent)
            where_.isSelectable = true
            rows.append((tr("Where:"), where_))
            if let t = try? FileManager.default.destinationOfSymbolicLink(atPath: path) { rows.append((tr("Links to:"), label(t))) }
            rows.append((tr("Created:"), label((a[.creationDate] as? Date).map { date(Int64($0.timeIntervalSince1970)) } ?? "–")))
            modified.datePickerElements = [.yearMonthDay, .hourMinuteSecond]
            modified.dateValue = when
            rows.append((tr("Modified:"), modified))
            rows.append((tr("Owner:"), label(tr("{} · group {}", a[.ownerAccountName] as? String ?? "–", a[.groupOwnerAccountName] as? String ?? "–"))))
            func caption(_ t: String) -> NSTextField {
                let l = label(t, size: 11, color: .secondaryLabelColor)
                l.setContentCompressionResistancePriority(.required, for: .horizontal)
                return l
            }
            let grid = NSGridView(views: [["", tr("Read"), tr("Write"), tr("Run / open")].map { caption($0) }] + [tr("Owner"), tr("Group"), tr("Everyone")].enumerated().map { i, who in
                [caption(who)] + (0..<3).map { k in
                    let b = check("", mode & (0o400 >> UInt32(i * 3 + k)) != 0)
                    b.setAccessibilityLabel("\(who), \([tr("Read"), tr("Write"), tr("Run / open")][k])")
                    boxes.append(b)
                    return b
                }
            })
            grid.rowSpacing = 4
            grid.columnSpacing = 14
            rows.append((tr("Permissions:"), grid))
            hidden.state = before.1 ? .on : .off
            rows.append(("", hidden))
        }
        let f = form(rows)
        let apply = ActionButton(tr("Apply")) { [weak self] in self?.apply() }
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
            self?.size.stringValue = bytes(total) + (total >= 1000 ? " (" + count(Int(total), "byte") + ")" : "") + (items > 1 ? " · " + count(items, "item") : "")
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
        } catch let e as EngineError where e.admin {
            main.offerAdmin(tr("The changes were not applied"), e.localizedDescription + "\n\n" + tr("An administrator may be allowed to do it. This step cannot be undone from Bifold."), on: window) { [self] in
                main.runAsAdmin([["do": "set_attributes", "path": path, "change": c]], on: window) { [self] in
                    main.refresh()
                    window.close()
                }
            }
        } catch { Sheet.error(on: window, tr("The changes were not applied"), error) }
    }
    override func closing() { job?.cancel() }
}

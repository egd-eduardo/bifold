import AppKit

@MainActor
final class Operation {
    let title: String
    let started = Date()
    /// Goes on when Bifold quits, so nobody has to wait for it.
    let outlives: Bool
    fileprivate(set) var job: Job?
    fileprivate(set) var progress = Job.Progress([:])
    fileprivate(set) var outcome: String?
    fileprivate(set) var errors: [EngineError] = []
    fileprivate let row = OperationRow()
    init(_ t: String, outlives o: Bool = false) { (title, outlives) = (t, o) }
}

/// Runs file operations and shows their progress. The engine remembers how they ended.
@MainActor
final class OperationManager {
    static let shared = OperationManager()
    private(set) var active: [Operation] = []
    let strip = stack([], .vertical, spacing: 1)
    var historyChanged: () -> Void = {}
    private var questions: [(Operation, Job.Question)] = []
    private var asking = false

    private init() { strip.isHidden = true }

    /// `then` is told whether the work ran to its end, with or without skipped items.
    func run(_ title: String, _ op: String, _ args: JSON, window: NSWindow, retry: ((EngineError) -> Bool)? = nil, outlives: Bool = false, quiet: Bool = false, then: @escaping (Any?) -> Void = { _ in }) {
        let o = Operation(title, outlives: outlives)
        active.append(o)
        o.row.set(o)
        // Quick operations finish without a flash of progress.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { MainActor.assumeIsolated {
            if o.outcome == nil, !quiet { self.reveal(o) }
        } }
        let job = Job(op, args.merging(["title": title]) { a, _ in a }) { [weak self] r in self?.finish(o, r, window, retry, then) }
        o.job = job
        job.onProgress = { p in
            o.progress = p
            o.row.set(o)
        }
        job.onAsk = { [weak self] q in
            self?.reveal(o)
            self?.questions.append((o, q))
            self?.askNext(window)
        }
    }
    private func reveal(_ o: Operation) {
        guard o.row.superview == nil else { return }
        strip.addArrangedSubview(o.row)
        o.row.widthAnchor.constraint(equalTo: strip.widthAnchor).isActive = true
        strip.isHidden = false
    }
    private func finish(_ o: Operation, _ r: Result<Any, EngineError>, _ window: NSWindow, _ retry: ((EngineError) -> Bool)?, _ then: @escaping (Any?) -> Void) {
        active.removeAll { $0 === o }
        questions.removeAll { $0.0 === o }
        o.row.removeFromSuperview()
        strip.isHidden = strip.arrangedSubviews.isEmpty
        var value: Any?
        switch r {
        case .success(let v):
            value = v
            let d = v as? JSON
            o.errors = (d?["errors"] as? [Any] ?? []).map(EngineError.init)
            let skipped = (d?["skipped"] as? Int ?? 0) + o.errors.count
            o.outcome = skipped == 0 ? tr("Completed") : tr("Completed, {} skipped", count(skipped, "item"))
        case .failure(let e) where e.kind == "cancelled": o.outcome = tr("Cancelled")
        case .failure(let e):
            o.outcome = tr("Failed")
            o.errors = [e]
            if retry?(e) == true { return }
        }
        historyChanged()
        then(value)
        if case .failure(let e) = r, e.kind != "cancelled" {
            let more = Past.all().first.map { $0.canContinue && !o.outlives && $0.time >= Int64(o.started.timeIntervalSince1970) - 1 } ?? false
            Sheet.show(on: window, tr("{} did not finish", o.title), e.localizedDescription + (more ? "\n\n" + tr("When the cause is gone, you can continue it from Operation History.") : ""), buttons: ["OK"], symbol: "exclamationmark.triangle") { _ in }
        } else if !o.errors.isEmpty {
            let tasks = (value as? JSON)?["admin"] as? [JSON] ?? []
            if !tasks.isEmpty { return offerAdmin(o, tasks, window, then) }
            let list = o.errors.prefix(8).map { "• \($0.path.map { ($0 as NSString).lastPathComponent + ": " } ?? "")\($0.message)" }
            Sheet.show(on: window, tr("{} could not be processed", count(o.errors.count, "item")),
                       list.joined(separator: "\n") + (o.errors.count > 8 ? "\n" + tr("…and more in Operation History") : ""), buttons: ["OK"], symbol: "exclamationmark.triangle") { _ in }
        }
    }

    /// One question for everything the system refused, after the rest is done.
    private func offerAdmin(_ o: Operation, _ tasks: [JSON], _ window: NSWindow, _ then: @escaping (Any?) -> Void) {
        let refused = o.errors.filter(\.admin), others = o.errors.count - refused.count, deletes = tasks.contains { $0["do"] as? String == "delete" }
        let list = refused.prefix(8).map { "• \((($0.path ?? "") as NSString).lastPathComponent)" }.joined(separator: "\n") + (refused.count > 8 ? "\n" + tr("…and {} more", number(refused.count - 8)) : "")
        let more = others > 0 ? "\n\n" + tr("{} could not be processed for other reasons; see Operation History.", count(others, "item")) : ""
        let what = deletes ? tr("An administrator deletes them for good, not into your Trash. You can’t undo this.") : tr("An administrator may be allowed to do it. This step cannot be undone from Bifold.")
        Sheet.show(on: window, tr("The system refused {}", count(refused.count, "item")), list + more + "\n\n" + what, buttons: [deletes ? tr("Delete as Administrator") : tr("Continue as Administrator"), tr("Cancel")], destructive: deletes, symbol: "lock.shield") {
            guard $0 == 0 else { return }
            self.run(tr("{} as administrator", o.title), "as_admin", ["tasks": tasks], window: window, retry: nil) { v in
                Admin.changed()
                then(v)
            }
        }
    }

    static func warnOfSpace(needed: Int64, free: Int64, on window: NSWindow, _ answer: @escaping (String) -> Void) {
        Sheet.show(on: window, tr("There may not be enough space"), tr("This needs {}, but only {} is free at the destination. Free up {} or more and check again. If you continue, items that do not fit are not copied, and their originals stay where they are.", bytes(needed), bytes(free), bytes(needed - free)),
                   buttons: [tr("Check Again"), tr("Continue Anyway"), tr("Cancel")], symbol: "externaldrive.badge.exclamationmark") { answer(["retry", "replace", "cancel"][$0]) }
    }

    private func askNext(_ window: NSWindow) {
        guard !asking, let (o, q) = questions.first else { return }
        questions.removeFirst()
        asking = true
        let all = check(q.isConflict ? tr("Do the same for all remaining conflicts") : tr("Do the same for all remaining errors"))
        let answer: (String) -> Void = { a in
            o.job?.answer(a, all: all.on)
            self.asking = false
            self.askNext(window)
        }
        if q.isSpace {
            Self.warnOfSpace(needed: q.sourceSize, free: q.targetSize, on: window, answer)
        } else if q.isConflict {
            let name = (q.target as NSString).lastPathComponent
            func card(_ t: String, _ path: String, _ size: Int64, _ time: Int64, newer: Bool) -> NSView {
                let img = NSImageView(image: NSWorkspace.shared.icon(forFile: path))
                img.widthAnchor.constraint(equalToConstant: 36).isActive = true
                img.heightAnchor.constraint(equalToConstant: 36).isActive = true
                return stack([img, stack([
                    label(t + (newer ? " · " + tr("newer") : ""), size: 12, weight: .semibold),
                    label("\(bytes(size)) · \(date(time))", size: 12, color: .secondaryLabelColor),
                    label((path as NSString).deletingLastPathComponent, size: 11, color: .tertiaryLabelColor),
                ], .vertical, spacing: 2)], spacing: 12)
            }
            let body = stack([
                card(tr("Existing item"), q.target, q.targetSize, q.targetTime, newer: q.targetTime > q.sourceTime),
                card(tr("New item"), q.source, q.sourceSize, q.sourceTime, newer: q.sourceTime > q.targetTime), all,
            ], .vertical, spacing: 12)
            let choices: [(String, String)] = (q.canReplace ? [(tr("Replace"), "replace")] : []) + [(tr("Keep Both"), "keep_both"), (tr("Skip"), "skip")]
                + (q.canReplace ? [(tr("If Newer"), "replace_older")] : []) + [(tr("Cancel"), "cancel")]
            Sheet.show(on: window, tr("“{}” already exists", name), content: body, buttons: choices.map(\.0), width: 590, symbol: "doc.on.doc") { answer(choices[$0].1) }
        } else {
            Sheet.show(on: window, tr("“{}” could not be processed", (q.source as NSString).lastPathComponent), q.message, content: all,
                       buttons: [tr("Retry"), tr("Skip"), tr("Cancel")], symbol: "exclamationmark.triangle") { answer(["retry", "skip", "cancel"][$0]) }
        }
    }
}

@MainActor
final class OperationRow: NSView {
    private let name = label("", size: 12, weight: .medium)
    private let detail = label("", size: 11, color: .secondaryLabelColor)
    private let bar = NSProgressIndicator()
    private lazy var pause = ActionButton("", symbol: "pause.fill") { [weak self] in
        self?.op?.job?.togglePause()
        self?.op.map { self?.set($0) }
    }
    private weak var op: Operation?
    init() {
        super.init(frame: .zero)
        bar.controlSize = .small
        bar.maxValue = 1
        let stop = ActionButton("", symbol: "xmark") { [weak self] in self?.op?.job?.cancel() }
        for (b, t) in [(pause, tr("Pause or resume")), (stop, tr("Cancel"))] {
            b.bezelStyle = .circular
            b.controlSize = .small
            b.toolTip = t
            b.setAccessibilityLabel(t)
        }
        detail.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        let text = stack([name, bar, detail], .vertical, spacing: 3)
        for v in [name, bar, detail] as [NSView] { v.widthAnchor.constraint(equalTo: text.widthAnchor).isActive = true }
        fill(stack([text, pause, stop], spacing: 10), .init(top: 8, left: 14, bottom: 8, right: 14))
    }
    required init?(coder: NSCoder) { nil }
    func set(_ o: Operation) {
        op = o
        let p = o.progress
        let paused = o.job?.paused ?? false
        name.stringValue = o.title + (p.current.isEmpty ? "" : " — \((p.current as NSString).lastPathComponent)")
        bar.isIndeterminate = p.fraction == nil
        if let f = p.fraction { bar.doubleValue = f } else if !paused { bar.startAnimation(nil) }
        var parts = [paused ? tr("Paused") : p.phase]
        if p.itemsTotal > 1 { parts.append(tr("{} of {} items", number(p.itemsDone), number(p.itemsTotal))) }
        if p.bytesTotal > 0 { parts.append(tr("{} of {}", bytes(p.bytesDone), bytes(p.bytesTotal))) }
        if !paused, p.speed > 0 { parts.append("\(bytes(p.speed))/s") }
        if !paused, let e = p.eta, e > 0, let t = Self.time.string(from: TimeInterval(e)) { parts.append(tr("{} left", t)) }
        detail.stringValue = parts.joined(separator: " · ")
        pause.image = NSImage(systemSymbolName: paused ? "play.fill" : "pause.fill", accessibilityDescription: nil)
    }
    private static let time: DateComponentsFormatter = {
        let f = DateComponentsFormatter()
        f.unitsStyle = .abbreviated
        f.maximumUnitCount = 2
        return f
    }()
}

/// Whether the helper with the rights of an administrator is running.
enum Admin {
    /// The main window shows it.
    @MainActor static var changed: () -> Void = {}
    static var active: Bool { (try? Engine.call("admin_active")) as? Bool ?? false }
    static func leave() -> Bool { (try? Engine.call("admin_leave")) as? Bool ?? false }
}

/// Something that was done, as the engine remembers it.
struct Past {
    let id: UInt64, time: Int64, title: String, undoTitle: String, result: String, problems: [String], from: String, to: String
    let kept: Int64, canUndo: Bool, canContinue: Bool, undone: Bool, isUndo: Bool
    init?(_ any: Any) {
        guard let d = any as? JSON, let n = d["id"] as? NSNumber else { return nil }
        func s(_ k: String) -> String { d[k] as? String ?? "" }
        func b(_ k: String) -> Bool { d[k] as? Bool ?? false }
        (id, time, kept) = (n.uint64Value, (d["time"] as? NSNumber)?.int64Value ?? 0, (d["kept"] as? NSNumber)?.int64Value ?? 0)
        (title, undoTitle, result, from, to) = (s("title"), s("undo_title"), s("result"), s("from"), s("to"))
        (canUndo, canContinue, undone, isUndo, problems) = (b("can_undo"), b("can_continue"), b("undone"), b("is_undo"), d["problems"] as? [String] ?? [])
    }
    static func all() -> [Past] { ((try? Engine.call("history")) as? [Any] ?? []).compactMap(Past.init) }
    static func next(redo: Bool) -> Past? { (try? Engine.call("next_undo", ["redo": redo])).flatMap(Past.init) }

    /// Copies what is still missing. What arrived already is not copied again.
    @MainActor static func resume(_ e: Past, on window: NSWindow, _ main: MainWindow?) {
        OperationManager.shared.run(e.title, "continue", ["id": e.id, "options": ["conflict": settings.conflict, "verify": settings.verifyCopies]], window: window, retry: nil) { _ in main?.refresh() }
    }
    /// After a power failure, say. Asked once.
    @MainActor static func offerToContinue(_ main: MainWindow) {
        guard let e = (try? Engine.call("interrupted")).flatMap(Past.init) else { return }
        Sheet.show(on: main.window, tr("{} was interrupted", e.title), date(e.time) + "\n" + (e.to.isEmpty ? "" : tr("To: {}", e.to) + "\n") + "\n" + tr("Bifold can do the rest now. You can also continue later from Operation History."),
                   buttons: [tr("Continue"), tr("Not Now")], symbol: "clock.arrow.circlepath") {
            if $0 == 0 { resume(e, on: main.window, main) } else { _ = try? Engine.call("leave_interrupted", ["id": e.id]) }
        }
    }
    /// Says what will happen, and does it if the person agrees.
    @MainActor static func undo(_ e: Past, on window: NSWindow, _ main: MainWindow?) {
        do {
            let lines = (try Engine.call("preview_undo", ["id": e.id])) as? [String] ?? []
            let text = ([date(e.time)] + lines.map { "• \($0)" }).joined(separator: "\n") + "\n\n" + tr("Nothing is overwritten or deleted for good. What has changed since stays as it is.")
            Sheet.show(on: window, e.undoTitle, text, buttons: [e.isUndo ? tr("Redo") : tr("Undo"), tr("Cancel")], symbol: e.isUndo ? "arrow.uturn.forward" : "arrow.uturn.backward") {
                guard $0 == 0 else { return }
                OperationManager.shared.run(e.undoTitle, "undo", ["id": e.id], window: window, retry: nil) { _ in main?.refresh() }
            }
        } catch { Sheet.error(on: window, tr("This cannot be undone"), error) }
    }
}

@MainActor
final class HistoryWindow: ToolWindow {
    private static var shared: HistoryWindow?
    private let table = TextTable([.init(title: tr("Started"), width: 150), .init(title: tr("Operation"), width: 330), .init(title: tr("Result"), width: 180)])
    private let details = label("", size: 12, color: .secondaryLabelColor, wrap: true)
    private(set) var list: [Past] = []
    private weak var main: MainWindow?
    private(set) lazy var undo = ActionButton(tr("Undo…")) { [weak self] in
        guard let self, let e = chosen else { return }
        Past.undo(e, on: window, main)
    }
    private(set) lazy var more = ActionButton(tr("Continue")) { [weak self] in
        guard let self, let e = chosen else { return }
        Past.resume(e, on: window, main)
    }
    private(set) lazy var clear = ActionButton(tr("Clear History…")) { [weak self] in
        guard let self else { return }
        Sheet.show(on: window, tr("Clear the history?"), tr("Your files stay as they are, but nothing done so far can be undone any more. Replaced files that were kept are deleted."), buttons: [tr("Clear"), tr("Cancel")]) {
            guard $0 == 0 else { return }
            _ = try? Engine.call("clear_history")
            self.reload()
        }
    }
    var chosen: Past? { list[safe: table.table.selectedRow] }
    @discardableResult static func show(_ main: MainWindow? = nil) -> HistoryWindow {
        let w = shared ?? HistoryWindow(main)
        shared = w
        w.present()
        return w
    }
    private init(_ m: MainWindow?) {
        main = m
        let line = stack([details], spacing: 10, align: .top)
        let v = stack([table, line], .vertical, spacing: 12)
        super.init(tr("Operation History"), size: .init(width: 740, height: 420), content: v)
        for x in [table, line] as [NSView] { x.widthAnchor.constraint(equalTo: v.widthAnchor).isActive = true }
        for b in [clear, more, undo] { line.addArrangedSubview(b); b.setContentCompressionResistancePriority(.required, for: .horizontal) }
        details.setContentHuggingPriority(.init(1), for: .horizontal)
        table.text = { [weak self] r, c in
            guard let e = self?.list[safe: r] else { return "" }
            return [date(e.time), e.title, e.result][c]
        }
        table.color = { [weak self] r, c in
            guard let e = self?.list[safe: r] else { return .labelColor }
            return e.undone ? .secondaryLabelColor : c == 2 && !e.problems.isEmpty ? .systemOrange : .labelColor
        }
        table.open = { [weak self] _ in if self?.undo.isEnabled == true { self?.undo.run() } }
        table.table.allowsMultipleSelection = false
        table.selected = { [weak self] in self?.picked() }
        OperationManager.shared.historyChanged = { [weak self] in self?.reload() }
        reload()
    }
    func select(_ i: Int) { table.table.selectRowIndexes([i], byExtendingSelection: false) }
    private func reload() {
        let id = chosen?.id
        list = Past.all()
        table.rows = list.count
        if let i = list.firstIndex(where: { $0.id == id }) { select(i) }
        picked()
    }
    private func picked() {
        clear.isEnabled = !list.isEmpty
        undo.isEnabled = chosen?.canUndo ?? false
        more.isEnabled = chosen?.canContinue ?? false
        undo.title = chosen?.isUndo == true ? tr("Redo…") : tr("Undo…")
        guard let e = chosen else {
            let kept = list.reduce(0) { $0 + $1.kept }
            details.stringValue = tr("Select an operation to see more about it.") + (kept > 0 ? "\n" + tr("Replaced files kept for undoing: {}", bytes(kept)) : "")
            return
        }
        var s: [String] = []
        if !e.from.isEmpty { s.append(tr("From: {}", e.from)) }
        if !e.to.isEmpty { s.append(tr("To: {}", e.to)) }
        if e.kept > 0 { s.append(tr("Replaced files kept for undoing: {}", bytes(e.kept))) }
        if e.canContinue { s.append(tr("Continue does the rest. What arrived already is not copied again.")) }
        if !e.canUndo, !e.undone { s.append(tr("This cannot be undone")) }
        details.stringValue = (s + e.problems.prefix(8)).joined(separator: "\n")
    }
    override func closing() {
        OperationManager.shared.historyChanged = {}
        HistoryWindow.shared = nil
    }
}
extension Array { subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil } }

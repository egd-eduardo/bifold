import AppKit

@MainActor
final class Operation {
    let title: String
    let started = Date()
    fileprivate(set) var job: Job?
    fileprivate(set) var progress = Job.Progress([:])
    fileprivate(set) var outcome: String?
    fileprivate(set) var errors: [EngineError] = []
    fileprivate let row = OperationRow()
    init(_ t: String) { title = t }
}

/// Runs file operations, shows their progress and remembers how they ended.
@MainActor
final class OperationManager {
    static let shared = OperationManager()
    private(set) var active: [Operation] = []
    private(set) var history: [Operation] = []
    let strip = stack([], .vertical, spacing: 1)
    var historyChanged: () -> Void = {}
    private var questions: [(Operation, Job.Question)] = []
    private var asking = false

    private init() { strip.isHidden = true }

    /// `then` is told whether the work ran to its end, with or without skipped items.
    func run(_ title: String, _ op: String, _ args: JSON, window: NSWindow, retry: ((EngineError) -> Bool)? = nil, then: @escaping (Any?) -> Void = { _ in }) {
        let o = Operation(title)
        active.append(o)
        o.row.set(o)
        // Quick operations finish without a flash of progress.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { MainActor.assumeIsolated {
            if o.outcome == nil { self.reveal(o) }
        } }
        let job = Job(op, args) { [weak self] r in self?.finish(o, r, window, retry, then) }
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
    private func finish(_ o: Operation, _ r: Result<Any, EngineError>, _ window: NSWindow, _ retry: ((EngineError) -> Bool)?, _ then: (Any?) -> Void) {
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
        history.insert(o, at: 0)
        if history.count > 200 { history.removeLast() }
        historyChanged()
        then(value)
        if case .failure(let e) = r, e.kind != "cancelled" {
            Sheet.error(on: window, tr("{} did not finish", o.title), e)
        } else if !o.errors.isEmpty {
            let list = o.errors.prefix(8).map { "• \($0.path.map { ($0 as NSString).lastPathComponent + ": " } ?? "")\($0.message)" }
            Sheet.show(on: window, tr("{} could not be processed", count(o.errors.count, "item")),
                       list.joined(separator: "\n") + (o.errors.count > 8 ? "\n" + tr("…and more in Operation History") : ""), buttons: ["OK"], symbol: "exclamationmark.triangle") { _ in }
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
                    label(t + (newer ? " · " + "newer" : ""), size: 12, weight: .semibold),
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

@MainActor
final class HistoryWindow: ToolWindow {
    private static var shared: HistoryWindow?
    private let table = TextTable([.init(title: tr("Started"), width: 150), .init(title: tr("Operation"), width: 300), .init(title: tr("Result"), width: 180)])
    private let details = label(tr("Select an operation to see its problems."), size: 12, color: .secondaryLabelColor, wrap: true)
    static func show() {
        if shared == nil { shared = HistoryWindow() }
        shared?.present()
    }
    private init() {
        let v = stack([table, details], .vertical, spacing: 12)
        super.init(tr("Operation History"), size: .init(width: 700, height: 380), content: v)
        table.widthAnchor.constraint(equalTo: v.widthAnchor).isActive = true
        let m = OperationManager.shared
        table.text = { r, c in
            let o = m.history[r]
            return [date(Int64(o.started.timeIntervalSince1970)), o.title, o.outcome ?? ""][c]
        }
        table.color = { r, c in c == 2 && !m.history[r].errors.isEmpty ? .systemOrange : .labelColor }
        table.table.target = self
        table.table.action = #selector(picked)
        m.historyChanged = { [weak self] in self?.table.rows = m.history.count }
        m.historyChanged()
    }
    @objc private func picked() {
        guard let o = OperationManager.shared.history[safe: table.table.selectedRow] else { return }
        details.stringValue = o.errors.isEmpty ? tr("No problems.") : o.errors.prefix(20).map { "\($0.path ?? ""): \($0.message)" }.joined(separator: "\n")
    }
    override func closing() {
        OperationManager.shared.historyChanged = {}
        HistoryWindow.shared = nil
    }
}
extension Array { subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil } }

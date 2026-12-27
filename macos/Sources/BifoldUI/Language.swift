import Foundation

/// The words come from the engine, which has them for every system.
public enum Language {
    public private(set) nonisolated(unsafe) static var current = "en"
    /// For dates, sizes and numbers. The region stays the one of the Mac.
    private(set) nonisolated(unsafe) static var locale = Locale.current
    private nonisolated(unsafe) static var texts: [String: String] = [:]
    /// Code and name, for the choice in Settings.
    static var all: [(String, String)] {
        ((try? Engine.call("languages")) as? [JSON] ?? []).map { ($0["code"] as? String ?? "", $0["name"] as? String ?? "") }
    }

    /// Before the first window opens. What is on the screen keeps its language.
    @MainActor public static func start() {
        let own = ProcessInfo.processInfo.environment["BIFOLD_LANGUAGE"] ?? settings.language
        use(own.isEmpty ? Locale.preferredLanguages : [own])
        guard !own.isEmpty else { return }
        // The parts that the system draws, such as the panels for opening and saving, follow for as long as Bifold runs.
        let d = UserDefaults.standard, domain = UserDefaults.argumentDomain
        var given = d.volatileDomain(forName: domain)
        given["AppleLanguages"] = [["pt": "pt-PT", "zh": "zh-Hans"][own] ?? own] // To Apple, “pt” alone is Brazil's.
        d.removeVolatileDomain(forName: domain)
        d.setVolatileDomain(given, forName: domain)
    }
    static func use(_ wanted: [String]) {
        guard let d = (try? Engine.call("use_language", ["wanted": wanted])) as? JSON else { return }
        current = d["code"] as? String ?? "en"
        if Locale.current.language.languageCode?.identifier != current {
            locale = Locale(identifier: current + (Locale.current.region.map { "_" + $0.identifier } ?? ""))
        }
        texts = d["texts"] as? [String: String] ?? [:]
    }
    fileprivate static func text(_ english: String) -> String { texts[english] ?? english }

    /// Which form of a noun goes with a number, as `form` in the engine's i18n.rs.
    static func form(_ n: Int) -> Int {
        let ones = n % 10, tens = n % 100
        switch current {
        case "fr", "hi": return n > 1 ? 1 : 0
        case "lt": return ones == 1 && tens != 11 ? 0 : ones == 0 || 11..<20 ~= tens ? 2 : 1
        case "uk": return ones == 1 && tens != 11 ? 0 : 2..<5 ~= ones && !(12..<15 ~= tens) ? 1 : 2
        default: return n == 1 ? 0 : 1
        }
    }
    static func count(_ n: Int, _ one: String) -> String {
        let f = form(n), forms = text("{} " + (f == 0 ? one : one + "s")).components(separatedBy: "|")
        return insert(forms[min(max(f - 1, 0), forms.count - 1)], [number(n)])
    }
    fileprivate static func insert(_ pattern: String, _ values: [Any]) -> String {
        guard !values.isEmpty else { return pattern }
        var out = "", rest = Substring(pattern), next = 0
        while let a = rest.firstIndex(of: "{"), let b = rest[a...].firstIndex(of: "}") {
            out += rest[..<a]
            var i = next
            if let n = Int(rest[rest.index(after: a)..<b]) { i = n - 1 } else { next += 1 }
            if values.indices.contains(i) { out += "\(values[i])" }
            rest = rest[rest.index(after: b)...]
        }
        return out + rest
    }
}

/// A sentence in the person's language. Each “{}” is replaced by a value; a
/// translation may reorder them with “{1}”, “{2}”, …
func tr(_ english: String, _ values: Any...) -> String { Language.insert(Language.text(english), values) }

import AppKit

/// Coloured toolbar pictures: one colour for each kind of action.
extension Command {
    /// The filled form, which carries colour better at small sizes.
    private var filledSymbol: String? {
        switch self {
        case .makeDir: "folder.fill.badge.plus"
        case .newFile: "doc.fill.badge.plus"
        case .copy: "doc.on.doc.fill"
        case .move: "arrow.right.doc.on.clipboard"
        case .compareFiles: "square.split.2x1.fill"
        case .back: "arrow.left.circle.fill"
        case .forward: "arrow.right.circle.fill"
        case .up: "arrow.up.circle.fill"
        default: symbol.map { NSImage(systemSymbolName: $0 + ".fill", accessibilityDescription: nil) == nil ? $0 : $0 + ".fill" }
        }
    }
    /// The first colour is for a badge or detail, the second for the main shape.
    private var colours: [NSColor] {
        switch self {
        case .back, .forward, .up: [.white, .systemBlue]
        case .home: [.systemOrange]
        case .refresh, .checksums, .verifyChecksums, .testArchive: [.systemGreen]
        case .makeDir: [.systemGreen, .systemBlue]
        case .newFile: [.systemGreen, .systemTeal]
        case .copy: [.systemGreen]
        case .move, .join: [.systemIndigo]
        case .view: [.systemBlue, .systemBlue]
        case .find, .goTo, .openInOther, .reveal: [.systemBlue]
        case .edit, .rename, .multiRename: [.systemOrange]
        case .trash, .deletePermanently, .split: [.systemRed]
        case .pack, .unpack, .places: [.systemBrown]
        case .compareFolders, .compareFiles, .duplicates: [.systemPurple]
        case .swapPanels: [.systemTeal, .systemTeal]
        case .samePath, .newTab: [.white, .systemTeal]
        case .toggleHidden: [.systemPink]
        case .quickLook: [.white, .systemPink]
        case .operations: [.systemIndigo, .systemIndigo]
        case .folderSizes, .invert, .markAll, .unmarkAll, .selectGroup, .filter: [.systemMint]
        case .properties: [.white, .systemBlue]
        case .addFavourite: [.systemYellow]
        default: [.systemGray]
        }
    }
    @MainActor func icon(_ size: CGFloat = 15) -> NSImage? {
        let name = title.replacingOccurrences(of: "…", with: "")
        let look = NSImage.SymbolConfiguration(pointSize: size, weight: .medium)
        let paint = colours.count > 1 ? NSImage.SymbolConfiguration(paletteColors: colours) : NSImage.SymbolConfiguration(hierarchicalColor: colours[0])
        return filledSymbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: name)?.withSymbolConfiguration(look.applying(paint)) }
    }
}

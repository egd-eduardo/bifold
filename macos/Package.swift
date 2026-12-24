// swift-tools-version:5.9
import PackageDescription

let engine = "\(Context.packageDirectory)/../target/release/libbifold_ffi.a"

let package = Package(
    name: "Bifold",
    platforms: [.macOS(.v13)],
    targets: [
        .target(name: "CBifold"),
        .target(
            name: "BifoldUI", dependencies: ["CBifold"],
            linkerSettings: [.unsafeFlags([engine]), .linkedFramework("Quartz"), .linkedFramework("QuickLookUI")]),
        .executableTarget(name: "Bifold", dependencies: ["BifoldUI"]),
        .executableTarget(name: "UITest", dependencies: ["BifoldUI"]),
    ]
)

// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "ClaudeUsageTray",
    platforms: [.macOS(.v13)],
    targets: [
        // Pure logic (no AppKit): config, API parsing, local estimate, formatting.
        .target(name: "UsageCore", path: "Sources/UsageCore"),
        // Menu bar app (AppKit).
        .executableTarget(
            name: "ClaudeUsageTray",
            dependencies: ["UsageCore"],
            path: "Sources/ClaudeUsageTray"
        ),
        .testTarget(
            name: "UsageCoreTests",
            dependencies: ["UsageCore"],
            path: "Tests/UsageCoreTests"
        ),
    ]
)

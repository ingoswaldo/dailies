// swift-tools-version:5.10
// The Dailies macOS app: a SwiftUI shell around the Rust core (architecture §4.11).
// scripts/build-apple makes Frameworks/DailiesFFI.xcframework and
// Sources/DailiesBindings/dailies_ffi.swift first; then `swift build`, and `swift test`.
import PackageDescription

let package = Package(
    name: "Dailies",
    platforms: [.macOS(.v14)],
    dependencies: [
        // The terminal view the Agent tab shows a session's agent terminal in (AG-2).
        .package(url: "https://github.com/migueldeicaza/SwiftTerm", exact: "1.20.0"),
    ],
    targets: [
        .binaryTarget(name: "DailiesFFI", path: "Frameworks/DailiesFFI.xcframework"),
        // The generated bindings, kept apart so the app's own code doesn't mix with them.
        .target(name: "DailiesBindings", dependencies: ["DailiesFFI"]),
        .executableTarget(
            name: "Dailies",
            dependencies: ["DailiesBindings", .product(name: "SwiftTerm", package: "SwiftTerm")]
        ),
        .testTarget(name: "DailiesTests", dependencies: ["Dailies"]),
    ],
    swiftLanguageVersions: [.v5]
)

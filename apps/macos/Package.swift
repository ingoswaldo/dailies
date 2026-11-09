// swift-tools-version:5.10
// The Dailies macOS app: a SwiftUI shell around the Rust core (architecture §4.11).
// scripts/build-apple makes Frameworks/DailiesFFI.xcframework and
// Sources/DailiesBindings/dailies_ffi.swift first; then `swift build`.
import PackageDescription

let package = Package(
    name: "Dailies",
    platforms: [.macOS(.v14)],
    targets: [
        .binaryTarget(name: "DailiesFFI", path: "Frameworks/DailiesFFI.xcframework"),
        // The generated bindings, kept apart so the app's own code doesn't mix with them.
        .target(name: "DailiesBindings", dependencies: ["DailiesFFI"]),
        .executableTarget(name: "Dailies", dependencies: ["DailiesBindings"]),
    ],
    swiftLanguageVersions: [.v5]
)

// swift-tools-version:6.0
// The Dailies macOS app: a SwiftUI shell around the Rust core (architecture §4.11), one
// package split into layered modules (ADR-0012; where code goes: .ai/rules/macos-structure.md).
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
        // The design system: colours, controls and the logo. Knows nothing of the core.
        // Its resources are the logo files scripts/make-logo makes from design/logo/.
        .target(
            name: "DailiesDesign",
            resources: [.copy("Resources/AppIcon.icns"), .copy("Resources/mark.svg")]
        ),
        // The app state and every call to the core.
        .target(name: "DailiesModel", dependencies: ["DailiesBindings"]),
        // The screens, one folder per feature.
        .target(
            name: "DailiesUI",
            dependencies: [
                "DailiesModel", "DailiesDesign", "DailiesBindings",
                .product(name: "SwiftTerm", package: "SwiftTerm"),
            ]
        ),
        // The app: its scenes, and starting and shutting down the host.
        .executableTarget(
            name: "Dailies", dependencies: ["DailiesUI", "DailiesModel", "DailiesDesign", "DailiesBindings"]
        ),
        // The clean URLs agent (ADR-0014): what Dailies' LaunchAgent runs, relaying port 443
        // to the proxy. Its plist is Support/LaunchAgents/dev.dailies.clean-urls.plist.
        // launch(3) for the agent, which Swift's Darwin module doesn't expose.
        .systemLibrary(name: "CLaunch", path: "Sources/CLaunch"),
        .executableTarget(name: "DailiesCleanURLs", dependencies: ["CLaunch", "DailiesBindings"]),
        .testTarget(name: "DailiesDesignTests", dependencies: ["DailiesDesign"]),
        .testTarget(name: "DailiesModelTests", dependencies: ["DailiesModel", "DailiesBindings"]),
        .testTarget(name: "DailiesUITests", dependencies: ["DailiesUI", "DailiesBindings"]),
    ],
    swiftLanguageModes: [.v6]
)

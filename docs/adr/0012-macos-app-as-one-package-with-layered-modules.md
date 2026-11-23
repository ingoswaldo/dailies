# The macOS app is one Swift package with layered modules

`apps/macos` is a single Swift package and the only build definition the app has: no `.xcodeproj` is checked in. Its code is split into library targets by layer, each folder inside one by feature, with a thin executable on top:

| Target | Holds | May import |
|---|---|---|
| `DailiesBindings` | The UniFFI bindings `scripts/build-apple` generates. Never edited by hand. | `DailiesFFI` |
| `DailiesDesign` | The design system: `ColorToken`, the shared controls (button, field, box and card styles) and the logo (its mark and the app icon, which `scripts/make-logo` makes from `design/logo/`). Knows nothing of the core. | SwiftUI, AppKit |
| `DailiesModel` | `HostModel` and the app state it publishes: the snapshot, the selection, what a dialog is open for. | `DailiesBindings`, Foundation, Observation |
| `DailiesUI` | The screens, one folder per feature (`Window/`, `Sidebar/`, `Home/`, `Session/`, `NewSession/`, `AddProject/`, `Terminal/`, `MenuBar/`), and `Shared/` for views and helpers two or more features use. | `DailiesModel`, `DailiesDesign`, `DailiesBindings`, SwiftUI, AppKit, SwiftTerm |
| `Dailies` (executable) | `DailiesApp` and `AppDelegate`: the scenes, the commands, starting and shutting down the host. | everything above |

`DailiesModel` talks to the core through `DailiesCoreProtocol`, which UniFFI already generates beside `DailiesCore`, so tests give it a fake core instead of starting a host. Every target, the generated bindings included, builds in the Swift 6 language mode. The signed `.app` that NF-9 ships is assembled from the package's release build by a script (`scripts/bundle-macos`): its `Info.plist`, entitlements and the clean-URL helper live in `apps/macos/Support/`. A reader might expect an Xcode project; we chose a package because CI, the smoke test and agents already build the app with `swift build`, a package has no generated project file to merge, and the targets' imports enforce architecture principle 1 (the core holds the logic) where a folder convention would only ask for it.

## Considered Options

- **One executable target, folders by feature.** What the app started as. Rejected as it grows: nothing stops a view from calling the core directly or the design system from depending on the bindings, Xcode Previews don't run in an executable target, and the model can't be tested on its own.
- **A checked-in Xcode project with an app target depending on the package.** The usual setup for shipping a Mac app, with signing, entitlements and a helper target in the Xcode UI. Deferred, not rejected: the `.pbxproj` merges badly, and nothing the app needs yet (hardened runtime, notarization, an `SMAppService` daemon in `Contents/Library/LaunchDaemons`) requires Xcode. Revisit if bundling by script stops being enough, for example for an App Store build or a second platform target.
- **A project generator (XcodeGen, Tuist).** Rejected for now: another toolchain for what a package and one script do.
- **Folders by layer only** (`Views/`, `Models/`). Rejected: one feature's views, state and helpers end up spread over the tree, and a folder's name says nothing about what the app does.
- **A hand-written protocol for the core.** Rejected: `DailiesCoreProtocol` is generated from the same Rust API and can't drift from it.

## Consequences

- A new view goes into its feature's folder in `DailiesUI`; a control or colour two features share goes into `DailiesDesign`; app state goes into `DailiesModel`. `.ai/rules/macos-structure.md` is the checklist.
- `DailiesModel` never imports SwiftUI, AppKit or SwiftTerm. The agent terminals, which hold SwiftTerm views, are kept by `TerminalStore` in `DailiesUI/Terminal/`, not by `HostModel`, which only tells it when an agent starts.
- A fake core can't make the `Subscription` or `TerminalStream` UniFFI returns, so model tests start the model with `run(_:)`, which takes a core, and send it events through `handle(_:)`; subscribing stays in `start()`.
- What `ColourFamily` looks like (the core's family mapped to tokens) moves to `DailiesUI`, so `DailiesDesign` doesn't import the bindings.
- Moving to the Swift 6 language mode turns the concurrency of the FFI callbacks (`EventForwarder`, `TerminalForwarder`) into compile errors, not runtime races.
- `scripts/bundle-macos` and `apps/macos/Support/` come with the first signed build (M1); until then the app runs from `swift run` and keeps its `setActivationPolicy(.regular)` workaround.

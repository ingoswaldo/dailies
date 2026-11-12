---
name: swiftui-skills
description: >
  SwiftUI guidelines for the Dailies macOS app (apps/macos). Use when writing,
  reviewing, or refactoring SwiftUI or Swift UI code: state and `@Observable`
  data flow, view composition, layout, performance, lists, environment,
  focus, toolbars, animation, accessibility, macOS scenes, windows and views,
  and API migration.
  Invoke with /swiftui-skills.
license: MIT
metadata:
  author: AvdLee
  upstream: https://github.com/AvdLee/SwiftUI-Agent-Skill
  upstream-version: "5.3.0"
  trimmed-for: Dailies
---

# SwiftUI Best Practices (Dailies)

Taken from [SwiftUI-Agent-Skill](https://github.com/AvdLee/SwiftUI-Agent-Skill) v5.3.0 (`swiftui-expert-skill`), trimmed to what Dailies uses: dropped are the iPhone Duo, Swift Charts, WebKit, document-app, Liquid Glass, styled-text-editing and image-optimization references, and the Instruments trace workflows with their scripts. Add one back from upstream when the app needs it. Dailies is a macOS-only SwiftUI app, so treat iOS-only advice as not applicable.

## Dailies context

- The app lives in `apps/macos`: one Swift package targeting **macOS 14** in the **Swift 6 language mode**, split into `DailiesDesign`, `DailiesModel`, `DailiesUI` and a thin `Dailies` app target (ADR-0012). Where a file goes and what each target may import: `.ai/rules/macos-structure.md`. Gate anything newer than macOS 14 with `#available` and a fallback.
- It is a SwiftUI shell around the Rust core. Views reach the core only through `HostModel` (`DailiesModel`), which holds it as the generated `DailiesCoreProtocol`. Keep business logic in the core; views render state and send intents.
- `HostModel` is `@Observable`: views take it as `let`, or `@Bindable` when they need bindings. State only views need, such as the agent terminals (`TerminalStore`), is handed down with `.environment`.
- Use the design system instead of raw values: colours from `ColorToken` and the shared styles (`.primary`, `.secondary`, `.danger`, `.icon`, `.close`, `.field`, `fieldPicker()`, `fieldEditor()`, `box(_:)`, `card()`), all in `DailiesDesign`.
- AppKit bridging is already used where SwiftUI falls short (for example the SwiftTerm terminal view). Bridge only when needed.
- Every view file has a `#Preview` built from `PreviewData` and `HostModel(previewing:)`, with no running host.
- Verify the way CI does: `scripts/build-apple --debug`, then `swift build --package-path apps/macos` and `swift test --package-path apps/macos`.

## Operating Rules

- Treat each `View` type as an invalidation boundary: give it only the data it reads and keep frequently changing dependencies close to the smallest affected subtree
- Search `references/latest-apis.md` when writing, reviewing, or migrating API usage; look up only the APIs relevant to the task
- Replace hard-deprecated APIs with modern equivalents. During feature work, flag soft-deprecated APIs and leave them in place (see `references/soft-deprecation.md`)
- Prefer native SwiftUI APIs over UIKit/AppKit bridging unless bridging is necessary
- Focus on correctness and performance; do not enforce specific architectures (MVVM, VIPER, etc.)
- Encourage separating business logic from views for testability without mandating how
- Follow Apple's Human Interface Guidelines and API design patterns
- Don't adopt Liquid Glass: the app targets macOS 14
- Present performance optimizations as suggestions, not requirements
- Use `#available` gating with sensible fallbacks for version-specific APIs
- For layout and rendering inputs, read the value nearest the SwiftUI view that consumes it; do not substitute process-global screen state

## Task Workflow

### Review existing SwiftUI code
- Read the code under review and identify which topics apply
- Flag deprecated APIs (compare against `references/latest-apis.md`); replace hard-deprecated APIs, and flag soft-deprecated APIs without rewriting them unless the user asked to migrate
- Run the Topic Router below for each relevant topic
- Validate `#available` gating and fallback paths for version-specific features
- For broad codebase reviews, first identify smaller focus areas and present them one at a time; if the user requests a whole-codebase review, divide it into a TODO list

### Improve existing SwiftUI code
- Audit current implementation against the Topic Router topics
- Replace hard-deprecated APIs with modern equivalents from `references/latest-apis.md`; flag soft-deprecated APIs and do not rewrite them during feature work
- Refactor hot paths to reduce unnecessary state updates
- Extract complex view bodies into separate subviews

### Implement new SwiftUI feature
- Design data flow first: identify owned vs injected state
- Structure views for optimal diffing (extract subviews early)
- Apply correct animation patterns (implicit vs explicit, transitions)
- Use `Button` for all tappable elements; add accessibility grouping and labels
- Gate version-specific APIs with `#available` and provide fallbacks

### Topic Router

Consult the reference file for each topic relevant to the current task:

| Topic | Reference |
|-------|-----------|
| State management | `references/state-management.md` |
| Environment and `@Entry`, including "Storing a closure/class type in '@Entry var'" warnings | `references/environment-patterns.md` |
| View composition | `references/view-structure.md` |
| View modifiers and identity | `references/modifier-patterns.md` |
| Performance | `references/performance-patterns.md` |
| Lists and ForEach | `references/list-patterns.md` |
| Resizable layout, safe areas, two-column reflow, foldable grids, arrangements, and reserved regions | `references/layout-best-practices.md` |
| Sheets, navigation, `NavigationSplitView` on large displays, and tab bar/sidebar (`sidebarAdaptable`) | `references/sheet-navigation-patterns.md` |
| ScrollView, scroll position, and scroll geometry | `references/scroll-patterns.md` |
| Focus management | `references/focus-patterns.md` |
| Animations (basics) | `references/animation-basics.md` |
| Animations (transitions) | `references/animation-transitions.md` |
| Animations (advanced) | `references/animation-advanced.md` |
| Accessibility | `references/accessibility-patterns.md` |
| Toolbars | `references/toolbar-patterns.md` |
| macOS scenes | `references/macos-scenes.md` |
| macOS window styling | `references/macos-window-styling.md` |
| macOS views | `references/macos-views.md` |
| Text patterns | `references/text-patterns.md` |
| Localization | `references/localization.md` |
| Deprecated API lookup | `references/latest-apis.md` |
| Handling soft-deprecated APIs | `references/soft-deprecation.md` |
| Previews | `references/previews.md` |

## Correctness Checklist

These are hard rules -- violations are always bugs:

- [ ] `@State` properties are `private`
- [ ] `@Binding` only where a child modifies parent state
- [ ] Changing parent-owned inputs are not stored as `@State`/`@StateObject`; intentional state seeds are documented as one-time
- [ ] `@StateObject` for view-owned objects; `@ObservedObject` for injected
- [ ] iOS 17+: `@State` with `@Observable`; `@Bindable` for injected observables needing bindings
- [ ] `ForEach` uses stable identity (never `.indices`/`\.offset`; id outlives the view and isn't derived from mutable content)
- [ ] Constant number of views per `ForEach` element; `List` rows are unary
- [ ] No closures stored in custom `@Environment`/`@FocusedValue` keys
- [ ] Custom `@Entry` default values are stable (no `Model()`/`Date()`/`UUID()` expressions)
- [ ] SwiftUI display scale comes from `@Environment(\.displayScale)`, not global screen state
- [ ] Safe-area content does not double-apply `GeometryProxy.safeAreaInsets`
- [ ] `.animation(_:value:)` always includes the `value` parameter
- [ ] `@FocusState` properties are `private`
- [ ] No redundant `@FocusState` writes inside tap gesture handlers on `.focusable()` views
- [ ] Version-specific APIs are gated with `#available` and have sensible fallbacks
- [ ] Previews use self-contained mock data; no dependency on live services or network

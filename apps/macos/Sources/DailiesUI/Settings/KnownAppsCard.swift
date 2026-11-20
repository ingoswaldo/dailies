import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The card Settings › Browser and Settings › General share: the section's title, then its
/// content once the core has said which browsers and editors there are. Read again when
/// the section appears, which reruns detection; never by polling.
struct KnownAppsCard<Content: View>: View {
    let model: HostModel
    let title: String
    @ViewBuilder let content: (KnownApps) -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(title)
                .font(.system(size: 15, weight: .semibold))
                .accessibilityAddTraits(.isHeader)
            switch model.knownApps {
            case .loading:
                ProgressView()
                    .controlSize(.small)
                    .frame(maxWidth: .infinity)
            case .failed(let why):
                ProblemBox(text: why)
            case .loaded(let apps):
                content(apps)
            }
        }
        .padding(22)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        // Runs when the section appears, and again once the host has started.
        .task(id: model.isStarting) { await model.loadKnownApps() }
    }
}

/// A picker of one known app, or the default when its key is `nil`, that saves as soon as
/// it changes. The core is the only validator: what it refuses shows under the picker.
struct KnownAppPicker: View {
    let label: String
    /// The chosen app's key; `nil` for the default.
    let chosen: String?
    /// The options in order, the default first.
    let options: [KnownAppOption]
    let save: (String?) async throws -> Void
    @State private var problem: String?

    var body: some View {
        Field(label: label, problem: problem) {
            Picker(label, selection: selection) {
                ForEach(options) { option in
                    Text(option.title).tag(option.key)
                }
            }
            .fieldPicker()
        }
        .frame(maxWidth: 480, alignment: .leading)
    }

    private var selection: Binding<String?> {
        Binding(
            get: { chosen },
            set: { key in
                guard key != chosen else { return }
                Task {
                    do {
                        try await save(key)
                        problem = nil
                    } catch {
                        problem = message(of: error)
                    }
                }
            })
    }
}

/// One option of a `KnownAppPicker`: a known app's key, or `nil` for the default, and what
/// it reads.
struct KnownAppOption: Identifiable {
    let key: String?
    let title: String

    var id: String? { key }
}

#Preview("Known app picker") {
    KnownAppPicker(
        label: "Open sessions in", chosen: "firefox",
        options: [
            KnownAppOption(key: nil, title: "System default"),
            KnownAppOption(key: "chrome", title: "Google Chrome"),
            KnownAppOption(key: "firefox", title: "Firefox"),
        ],
        save: { _ in }
    )
    .padding(24)
    .frame(width: 600)
    .background(Color(.surfacePanel))
}

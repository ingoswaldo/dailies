import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Settings › General (prototype screen 12, RV-3): the editor files and checkouts open in.
/// First detected first, with the editor it opens in on this Mac now, then each detected
/// editor in the core's order, and the chosen one even when it is no longer detected.
struct GeneralSection: View {
    let model: HostModel

    var body: some View {
        KnownAppsCard(model: model, title: "General") { apps in
            KnownAppPicker(
                label: "Open files in",
                chosen: apps.settings.editor?.key,
                options: [KnownAppOption(key: nil, title: firstDetected(apps.settings))]
                    + apps.editorChoices.map { KnownAppOption(key: $0.key, title: $0.title) },
                save: model.setEditor)
        }
    }

    /// "First detected (PhpStorm)", or "First detected — none found".
    private func firstDetected(_ settings: DailiesBindings.SettingsView) -> String {
        if let editor = settings.firstDetectedEditor {
            "First detected (\(editor.name))"
        } else {
            "First detected — none found"
        }
    }
}

extension EditorView {
    /// Its name, or "Zed — not found" once it is no longer detected.
    fileprivate var title: String {
        detected ? name : "\(name) — not found"
    }
}

#Preview("General") {
    GeneralSection(model: PreviewData.model(knownApps: .loaded(PreviewData.knownApps)))
        .padding(24)
        .frame(width: 900)
}

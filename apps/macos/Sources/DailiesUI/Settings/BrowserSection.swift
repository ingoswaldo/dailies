import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Settings › Browser (prototype screen 12, EN-7): the browser sessions open in. System
/// default first, then each detected browser in the core's order, and the chosen one even
/// when it is no longer detected.
struct BrowserSection: View {
    let model: HostModel

    var body: some View {
        KnownAppsCard(model: model, title: "Browser") { apps in
            KnownAppPicker(
                label: "Open sessions in",
                chosen: apps.settings.browser?.key,
                options: [KnownAppOption(key: nil, title: "System default")]
                    + apps.browserChoices.map { KnownAppOption(key: $0.key, title: $0.title) },
                save: model.setBrowser)
        }
    }
}

extension BrowserView {
    /// Its name, with what keeps it from opening session URLs: "Safari — needs clean URLs",
    /// or "Arc — not found".
    fileprivate var title: String {
        var title = name
        if needsCleanUrls { title += " — needs clean URLs" }
        if !detected { title += " — not found" }
        return title
    }
}

#Preview("Browser") {
    BrowserSection(model: PreviewData.model(knownApps: .loaded(PreviewData.knownApps)))
        .padding(24)
        .frame(width: 900)
}

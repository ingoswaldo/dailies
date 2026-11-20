import DailiesDesign
import SwiftUI

/// The prototype's open-in-browser icon on a row: a square icon button, or a small bare
/// icon where the row is too short for one, as in the sidebar. Opening leaves Dailies as it
/// is; what the core refuses shows in the main window's alert.
struct OpenInBrowserButton: View {
    /// The URL it opens, for its help and its accessibility label.
    let url: String
    var isCompact = false
    let open: () async -> Void

    var body: some View {
        let help = "Open \(withoutScheme(url)) in the browser"
        let button = Button {
            Task { await open() }
        } label: {
            Label(help, systemImage: "arrow.up.forward.square")
        }
        .help(help)
        if isCompact {
            button
                .labelStyle(.iconOnly)
                .font(.system(size: 12))
                .foregroundStyle(Color(.textMuted))
                .buttonStyle(.plain)
                .frame(width: 20, height: 20)
                .contentShape(Rectangle())
        } else {
            button.buttonStyle(.icon)
        }
    }
}

#Preview("Open in browser") {
    HStack(spacing: 16) {
        OpenInBrowserButton(url: "https://shop.test") {}
        OpenInBrowserButton(url: "https://shop.test", isCompact: true) {}
    }
    .padding(24)
    .background(Color(.surfacePanel))
}

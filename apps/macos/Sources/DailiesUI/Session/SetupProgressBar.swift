import DailiesBindings
import DailiesDesign
import SwiftUI

/// A worktree session's setup while it runs (SE-10): an info bar under the tab bar, as a
/// single session's, with a small spinner. Its text wraps without `fixedSize`, as
/// `SetupBanner`'s does.
struct SetupProgressBar: View {
    let session: SessionView

    var body: some View {
        HStack(spacing: 10) {
            ProgressView()
                .controlSize(.small)
                .accessibilityLabel("Setting up")
            Text(text)
        }
        .infoBar()
    }

    private var text: String {
        let agent = session.agent.map { " \($0.name) starts once it's ready." } ?? ""
        return "Setting up the environment: files, dependencies, database and processes.\(agent)"
    }
}

#Preview("Setting up") {
    var session = PreviewData.session
    session.status = .creating
    return SetupProgressBar(session: session)
        .frame(width: 700)
        .background(Color(.surfaceApp))
}

import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Why a worktree session's setup failed (SE-10), in an error box: a failed session whose
/// agent never started can start it anyway. A setup that still runs shows in
/// `SetupProgressBar` instead.
///
/// Its text wraps without `fixedSize`: the window measures the session screen at zero width,
/// where text kept at its full height stands a character a line and pushes the whole screen
/// out of the window (`SessionDetailLayoutTests`).
struct SetupBanner: View {
    let model: HostModel
    let session: SessionView
    @State private var problem: String?

    var body: some View {
        if session.status == .failed {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Setup failed").fontWeight(.semibold)
                    if let message = session.problem {
                        Text(message)
                            .font(.system(size: 12, design: .monospaced))
                            .textSelection(.enabled)
                    }
                    if let problem {
                        Text(problem).textSelection(.enabled)
                    }
                }
                Spacer(minLength: 0)
                if let agent = session.agent, case .notStarted = agent.run {
                    Button("Start agent anyway") { startAnyway() }
                        .buttonStyle(.secondary)
                        .controlSize(.small)
                }
            }
            .font(.system(size: 13))
            .lineSpacing(2)
            .padding(.vertical, 10)
            .padding(.horizontal, 14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.error)
        }
    }

    private func startAnyway() {
        Task {
            do {
                try await model.startAgent(session)
                problem = nil
            } catch {
                problem = message(of: error)
            }
        }
    }
}

#Preview("Setup failed") {
    SetupBanner(model: PreviewData.model(), session: PreviewData.failedSession)
        .padding()
        .frame(width: 600)
        .background(Color(.surfaceApp))
}

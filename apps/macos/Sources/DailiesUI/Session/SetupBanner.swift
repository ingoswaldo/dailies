import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// A worktree session's setup while it runs, or why it failed (SE-10): a failed session
/// whose agent never started can start it anyway.
struct SetupBanner: View {
    let model: HostModel
    let session: SessionView
    @State private var problem: String?

    var body: some View {
        switch session.status {
        case .creating:
            HStack(spacing: 10) {
                ProgressView().controlSize(.small)
                Text(creatingText)
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        case .failed:
            VStack(alignment: .leading, spacing: 8) {
                Text("Setup failed").font(.headline).foregroundStyle(Color(.signalDanger))
                if let message = session.problem {
                    Text(message).font(.callout.monospaced()).textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let agent = session.agent, case .notStarted = agent.run {
                    Button("Start agent anyway") { startAnyway() }
                        .buttonStyle(.secondary)
                        .controlSize(.small)
                }
                if let problem {
                    Text(problem).foregroundStyle(Color(.signalDanger)).textSelection(.enabled)
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.error)
        default:
            EmptyView()
        }
    }

    private var creatingText: String {
        let agent = session.agent.map { " \($0.name) starts once it's ready." } ?? ""
        return "Setting up the environment: files, dependencies, database and processes.\(agent)"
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
}

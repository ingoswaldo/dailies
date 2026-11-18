import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Stop… for a worktree session: what stops, and what is kept, before it stops. Stopping
/// deletes nothing, but its agent's terminal output is lost, so it always asks.
struct StopDialog: View {
    let model: HostModel
    let session: SessionView
    @Environment(\.dismiss) private var dismiss
    @State private var isStopping = false
    @State private var problem: String?

    var body: some View {
        ConfirmationSheet(
            title: "Stop \(session.name)?", confirmTitle: "Stop", isDestructive: false, isRunning: isStopping,
            problem: problem, confirm: stop
        ) {
            Text("This stops:")
                .foregroundStyle(Color(.textMuted))
            VStack(alignment: .leading, spacing: 8) {
                if session.hasAgentRunning, let agent = session.agent {
                    ConfirmationLine(
                        systemImage: "terminal",
                        text: Text("Its agent, \(agent.name), and its terminal output is lost"))
                }
                ConfirmationLine(systemImage: "gearshape.2", text: processes)
                if let url = session.url {
                    ConfirmationLine(
                        systemImage: "lock",
                        text: Text("Its session URL \(Text(withoutScheme(url)).monospaced()), which stops answering"))
                }
            }
            Text(
                "The worktree, branch and session database are kept. Start brings the environment back; the agent starts from its Agent tab."
            )
            .foregroundStyle(Color(.textMuted))
            .fixedSize(horizontal: false, vertical: true)
        }
    }

    /// `Its processes: server, vite, queue`.
    private var processes: Text {
        let names = session.processes.map(\.name)
        guard !names.isEmpty else { return Text("Its processes") }
        return Text("Its processes: \(Text(names.joined(separator: ", ")).monospaced())")
    }

    private func stop() {
        isStopping = true
        problem = nil
        Task {
            defer { isStopping = false }
            do {
                try await model.stopSession(session.reference)
                dismiss()
            } catch {
                problem = message(of: error)
            }
        }
    }
}

#Preview("Stop") {
    StopDialog(model: PreviewData.model(), session: PreviewData.session)
        .padding(24)
        .background(Color(.surfaceBackdrop))
}

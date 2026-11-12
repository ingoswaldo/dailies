import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The session's agent terminal (AG-2): the agent's own interface, with Start and Stop, under
/// the agent's state (AG-5).
struct AgentTab: View {
    let model: HostModel
    let session: SessionView
    @Environment(TerminalStore.self) private var terminals
    @State private var problem: String?
    /// The session's agent terminal, once the store has made it.
    @State private var terminal: AgentTerminal?

    var body: some View {
        if let agent = session.agent {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("\(agent.name) · \(session.worktree ?? "in the main checkout")")
                        .font(.headline)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if let state = agent.state {
                        Text(state.label)
                            .font(.subheadline)
                            .foregroundStyle(Color(state.state == .error ? .signalDanger : .textMuted))
                    }
                    Spacer()
                    if case .running = agent.run {
                        Button("Stop agent") { act { try await model.stopAgent(session) } }
                            .buttonStyle(.danger)
                    } else {
                        Text(agent.run.notice).foregroundStyle(Color(.textMuted))
                        Button("Start agent") { act { try await model.startAgent(session) } }
                            .buttonStyle(.primary)
                    }
                }
                if let problem {
                    Text(problem).foregroundStyle(Color(.signalDanger)).textSelection(.enabled)
                }
                if let terminal {
                    TerminalHost(terminal: terminal)
                }
            }
            // Out of `body`: making a terminal changes the store and attaches it.
            .task(id: session.reference) { terminal = terminals.terminal(for: session.reference) }
        } else {
            Text("This session has no agent.").foregroundStyle(Color(.textMuted))
        }
    }

    private func act(_ action: @escaping () async throws -> Void) {
        Task {
            do {
                try await action()
                problem = nil
            } catch {
                problem = String(describing: error)
            }
        }
    }
}

#Preview("Agent tab") {
    let model = PreviewData.model()
    AgentTab(model: model, session: PreviewData.session)
        .environment(TerminalStore(model: model))
        .padding()
        .frame(width: 800, height: 500)
}

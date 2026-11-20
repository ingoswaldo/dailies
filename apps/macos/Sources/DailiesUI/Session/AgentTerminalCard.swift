import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The session's agent terminal (AG-2) in a card (the prototype's `.term`): a head with the
/// agent, where it works, where its state comes from (AG-5) and Start, Resume (AG-7) or
/// Stop, over the agent's own interface. An agent that exited with an error also offers
/// Start new conversation, as a resume that fails exits that way.
struct AgentTerminalCard: View {
    let model: HostModel
    let session: SessionView
    let agent: SessionAgentView
    @Environment(TerminalStore.self) private var terminals
    @State private var problem: String?
    /// The session's agent terminal, once the store has made it.
    @State private var terminal: SessionTerminal?

    var body: some View {
        VStack(spacing: 0) {
            head
            if let problem = problem ?? model.newConversationProblem(of: session.reference) {
                Text(problem)
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.signalDanger))
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.vertical, 8)
                    .padding(.horizontal, 14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .edgeBorder(.bottom, .lineTerminal)
            }
            Group {
                if let terminal {
                    TerminalHost(terminal: terminal)
                } else {
                    Color.clear
                }
            }
            .padding(EdgeInsets(top: 14, leading: 18, bottom: 14, trailing: 18))
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .terminalCard()
        // Out of `body`: making a terminal changes the store and attaches it.
        .task(id: session.reference) { terminal = terminals.terminal(for: session.reference, kind: .agent) }
    }

    private var head: some View {
        HStack(spacing: 8) {
            Image(systemName: "terminal").accessibilityHidden(true)
            Text("\(agent.name) · \(Text(tilde(workingDirectory)).monospaced())")
                .lineLimit(1)
                .truncationMode(.middle)
            Spacer(minLength: 8)
            // Narrowing, the note gives way first, then the path; the run and its button never.
            if let source = agent.state?.source {
                Text(source.note).lineLimit(1).layoutPriority(-1)
            }
            Group {
                if case .running = agent.run {
                    Button("Stop agent") { act { try await model.stopAgent(session) } }
                        .buttonStyle(.danger)
                } else {
                    Text(agent.run.notice(of: .agent))
                    if agent.state?.state == .error, model.canStartNewConversation(for: session) {
                        Button("Start new conversation") {
                            problem = nil
                            Task { await model.startNewConversation(session) }
                        }
                        .buttonStyle(.secondary)
                    }
                    Button(agent.resumes ? "Resume agent" : "Start agent") {
                        act { try await model.startAgent(session) }
                    }
                    .buttonStyle(.primary)
                }
            }
            .fixedSize()
        }
        .controlSize(.small)
        .font(.system(size: 12))
        .foregroundStyle(Color(.textMuted))
        .padding(.vertical, 10)
        .padding(.horizontal, 14)
        .edgeBorder(.bottom, .lineTerminal)
    }

    /// Where the agent works: the session's worktree, or the main checkout for a single
    /// session.
    private var workingDirectory: String {
        session.worktree ?? session.mainCheckout ?? ""
    }

    private func act(_ action: @escaping () async throws -> Void) {
        Task {
            do {
                try await action()
                problem = nil
            } catch {
                problem = message(of: error)
            }
        }
    }
}

extension StateSourceView {
    /// Where the Agent tab says the agent's state comes from.
    fileprivate var note: String {
        switch self {
        case .hooks: "Agent state from its hooks"
        case .guess: "Agent state guessed from output"
        }
    }
}

#Preview("Agent terminal card") {
    let model = PreviewData.model()
    AgentTerminalCard(model: model, session: PreviewData.session, agent: PreviewData.session.agent!)
        .environment(TerminalStore(model: model))
        .padding(24)
        .frame(width: 800, height: 500)
        .background(Color(.surfaceApp))
}

#Preview("Agent exited") {
    let model = PreviewData.model()
    var session = PreviewData.session
    session.agent?.run = .exited(code: 1, status: "exit status: 1")
    session.agent?.state = SourcedStateView(state: .error, source: .guess)
    session.agent?.canStartNewConversation = true
    return AgentTerminalCard(model: model, session: session, agent: session.agent!)
        .environment(TerminalStore(model: model))
        .padding(24)
        .frame(width: 800, height: 500)
        .background(Color(.surfaceApp))
}

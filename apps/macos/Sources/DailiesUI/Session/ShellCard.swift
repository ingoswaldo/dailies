import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The session shell (TN-1) in a card under the agent's terminal (prototype screens 02 and
/// 06): a Shell head with New shell, over the shell's terminal. The first time a session's
/// Agent tab shows, its shell starts; once it exits, its output stays with how it exited,
/// until New shell starts a fresh one. When the core refuses to start it, the card shows
/// why instead of a terminal.
struct ShellCard: View {
    let model: HostModel
    let session: SessionView
    @Environment(TerminalStore.self) private var terminals
    /// Why the core refused to start the shell, or New shell failed.
    @State private var problem: String?
    /// The session's shell terminal, once the store has made it.
    @State private var terminal: SessionTerminal?
    @State private var isConfirmingNewShell = false

    var body: some View {
        VStack(spacing: 0) {
            head
            Group {
                if let problem {
                    Text(problem)
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.signalDanger))
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                } else if let terminal {
                    TerminalHost(terminal: terminal, takesFocus: false)
                } else {
                    Color.clear
                }
            }
            .padding(EdgeInsets(top: 12, leading: 18, bottom: 12, trailing: 18))
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .terminalCard()
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Shell")
        // Again when the status changes, so a shell refused while the session was being set
        // up starts once it is set up.
        .task(id: StartKey(session: session.reference, status: session.status)) { await start() }
        .sheet(isPresented: $isConfirmingNewShell) {
            ConfirmationSheet(
                title: "End the running shell and start a new one?", confirmTitle: "New shell",
                isDestructive: true, confirm: { try await model.newShell(of: session.reference) }
            ) {
                ConfirmationLine(systemImage: "terminal", text: Text("Its output will be lost."))
            }
        }
    }

    private var head: some View {
        HStack(spacing: 8) {
            Image(systemName: "terminal").accessibilityHidden(true)
            Text("Shell")
            Spacer(minLength: 8)
            if case .exited = session.shell {
                Text(session.shell.notice(of: .shell)).lineLimit(1).layoutPriority(-1)
            }
            Button("New shell", action: newShell)
                .buttonStyle(.secondary)
                .fixedSize()
        }
        .controlSize(.small)
        .font(.system(size: 12))
        .foregroundStyle(Color(.textMuted))
        .padding(.vertical, 10)
        .padding(.horizontal, 14)
        .edgeBorder(.bottom, .lineTerminal)
    }

    /// Makes the terminal, then starts the shell if this is the first time in this host run.
    private func start() async {
        terminal = terminals.terminal(for: session.reference, kind: .shell)
        do {
            try await terminals.startShellOnce(of: session.reference)
            problem = nil
        } catch {
            problem = message(of: error)
        }
    }

    /// Asks first while the shell runs, as its output would be lost.
    private func newShell() {
        if session.shell.isRunning {
            isConfirmingNewShell = true
            return
        }
        Task {
            do {
                try await model.newShell(of: session.reference)
                problem = nil
            } catch {
                problem = message(of: error)
            }
        }
    }

    /// What starting the shell depends on.
    private struct StartKey: Equatable {
        let session: String
        let status: SessionStatus?
    }
}

#Preview("Shell") {
    let model = PreviewData.model()
    ShellCard(model: model, session: PreviewData.session)
        .environment(TerminalStore(model: model))
        .padding(24)
        .frame(width: 800, height: 260)
        .background(Color(.surfaceApp))
}

#Preview("Shell exited") {
    let model = PreviewData.model()
    var session = PreviewData.session
    session.shell = .exited(code: 0, status: "exit code 0")
    return ShellCard(model: model, session: session)
        .environment(TerminalStore(model: model))
        .padding(24)
        .frame(width: 800, height: 260)
        .background(Color(.surfaceApp))
}

import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The session shell (TN-1) in a card under the agent's terminal, once its panel is
/// expanded: a Shell head with a button that collapses it, over the shell's terminal. The
/// first time the card shows in a host run, its shell starts; once it exits, its output
/// stays with how it exited, and New shell starts a fresh one. A running shell offers no
/// New shell: it is the one to use. When the core refuses to start it, the card shows why
/// instead of a terminal.
struct ShellCard: View {
    let model: HostModel
    let session: SessionView
    /// Collapses the panel; the shell keeps running.
    let collapse: () -> Void
    @Environment(TerminalStore.self) private var terminals
    /// Why the core refused to start the shell, or New shell failed.
    @State private var problem: String?
    /// The session's shell terminal, once the store has made it.
    @State private var terminal: SessionTerminal?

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
    }

    private var head: some View {
        HStack(spacing: 8) {
            Image(systemName: "terminal").accessibilityHidden(true)
            Text("Shell")
            Spacer(minLength: 8)
            if case .exited = session.shell {
                Text(session.shell.notice(of: .shell)).lineLimit(1).layoutPriority(-1)
            }
            // Only once the shell isn't running: a running shell is the one to use.
            if !session.shell.isRunning {
                Button("New shell", action: newShell)
                    .buttonStyle(.secondary)
                    .fixedSize()
            }
            Button(action: collapse) { Image(systemName: "chevron.down") }
                .buttonStyle(.icon)
                .keyboardShortcut("`", modifiers: .control)
                .help("Hide the shell (⌃`)")
                .accessibilityLabel("Hide the shell")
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

    private func newShell() {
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
    ShellCard(model: model, session: PreviewData.session, collapse: {})
        .environment(TerminalStore(model: model))
        .padding(24)
        .frame(width: 800, height: 260)
        .background(Color(.surfaceApp))
}

#Preview("Shell exited") {
    let model = PreviewData.model()
    var session = PreviewData.session
    session.shell = .exited(code: 0, status: "exit code 0")
    return ShellCard(model: model, session: session, collapse: {})
        .environment(TerminalStore(model: model))
        .padding(24)
        .frame(width: 800, height: 260)
        .background(Color(.surfaceApp))
}

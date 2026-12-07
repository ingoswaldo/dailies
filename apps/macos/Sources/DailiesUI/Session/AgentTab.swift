import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The Agent tab (prototype screens 02 and 06): the agent's terminal card, which takes the
/// height left, over the session shell, and, for a worktree session, its summary beside
/// them, wrapping under them on a narrow window. The shell starts as a one-line bar, so it
/// takes no room from the agent; expanding it (the bar, or ⌃`) shows its panel and, the
/// first time, starts it. When the columns need more height than the window has, the tab
/// scrolls.
struct AgentTab: View {
    let model: HostModel
    let session: SessionView
    @Environment(TerminalStore.self) private var terminals

    var body: some View {
        GeometryReader { proxy in
            ScrollView(.vertical) {
                SplitColumns(spacing: 20, mainMinWidth: 480, sideWidth: 280, sideMinWidth: 260, mainMinHeight: 300) {
                    VStack(spacing: 12) {
                        Group {
                            if let agent = session.agent {
                                AgentTerminalCard(model: model, session: session, agent: agent)
                            } else {
                                NoAgentCard()
                            }
                        }
                        .frame(minHeight: 240)
                        .accessibilityElement(children: .contain)
                        .accessibilityLabel("Agent")
                        if isShellExpanded {
                            ShellCard(model: model, session: session) { setShellExpanded(false) }
                                .frame(height: 220)
                        } else {
                            ShellBar(shell: session.shell) { setShellExpanded(true) }
                        }
                    }
                    if session.mode == .worktree {
                        SessionSummary(session: session)
                    }
                }
                .frame(minHeight: proxy.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
    }

    private var isShellExpanded: Bool { terminals.isShellExpanded(of: session.reference) }

    private func setShellExpanded(_ isExpanded: Bool) {
        terminals.setShellExpanded(isExpanded, of: session.reference)
    }
}

/// The session shell, collapsed: one line that says whether it runs, and expands it.
private struct ShellBar: View {
    let shell: TerminalRunView
    let expand: () -> Void

    var body: some View {
        Button(action: expand) {
            HStack(spacing: 8) {
                Image(systemName: "chevron.right").accessibilityHidden(true)
                Image(systemName: "terminal").accessibilityHidden(true)
                Text("Shell")
                Text("·").accessibilityHidden(true)
                Text(shell.state)
                    .foregroundStyle(Color(shell.isRunning ? .signalSuccess : .textMuted))
                Spacer(minLength: 8)
                Text("⌃`")
                    .foregroundStyle(Color(.textFaint))
                    .accessibilityHidden(true)
            }
            .font(.system(size: 12))
            .foregroundStyle(Color(.textMuted))
            .padding(.vertical, 9)
            .padding(.horizontal, 14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .terminalCard()
        .keyboardShortcut("`", modifiers: .control)
        .help("Show the shell (⌃`)")
        .accessibilityLabel("Show the shell")
    }
}

/// Where the agent's terminal would be, for a worktree session made without one.
private struct NoAgentCard: View {
    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: "terminal")
                .font(.system(size: 20))
                .foregroundStyle(Color(.textFaint))
                .accessibilityHidden(true)
            Text("This session has no agent.")
                .font(.system(size: 13))
                .foregroundStyle(Color(.textMuted))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .terminalCard()
    }
}

#Preview("Worktree session") {
    let model = PreviewData.model()
    AgentTab(model: model, session: PreviewData.session)
        .environment(TerminalStore(model: model))
        .padding(EdgeInsets(top: 20, leading: 24, bottom: 24, trailing: 24))
        .frame(width: 1000, height: 560)
        .background(Color(.surfaceApp))
}

#Preview("Narrow window") {
    let model = PreviewData.model()
    AgentTab(model: model, session: PreviewData.session)
        .environment(TerminalStore(model: model))
        .padding(EdgeInsets(top: 20, leading: 24, bottom: 24, trailing: 24))
        .frame(width: 640, height: 700)
        .background(Color(.surfaceApp))
}

#Preview("Shell expanded") {
    let model = PreviewData.model()
    let terminals = TerminalStore(model: model)
    terminals.setShellExpanded(true, of: PreviewData.session.reference)
    return AgentTab(model: model, session: PreviewData.session)
        .environment(terminals)
        .padding(EdgeInsets(top: 20, leading: 24, bottom: 24, trailing: 24))
        .frame(width: 1000, height: 560)
        .background(Color(.surfaceApp))
}

#Preview("No agent") {
    var session = PreviewData.session
    session.agent = nil
    let model = PreviewData.model()
    return AgentTab(model: model, session: session)
        .environment(TerminalStore(model: model))
        .padding(EdgeInsets(top: 20, leading: 24, bottom: 24, trailing: 24))
        .frame(width: 1000, height: 560)
        .background(Color(.surfaceApp))
}

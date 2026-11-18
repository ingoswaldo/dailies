import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The Agent tab (prototype screens 02 and 06): an Agent | Shell strip over one terminal
/// card, the agent's or the session shell's, which takes all the height left, and, for a
/// worktree session, its summary beside it, wrapping under it on a narrow window. The
/// shell stays out of the agent's way until it is picked, and starts the first time it is.
/// When the columns need more height than the window has, the tab scrolls.
struct AgentTab: View {
    let model: HostModel
    let session: SessionView
    @Environment(TerminalStore.self) private var terminals

    var body: some View {
        GeometryReader { proxy in
            ScrollView(.vertical) {
                SplitColumns(spacing: 20, mainMinWidth: 480, sideWidth: 280, sideMinWidth: 260, mainMinHeight: 280) {
                    VStack(alignment: .leading, spacing: 10) {
                        TerminalTabs(session: session, shown: shown) { terminals.show($0, of: session.reference) }
                        Group {
                            switch shown {
                            case .agent:
                                if let agent = session.agent {
                                    AgentTerminalCard(model: model, session: session, agent: agent)
                                } else {
                                    NoAgentCard()
                                }
                            case .shell:
                                ShellCard(model: model, session: session)
                            }
                        }
                        .frame(minHeight: 240)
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

    private var shown: TerminalKind { terminals.shownTerminal(of: session.reference) }
}

/// Agent | Shell: which of the session's terminals the tab shows. The Shell tab says when
/// the shell runs, as it keeps running while the agent's shows. ⌃` switches between them.
private struct TerminalTabs: View {
    let session: SessionView
    let shown: TerminalKind
    let show: (TerminalKind) -> Void

    var body: some View {
        HStack(spacing: 4) {
            tab(.agent, "Agent", systemImage: "sparkles")
            tab(.shell, "Shell", systemImage: "terminal", note: session.shell.isRunning ? "running" : nil)
            Spacer()
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Terminals")
    }

    private func tab(
        _ kind: TerminalKind, _ title: String, systemImage: String, note: String? = nil
    ) -> some View {
        let isShown = shown == kind
        return Button { show(kind) } label: {
            HStack(spacing: 6) {
                Image(systemName: systemImage).accessibilityHidden(true)
                Text(title)
                if let note {
                    Text(note)
                        .font(.system(size: 10))
                        .foregroundStyle(Color(.signalSuccess))
                }
            }
            .font(.system(size: 12, weight: isShown ? .semibold : .regular))
            .foregroundStyle(Color(isShown ? .textPrimary : .textMuted))
            .padding(.vertical, 6)
            .padding(.horizontal, 12)
            .background(isShown ? Color(.surfaceSelected) : .clear, in: Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isShown ? .isSelected : [])
        // The tab not shown takes ⌃`, so it switches back and forth.
        .keyboardShortcut(isShown ? nil : KeyboardShortcut("`", modifiers: .control))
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

#Preview("Shell shown") {
    let model = PreviewData.model()
    let terminals = TerminalStore(model: model)
    terminals.show(.shell, of: PreviewData.session.reference)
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

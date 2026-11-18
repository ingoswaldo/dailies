import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The Agent tab (prototype screens 02 and 06): the agent's terminal card over the session
/// shell's and, for a worktree session, its summary beside them, wrapping under them on a
/// narrow window. The agent's terminal fills the height left; when the columns need more,
/// the tab scrolls.
struct AgentTab: View {
    let model: HostModel
    let session: SessionView

    var body: some View {
        GeometryReader { proxy in
            ScrollView(.vertical) {
                SplitColumns(spacing: 20, mainMinWidth: 480, sideWidth: 280, sideMinWidth: 260, mainMinHeight: 480) {
                    VStack(spacing: 20) {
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
                        ShellCard(model: model, session: session)
                            .frame(height: 220)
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

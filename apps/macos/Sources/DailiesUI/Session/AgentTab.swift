import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The Agent tab (prototype screens 02 and 06): the agent's terminal card and, for a worktree
/// session, its summary beside it, wrapping under it on a narrow window. The terminal fills
/// the height left; when the columns need more, the tab scrolls.
///
/// The shell terminal under the agent's comes with #31.
struct AgentTab: View {
    let model: HostModel
    let session: SessionView

    var body: some View {
        GeometryReader { proxy in
            ScrollView(.vertical) {
                SplitColumns(spacing: 20, mainMinWidth: 480, sideWidth: 280, sideMinWidth: 260, mainMinHeight: 240) {
                    Group {
                        if let agent = session.agent {
                            AgentTerminalCard(model: model, session: session, agent: agent)
                        } else {
                            NoAgentCard()
                        }
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityLabel("Agent")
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

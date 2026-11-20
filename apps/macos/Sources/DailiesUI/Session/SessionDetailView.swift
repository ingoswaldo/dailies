import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// One session: its header, its tabs, and the selected tab.
struct SessionDetailView: View {
    @Bindable var model: HostModel
    let session: SessionView
    /// Its row state, as its sidebar row shows it.
    let rowState: RowStateView?
    /// The project's main checkout URL, for a single session's header.
    let mainCheckoutURL: String?

    /// The tabs that exist so far. A single session has no environment of its own, so no
    /// Environment tab.
    private var tabs: [SessionTabBar.Item] {
        var tabs: [SessionTabBar.Item] = [
            .init(tab: .agent, title: "Agent"),
            .init(tab: .changes, title: "Changes", count: model.changeCount(of: session)),
        ]
        if session.mode == .worktree { tabs.append(.init(tab: .environment, title: "Environment")) }
        return tabs
    }

    /// The tab shown: a single session's Agent tab when the Environment tab was selected.
    private var shownTab: SessionTab {
        session.mode == .single && model.sessionTab == .environment ? .agent : model.sessionTab
    }

    var body: some View {
        VStack(spacing: 0) {
            SessionHeader(model: model, session: session, rowState: rowState, mainCheckoutURL: mainCheckoutURL)
                // A worktree session's pull request is read when its screen opens (RV-5).
                .task(id: session.reference) {
                    if session.mode == .worktree { await model.readPullRequest(of: session.reference) }
                }
            SessionTabBar(selection: $model.sessionTab, tabs: tabs)
                .task(id: session.reference) { await model.loadChangeCounts(of: session.reference) }
            if session.mode == .single, let mainCheckout = session.mainCheckout {
                SingleSessionInfoBar(mainCheckout: mainCheckout)
            }
            if session.status == .creating {
                SetupProgressBar(session: session)
            }
            switch shownTab {
            case .agent:
                VStack(alignment: .leading, spacing: 12) {
                    SetupBanner(model: model, session: session)
                    AgentTab(model: model, session: session)
                }
                .padding(EdgeInsets(top: 20, leading: 24, bottom: 24, trailing: 24))
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            case .changes:
                // Its own state per session, so switching sessions never shows a stale diff.
                ChangesTab(model: model, session: session)
                    .id(session.reference)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            case .environment:
                EnvironmentTab(model: model, session: session.reference)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
        }
    }
}

#Preview("Worktree session") {
    let model = PreviewData.model()
    SessionDetailView(model: model, session: PreviewData.session, rowState: PreviewData.running.state, mainCheckoutURL: nil)
        .environment(TerminalStore(model: model))
        .frame(width: 900, height: 600)
}

#Preview("Single session") {
    let model = PreviewData.model()
    SessionDetailView(
        model: model, session: PreviewData.singleSession, rowState: PreviewData.single.state,
        mainCheckoutURL: PreviewData.mainCheckout.url)
        .environment(TerminalStore(model: model))
        .frame(width: 900, height: 600)
}

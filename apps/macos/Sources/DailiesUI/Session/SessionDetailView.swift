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

    /// The tabs that exist so far: Changes (#28) and Environment (#27) join as they land.
    private static let tabs: [SessionTabBar.Item] = [.init(tab: .agent, title: "Agent")]

    var body: some View {
        VStack(spacing: 0) {
            SessionHeader(session: session, rowState: rowState, mainCheckoutURL: mainCheckoutURL)
            SessionTabBar(selection: $model.sessionTab, tabs: Self.tabs)
            if session.mode == .single, let mainCheckout = session.mainCheckout {
                SingleSessionInfoBar(mainCheckout: mainCheckout)
            }
            if session.status == .creating {
                SetupProgressBar(session: session)
            }
            VStack(alignment: .leading, spacing: 12) {
                SetupBanner(model: model, session: session)
                switch model.sessionTab {
                case .agent: AgentTab(model: model, session: session)
                }
            }
            .padding(EdgeInsets(top: 20, leading: 24, bottom: 24, trailing: 24))
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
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

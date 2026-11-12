import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// One session, by tabs.
struct SessionDetailView: View {
    @Bindable var model: HostModel
    let session: SessionView

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SetupBanner(model: model, session: session)
            tabs
        }
        .padding()
    }

    @ViewBuilder
    private var tabs: some View {
        if #available(macOS 15, *) {
            TabView(selection: $model.sessionTab) {
                Tab(value: SessionTab.agent) {
                    AgentTab(model: model, session: session)
                } label: {
                    Text("Agent")
                }
            }
        } else {
            TabView(selection: $model.sessionTab) {
                AgentTab(model: model, session: session)
                    .tabItem { Text("Agent") }
                    .tag(SessionTab.agent)
            }
        }
    }
}

#Preview("Session") {
    let model = PreviewData.model()
    SessionDetailView(model: model, session: PreviewData.session)
        .environment(TerminalStore(model: model))
        .frame(width: 900, height: 600)
}

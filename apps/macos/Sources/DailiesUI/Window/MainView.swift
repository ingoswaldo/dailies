import AppKit
import DailiesDesign
import DailiesModel
import SwiftUI

/// The main window, which the app declares and the menu-bar menu opens.
public enum MainWindow {
    public static let id = "main"
    /// The smallest the window's content gets: every screen fits in it.
    static let minSize = CGSize(width: 860, height: 540)
}

/// The window: the sidebar, and Home or the selected session's screen. Reads the core
/// again whenever the window becomes active, as the main checkout's branch changes outside
/// Dailies.
public struct MainView: View {
    @Bindable var model: HostModel

    public init(model: HostModel) {
        self.model = model
    }

    public var body: some View {
        Group {
            switch model.state {
            case .starting:
                ProgressView("Starting the Dailies host…").padding()
            case .running(let snapshot):
                NavigationSplitView {
                    Sidebar(model: model, overview: snapshot.overview)
                        .navigationSplitViewColumnWidth(min: 220, ideal: 260)
                        .toolbar(removing: .sidebarToggle)
                } detail: {
                    switch model.selection {
                    case .session(let reference):
                        if let session = snapshot.session(reference) {
                            // A new view per session, so what one session's screen holds
                            // (an error, its terminal) doesn't show on the next one.
                            SessionDetailView(
                                model: model, session: session,
                                rowState: snapshot.row(session.reference)?.state,
                                mainCheckoutURL: snapshot.project(session.project)?.mainCheckout.url
                            )
                            .id(session.reference)
                        } else {
                            HomeView(model: model, overview: snapshot.overview)
                        }
                    case .home:
                        HomeView(model: model, overview: snapshot.overview)
                    }
                }
            case .anotherHostRunning(let message):
                Text("Dailies can't start while another host runs.\n\n\(message)")
                    .multilineTextAlignment(.center)
                    .padding()
            case .failed(let message):
                Text("Dailies couldn't start.\n\n\(message)")
                    .multilineTextAlignment(.center)
                    .padding()
            }
        }
        .frame(minWidth: MainWindow.minSize.width, minHeight: MainWindow.minSize.height)
        .foregroundStyle(Color(.textPrimary))
        .background(Color(.surfaceApp))
        .sheet(isPresented: $model.isAddingProject) { AddProjectDialog(model: model) }
        .removeProjectAlert(model: model)
        .sheet(item: $model.newSession) { request in
            NewSessionDialog(model: model, project: request.project)
        }
        .sheet(item: $model.keeping) { request in
            KeepDialog(model: model, session: request.session)
        }
        .sheet(item: $model.creatingPullRequest) { request in
            CreatePullRequestDialog(model: model, session: request.session)
        }
        .sheet(item: $model.confirming) { request in
            OutcomeConfirmation(model: model, request: request)
        }
        .alert(
            "Commit .dailies.toml to share it",
            isPresented: Binding(
                get: { model.addedNote != nil },
                set: { if !$0 { model.addedNote = nil } })
        ) {
            Button("OK") { model.addedNote = nil }
        } message: {
            Text(model.addedNote ?? "")
        }
        .alert(
            "Couldn't open it",
            isPresented: Binding(
                get: { model.openProblem != nil },
                set: { if !$0 { model.openProblem = nil } })
        ) {
            Button("OK") { model.openProblem = nil }
        } message: {
            Text(model.openProblem ?? "")
        }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didBecomeKeyNotification)) { _ in
            model.scheduleRefresh()
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            model.scheduleRefresh()
        }
    }
}

#Preview("Main window") {
    let model = PreviewData.model()
    MainView(model: model)
        .environment(TerminalStore(model: model))
}

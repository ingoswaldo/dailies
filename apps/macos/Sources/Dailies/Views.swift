import AppKit
import DailiesBindings
import SwiftUI

/// The menu-bar item's menu: the way back to the window, what runs, and Quit.
struct MenuBarMenu: View {
    let model: HostModel
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Button("Open Dailies") {
            openWindow(id: MainWindow.id)
            NSApp.activate()
        }
        Divider()
        Text(summary)
        Divider()
        Button("Quit Dailies") { NSApp.terminate(nil) }
            .keyboardShortcut("q")
    }

    private var summary: String {
        switch model.state {
        case .starting:
            return "Starting…"
        case .running(let snapshot):
            let running = counted(snapshot.sessions.filter(\.hasEnvironmentUp).count, "environment")
            return running.prefix(1).uppercased() + running.dropFirst() + " running"
        case .anotherHostRunning:
            return "Another Dailies host is running"
        case .failed:
            return "Dailies couldn't start"
        }
    }
}

/// The window: the sidebar, and Home or the selected session's screen. Reads the core
/// again whenever the window becomes active, as the main checkout's branch changes outside
/// Dailies.
struct MainView: View {
    @Bindable var model: HostModel

    var body: some View {
        Group {
            switch model.state {
            case .starting:
                ProgressView("Starting the Dailies host…").padding()
            case .running(let snapshot):
                NavigationSplitView {
                    Sidebar(model: model, overview: snapshot.overview)
                        .navigationSplitViewColumnWidth(min: 220, ideal: 260)
                        .toolbar(removing: .sidebarToggle)
                        .scrollContentBackground(.hidden)
                        .background(Color(.surfaceSidebar))
                } detail: {
                    switch model.selection {
                    case .session(let reference):
                        if let session = snapshot.session(reference) {
                            // A new view per session, so what one session's screen holds
                            // (an error, its terminal) doesn't show on the next one.
                            SessionDetailView(model: model, session: session)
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
        .frame(minWidth: 860, minHeight: 540)
        .foregroundStyle(Color(.textPrimary))
        .background(Color(.surfaceApp))
        .sheet(isPresented: $model.isAddingProject) { AddProjectDialog(model: model) }
        .sheet(item: $model.newSession) { request in
            NewSessionDialog(model: model, project: request.project)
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
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didBecomeKeyNotification)) { _ in
            model.scheduleRefresh()
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            model.scheduleRefresh()
        }
    }
}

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

/// A worktree session's setup while it runs, or why it failed (SE-10): a failed session
/// whose agent never started can start it anyway.
struct SetupBanner: View {
    let model: HostModel
    let session: SessionView
    @State private var problem: String?

    var body: some View {
        switch session.status {
        case .creating:
            HStack(spacing: 10) {
                ProgressView().controlSize(.small)
                Text(creatingText)
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        case .failed:
            VStack(alignment: .leading, spacing: 8) {
                Text("Setup failed").font(.headline).foregroundStyle(Color(.signalDanger))
                if let message = session.problem {
                    Text(message).font(.callout.monospaced()).textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let agent = session.agent, case .notStarted = agent.run {
                    Button("Start agent anyway") { startAnyway() }
                        .buttonStyle(.secondary)
                        .controlSize(.small)
                }
                if let problem {
                    Text(problem).foregroundStyle(Color(.signalDanger)).textSelection(.enabled)
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.error)
        default:
            EmptyView()
        }
    }

    private var creatingText: String {
        let agent = session.agent.map { " \($0.name) starts once it's ready." } ?? ""
        return "Setting up the environment: files, dependencies, database and processes.\(agent)"
    }

    private func startAnyway() {
        Task {
            do {
                try await model.startAgent(session)
                problem = nil
            } catch {
                problem = message(of: error)
            }
        }
    }
}

/// The session's agent terminal (AG-2): the agent's own interface, with Start and Stop, under
/// the agent's state (AG-5).
struct AgentTab: View {
    let model: HostModel
    let session: SessionView
    @State private var problem: String?
    /// The session's agent terminal, once the model has made it.
    @State private var terminal: AgentTerminal?

    var body: some View {
        if let agent = session.agent {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("\(agent.name) · \(session.worktree ?? "in the main checkout")")
                        .font(.headline)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if let state = agent.state {
                        Text(state.label)
                            .font(.subheadline)
                            .foregroundStyle(Color(state.state == .error ? .signalDanger : .textMuted))
                    }
                    Spacer()
                    if case .running = agent.run {
                        Button("Stop agent") { act { try await model.stopAgent(session) } }
                            .buttonStyle(.danger)
                    } else {
                        Text(agent.run.notice).foregroundStyle(Color(.textMuted))
                        Button("Start agent") { act { try await model.startAgent(session) } }
                            .buttonStyle(.primary)
                    }
                }
                if let problem {
                    Text(problem).foregroundStyle(Color(.signalDanger)).textSelection(.enabled)
                }
                if let terminal {
                    TerminalHost(terminal: terminal)
                }
            }
            // Out of `body`: making a terminal changes the model and attaches it.
            .task(id: session.reference) { terminal = model.terminal(for: session) }
        } else {
            Text("This session has no agent.").foregroundStyle(Color(.textMuted))
        }
    }

    private func act(_ action: @escaping () async throws -> Void) {
        Task {
            do {
                try await action()
                problem = nil
            } catch {
                problem = String(describing: error)
            }
        }
    }
}

/// Shows an agent terminal's SwiftTerm view, which outlives this view.
struct TerminalHost: NSViewRepresentable {
    let terminal: AgentTerminal

    func makeNSView(context: Context) -> NSView {
        let container = NSView()
        place(in: container)
        return container
    }

    func updateNSView(_ container: NSView, context: Context) {
        if terminal.view.superview !== container { place(in: container) }
    }

    private func place(in container: NSView) {
        let view = terminal.view
        view.removeFromSuperview()
        view.translatesAutoresizingMaskIntoConstraints = false
        container.addSubview(view)
        NSLayoutConstraint.activate([
            view.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            view.topAnchor.constraint(equalTo: container.topAnchor),
            view.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        DispatchQueue.main.async { view.window?.makeFirstResponder(view) }
    }
}

/// `1 session`, `2 sessions`, `no sessions`.
func counted(_ count: Int, _ noun: String) -> String {
    switch count {
    case 0: "no \(noun)s"
    case 1: "1 \(noun)"
    default: "\(count) \(noun)s"
    }
}

extension SessionView {
    /// `<project>/<slug>`: unique, where a slug is unique only within its project.
    var reference: String { "\(project)/\(slug)" }

    /// Whether its environment has processes up, crashing or not.
    var hasEnvironmentUp: Bool { status == .running || status == .crashing }

    /// Whether its agent runs.
    var hasAgentRunning: Bool {
        if case .running = agent?.run { true } else { false }
    }

    /// What quitting stops of it, for the quit confirmation: `<project>/<slug>: <process>,
    /// <process>, agent <name>`, or that its setup stops.
    var quitLine: String {
        if status == .creating { return "\(reference): its setup" }
        var names = hasEnvironmentUp ? processes.map(\.name) : []
        if hasAgentRunning, let agent { names.append("agent \(agent.name)") }
        return names.isEmpty ? reference : "\(reference): \(names.joined(separator: ", "))"
    }
}

extension SourcedStateView {
    /// `Working`, or `Needs input (guess)` for a guessed state.
    var label: String {
        let name =
            switch state {
            case .working: "Working"
            case .needsInput: "Needs input"
            case .done: "Done"
            case .error: "Error"
            }
        return source == .guess ? "\(name) (guess)" : name
    }
}

extension AgentRunView {
    /// What the Agent tab says when the agent isn't running.
    var notice: String {
        switch self {
        case .notStarted: "Agent not started"
        case .running: "Agent running"
        case .exited(let code?, _): "Agent exited (code \(code))"
        case .exited(nil, let status): "Agent exited (\(status))"
        }
    }
}

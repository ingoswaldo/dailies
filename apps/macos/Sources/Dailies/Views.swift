import AppKit
import DailiesBindings
import SwiftUI

/// The menu-bar item's menu: the way back to the window, what runs, and Quit.
struct MenuBarMenu: View {
    @ObservedObject var model: HostModel
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Button("Open Dailies") {
            openWindow(id: MainWindow.id)
            NSApp.activate(ignoringOtherApps: true)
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
        case .running(let sessions):
            let running = counted(sessions.filter(\.hasEnvironmentUp).count, "environment")
            return running.prefix(1).uppercased() + running.dropFirst() + " running"
        case .anotherHostRunning:
            return "Another Dailies host is running"
        case .failed:
            return "Dailies couldn't start"
        }
    }
}

struct SessionsView: View {
    @ObservedObject var model: HostModel
    @State private var selection: String?

    var body: some View {
        Group {
            switch model.state {
            case .starting:
                ProgressView("Starting the Dailies host…").padding()
            case .running(let sessions) where sessions.isEmpty:
                Text("No sessions yet.").padding()
            case .running(let sessions):
                NavigationSplitView {
                    List(sessions, id: \.reference, selection: $selection) { session in
                        VStack(alignment: .leading) {
                            Text(session.reference).font(.headline)
                            Text("\(session.branch) · \(String(describing: session.status))")
                                .foregroundStyle(.secondary)
                        }
                    }
                    .navigationSplitViewColumnWidth(min: 200, ideal: 240)
                } detail: {
                    if let session = sessions.first(where: { $0.reference == selection }) {
                        SessionDetailView(model: model, session: session)
                    } else {
                        Text("Select a session.").foregroundStyle(.secondary)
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
        .frame(minWidth: 720, minHeight: 480)
    }
}

/// One session, by tabs.
struct SessionDetailView: View {
    @ObservedObject var model: HostModel
    let session: SessionView

    var body: some View {
        TabView {
            AgentTab(model: model, session: session)
                .tabItem { Text("Agent") }
        }
        .padding()
    }
}

/// The session's agent terminal (AG-2): the agent's own interface, with Start and Stop, under
/// the agent's state (AG-5).
struct AgentTab: View {
    @ObservedObject var model: HostModel
    let session: SessionView
    @State private var problem: String?

    var body: some View {
        if let agent = session.agent {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("\(agent.name) · \(session.worktree)")
                        .font(.headline)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if let state = agent.state {
                        Text(state.label)
                            .font(.subheadline)
                            .foregroundStyle(state.state == .error ? .red : .secondary)
                    }
                    Spacer()
                    if case .running = agent.run {
                        Button("Stop agent") { act { try await model.stopAgent(session) } }
                    } else {
                        Text(agent.run.notice).foregroundStyle(.secondary)
                        Button("Start agent") { act { try await model.startAgent(session) } }
                    }
                }
                if let problem {
                    Text(problem).foregroundStyle(.red).textSelection(.enabled)
                }
                if let terminal = model.terminal(for: session) {
                    TerminalHost(terminal: terminal)
                }
            }
        } else {
            Text("This session has no agent.").foregroundStyle(.secondary)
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

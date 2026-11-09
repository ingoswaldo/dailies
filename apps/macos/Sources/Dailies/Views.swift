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

    var body: some View {
        Group {
            switch model.state {
            case .starting:
                ProgressView("Starting the Dailies host…")
            case .running(let sessions) where sessions.isEmpty:
                Text("No sessions yet.")
            case .running(let sessions):
                List(sessions, id: \.reference) { session in
                    VStack(alignment: .leading) {
                        Text(session.reference).font(.headline)
                        Text("\(session.branch) · \(String(describing: session.status))")
                            .foregroundStyle(.secondary)
                    }
                }
            case .anotherHostRunning(let message):
                Text("Dailies can't start while another host runs.\n\n\(message)")
                    .multilineTextAlignment(.center)
            case .failed(let message):
                Text("Dailies couldn't start.\n\n\(message)").multilineTextAlignment(.center)
            }
        }
        .padding()
        .frame(minWidth: 480, minHeight: 320)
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

    /// What quitting stops of it, for the quit confirmation: `<project>/<slug>: <process>,
    /// <process>`, or that its setup stops.
    var quitLine: String {
        if status == .creating { return "\(reference): its setup" }
        let names = processes.map(\.name).joined(separator: ", ")
        return names.isEmpty ? reference : "\(reference): \(names)"
    }
}

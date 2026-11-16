import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The environment's processes, each with its state, command and port and the buttons to
/// restart, stop or start it, beside the logs of the one selected: by default the process the
/// session URL routes to, else the first.
struct ProcessesCard: View {
    let model: HostModel
    let environment: EnvironmentView
    /// When the core said what `environment` holds, for the waits of crashed processes.
    let readAt: Date
    @State private var selected: String?
    @State private var console: LogConsole?
    @State private var acting: Set<String> = []
    @State private var failure: String?

    var body: some View {
        VStack(spacing: 0) {
            header
            if let failure {
                Text(failure)
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.signalDangerText))
                    .textSelection(.enabled)
                    .padding(.vertical, 8)
                    .padding(.horizontal, 16)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .bottomBorder()
            }
            if environment.processes.isEmpty {
                Text(environment.status == .creating ? "No processes yet." : "No processes: the config names none.")
                    .font(.system(size: 13))
                    .foregroundStyle(Color(.textMuted))
                    .padding(16)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                HStack(alignment: .top, spacing: 0) {
                    VStack(spacing: 0) {
                        ForEach(environment.processes, id: \.name) { process in
                            ProcessRow(
                                process: process, readAt: readAt, isSelected: process.name == shownProcess,
                                canAct: isUp && !acting.contains(process.name),
                                select: { selected = process.name },
                                act: { action in act(action, on: process.name) })
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .top)
                    .edgeBorder(.trailing)
                    LogsPane(console: console, process: shownProcess, isUp: isUp)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                .frame(minHeight: 200)
                .fixedSize(horizontal: false, vertical: true)
            }
        }
        .background(Color(.surfacePanel))
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Color(.lineDefault)))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Processes and logs")
        .task(id: LogTarget(process: shownProcess, isUp: isUp, ends: console?.ends ?? 0)) {
            await followLogs()
        }
        .onDisappear { console?.detach() }
    }

    private var header: some View {
        HStack {
            Text("Processes").font(.system(size: 13, weight: .semibold))
            Spacer()
            Text("Ports assigned automatically · no collisions")
                .font(.system(size: 12))
                .foregroundStyle(Color(.textFaint))
        }
        .padding(.vertical, 12)
        .padding(.horizontal, 16)
        .bottomBorder()
    }

    /// The process whose logs show.
    private var shownProcess: String? {
        let names = environment.processes.map(\.name)
        if let selected, names.contains(selected) { return selected }
        return environment.routedProcess ?? names.first
    }

    /// Whether the environment is up, so its processes can be acted on and have logs.
    private var isUp: Bool {
        [.running, .crashing].contains(environment.status)
    }

    /// What the logs pane follows; a change attaches it again.
    private struct LogTarget: Equatable {
        let process: String?
        let isUp: Bool
        let ends: Int
    }

    private func followLogs() async {
        let console = console ?? LogConsole()
        self.console = console
        guard isUp, let process = shownProcess else {
            console.detach()
            return
        }
        await console.attach(model: model, session: environment.session, process: process)
    }

    private func act(_ action: ProcessRow.Action, on process: String) {
        acting.insert(process)
        Task {
            defer { acting.remove(process) }
            do {
                let session = environment.session
                switch action {
                case .restart: try await model.restart(session, process: process)
                case .stop: try await model.stopEnvironment(of: session, process: process)
                case .start: try await model.startEnvironment(of: session, process: process)
                }
                failure = nil
            } catch {
                failure = message(of: error)
            }
        }
    }
}

/// One process: its state dot, name, command (cut in the middle, all of it on hover) and
/// port, with what its state says when it is down, and its buttons.
private struct ProcessRow: View {
    let process: ProcessView
    let readAt: Date
    let isSelected: Bool
    let canAct: Bool
    let select: () -> Void
    let act: (Action) -> Void

    enum Action {
        case restart, stop, start
    }

    var body: some View {
        HStack(spacing: 8) {
            Button(action: select) {
                HStack(spacing: 10) {
                    StateDot(colour: process.state.colour)
                    Text(process.name)
                        .font(.system(size: 13, weight: .semibold))
                        .lineLimit(1)
                        .frame(minWidth: 52, alignment: .leading)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(process.command ?? "—")
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundStyle(Color(.textMuted))
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .help(process.command ?? "")
                        StateNote(state: process.state, readAt: readAt)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Text(verbatim: ":\(process.port)")
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(Color(.textSoft))
                }
                .frame(minHeight: 40)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Show \(process.name) logs")
            .accessibilityAddTraits(isSelected ? .isSelected : [])
            Group {
                Button { act(.restart) } label: {
                    Label("Restart \(process.name)", systemImage: "arrow.clockwise")
                }
                .help("Restart \(process.name)")
                switch process.state {
                case .running, .crashed:
                    Button { act(.stop) } label: { Label("Stop \(process.name)", systemImage: "stop.fill") }
                        .help("Stop \(process.name)")
                case .gaveUp, .stopped:
                    Button { act(.start) } label: { Label("Start \(process.name)", systemImage: "play.fill") }
                        .help("Start \(process.name)")
                }
            }
            .buttonStyle(.icon)
            .disabled(!canAct)
        }
        .padding(EdgeInsets(top: 8, leading: 16, bottom: 8, trailing: 12))
        .background(isSelected ? Color(.surfaceRaised) : .clear)
        .edgeBorder(.bottom, .lineRow)
    }
}

/// What a process that is down says under its command: a crash with the time until it starts
/// again, counted down from when the core said it, or that its command wasn't found.
private struct StateNote: View {
    let state: ProcessState
    let readAt: Date

    var body: some View {
        switch state {
        case .crashed(let status, _, let restartInMs, _):
            TimelineView(.periodic(from: readAt, by: 1)) { context in
                let left = Double(restartInMs) / 1000 - context.date.timeIntervalSince(readAt)
                note(left > 0 ? "Crashed (\(status)) · starts again in \(Int(left.rounded(.up))) s" : "Crashed (\(status)) · starting again")
            }
        case .gaveUp:
            note("Command not found · Start to try again")
        case .running, .stopped:
            EmptyView()
        }
    }

    private func note(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 11.5))
            .foregroundStyle(Color(.signalDangerText))
            .lineLimit(1)
            .truncationMode(.tail)
    }
}

/// The selected process's logs, or why there are none.
private struct LogsPane: View {
    let console: LogConsole?
    let process: String?
    let isUp: Bool

    var body: some View {
        VStack(spacing: 0) {
            Text(process.map { "Logs · \($0)" } ?? "Logs")
                .font(.system(size: 12))
                .foregroundStyle(Color(.textMuted))
                .padding(.vertical, 8)
                .padding(.horizontal, 14)
                .frame(maxWidth: .infinity, alignment: .leading)
                .edgeBorder(.bottom, .lineTerminal)
            if isUp {
                Group {
                    if let console {
                        LogConsoleView(console: console)
                            .accessibilityLabel(process.map { "\($0) logs" } ?? "Logs")
                    } else {
                        Color.clear
                    }
                }
                .frame(minHeight: 150)
            } else {
                Text("Logs are kept only while the environment runs.")
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.textMuted))
                    .padding(14)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
        }
        .background(Color(.surfaceTerminal))
    }
}

#Preview("Processes") {
    ProcessesCard(model: PreviewData.model(), environment: PreviewData.environment, readAt: .now)
        .padding(24)
        .frame(width: 1000)
        .background(Color(.surfaceApp))
}

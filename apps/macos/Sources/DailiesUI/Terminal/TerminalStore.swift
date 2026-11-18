import DailiesBindings
import DailiesModel
import Observation

/// Each session's terminals, its agent's and its shell's, kept for as long as the app runs
/// so switching sessions is instant, by `<project>/<slug>`. The Agent tab gets them here.
@MainActor
@Observable
public final class TerminalStore {
    @ObservationIgnored private let model: HostModel
    @ObservationIgnored private var terminals: [Key: SessionTerminal] = [:]
    /// The sessions whose shell the app started in this host run, by `<project>/<slug>`.
    @ObservationIgnored private var startedShells: Set<String> = []
    /// The terminal the Agent tab shows of each session, by `<project>/<slug>`: its agent's
    /// until the user picks its shell.
    private var shown: [String: TerminalKind] = [:]

    /// Attaches a session's terminal again whenever `model` says its agent or shell started.
    public init(model: HostModel) {
        self.model = model
        model.onAgentStarted = { [weak self] session in self?.reattach(Key(session: session, kind: .agent)) }
        model.onShellStarted = { [weak self] session in self?.reattach(Key(session: session, kind: .shell)) }
    }

    /// The terminal `kind` of the session `reference` names, made and attached the first
    /// time it is asked for.
    func terminal(for reference: String, kind: TerminalKind) -> SessionTerminal {
        let key = Key(session: reference, kind: kind)
        if let terminal = terminals[key] { return terminal }
        let terminal = SessionTerminal(session: reference, kind: kind, model: model)
        terminals[key] = terminal
        Task { await terminal.attach() }
        return terminal
    }

    /// Starts the shell of the session `reference` names the first time its Shell tab is
    /// shown in this host run; later calls do nothing, so a shell that exited stays exited
    /// until New shell. A start the core refused counts as not started, so the next call
    /// tries again. Throws the core's reason. Without a host, as in previews, it does
    /// nothing.
    func startShellOnce(of reference: String) async throws {
        guard model.isHosting, !startedShells.contains(reference) else { return }
        try await model.startShell(of: reference)
        startedShells.insert(reference)
    }

    /// The terminal the Agent tab shows of the session `reference` names.
    func shownTerminal(of reference: String) -> TerminalKind {
        shown[reference] ?? .agent
    }

    /// Shows the terminal `kind` of the session `reference` names on its Agent tab.
    func show(_ kind: TerminalKind, of reference: String) {
        shown[reference] = kind
    }

    /// A terminal whose program started has a new terminal in the core: attach to it.
    private func reattach(_ key: Key) {
        guard let terminal = terminals[key] else { return }
        Task { await terminal.attach() }
    }

    /// Detaches every terminal, before the host shuts down.
    public func detachAll() {
        for terminal in terminals.values { terminal.detach() }
        terminals = [:]
    }

    /// One terminal of one session.
    private struct Key: Hashable {
        let session: String
        let kind: TerminalKind
    }
}

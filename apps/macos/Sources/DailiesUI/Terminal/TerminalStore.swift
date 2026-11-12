import DailiesModel
import Observation

/// Each session's agent terminal, kept for as long as the app runs so switching sessions is
/// instant, by `<project>/<slug>`. The Agent tab gets its terminal here.
@MainActor
@Observable
public final class TerminalStore {
    @ObservationIgnored private let model: HostModel
    @ObservationIgnored private var terminals: [String: AgentTerminal] = [:]

    /// Attaches a session's terminal again whenever `model` says its agent started.
    public init(model: HostModel) {
        self.model = model
        model.onAgentStarted = { [weak self] session in self?.reattach(session) }
    }

    /// The agent terminal of the session `reference` names, made and attached the first
    /// time it is asked for.
    func terminal(for reference: String) -> AgentTerminal {
        if let terminal = terminals[reference] { return terminal }
        let terminal = AgentTerminal(session: reference, model: model)
        terminals[reference] = terminal
        Task { await terminal.attach() }
        return terminal
    }

    /// An agent that started has a new terminal in the core: attach to it.
    private func reattach(_ reference: String) {
        guard let terminal = terminals[reference] else { return }
        Task { await terminal.attach() }
    }

    /// Detaches every terminal, before the host shuts down.
    public func detachAll() {
        for terminal in terminals.values { terminal.detach() }
        terminals = [:]
    }
}

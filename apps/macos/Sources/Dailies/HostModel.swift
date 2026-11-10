import DailiesBindings
import Foundation

/// The host this app runs, and the sessions it reports.
@MainActor
final class HostModel: ObservableObject {
    enum State {
        case starting
        case running([SessionView])
        case anotherHostRunning(String)
        case failed(String)
    }

    @Published private(set) var state = State.starting
    private var host: DailiesHost?
    private var core: DailiesCore?
    private var subscription: Subscription?
    private var isRefreshing = false
    /// Asked to refresh while it was: read the sessions once more.
    private var refreshAgain = false
    /// Each session's agent terminal, once its Agent tab has shown, by `<project>/<slug>`.
    private var terminals: [String: AgentTerminal] = [:]

    /// Until `start()` returns.
    var isStarting: Bool {
        if case .starting = state { true } else { false }
    }

    /// Whether this app is the host, until `stop()`.
    var isHosting: Bool { host != nil }

    /// Becomes the host. The core restores the sessions that were running in the
    /// background; their statuses change as it does, and as the host's events come in.
    func start() async {
        do {
            let host = try await DailiesHost.start(home: nil, proxyPort: nil, httpPort: nil, loginShell: true)
            self.host = host
            let core = host.core()
            self.core = core
            let forwarder = EventForwarder { [weak self] event in
                Task { @MainActor in await self?.handle(event) }
            }
            subscription = try await core.subscribe(listener: forwarder)
            let sessions = try await core.sessions()
            NSLog("Dailies: the host lists %d sessions", sessions.count)
            state = .running(sessions)
        } catch let HostError.AlreadyRunning(_, message) {
            state = .anotherHostRunning(message)
        } catch {
            state = .failed(String(describing: error))
        }
    }

    /// Reads the sessions again after any event. An agent that started gets a new terminal
    /// in the core, so its view attaches again.
    private func handle(_ event: EventView) async {
        if case .agentStarted(let session, _) = event, let terminal = terminals[session] {
            await terminal.attach()
        }
        await refresh()
    }

    /// The agent terminal of `session`, made and attached the first time it is asked for.
    func terminal(for session: SessionView) -> AgentTerminal? {
        guard let core else { return nil }
        if let terminal = terminals[session.reference] { return terminal }
        let terminal = AgentTerminal(session: session.reference, core: core)
        terminals[session.reference] = terminal
        Task { await terminal.attach() }
        return terminal
    }

    /// Starts the agent of `session`; its terminal attaches again when the core says it
    /// started.
    func startAgent(_ session: SessionView) async throws {
        guard let core else { return }
        _ = try await core.startAgent(session: session.reference)
        await refresh()
    }

    /// Stops the agent of `session`, leaving its environment running.
    func stopAgent(_ session: SessionView) async throws {
        guard let core else { return }
        _ = try await core.stopAgent(session: session.reference)
        await refresh()
    }

    /// Reads the sessions again. Calls that come while it reads make it read once more.
    func refresh() async {
        guard let core, case .running = state else { return }
        if isRefreshing {
            refreshAgain = true
            return
        }
        isRefreshing = true
        defer { isRefreshing = false }
        repeat {
            refreshAgain = false
            do {
                let sessions = try await core.sessions()
                if case .running = state { state = .running(sessions) }
            } catch {
                NSLog("Dailies: could not list the sessions: %@", String(describing: error))
            }
        } while refreshAgain
    }

    /// What quitting the host stops.
    func quitStops() async throws -> QuitView {
        guard let core else { return QuitView(sessions: []) }
        return try await core.quitStops()
    }

    /// Stops listening and hands over the host for the caller to shut down.
    func stop() -> DailiesHost? {
        subscription?.cancel()
        subscription = nil
        for terminal in terminals.values { terminal.detach() }
        terminals = [:]
        core = nil
        defer { host = nil }
        return host
    }
}

/// Logs the host's events, and calls `handle` with each.
final class EventForwarder: EventListener {
    private let handle: @Sendable (EventView) -> Void

    init(handle: @escaping @Sendable (EventView) -> Void) {
        self.handle = handle
    }

    func onEvent(event: EventView) {
        NSLog("Dailies event: %@", String(describing: event))
        handle(event)
    }
}

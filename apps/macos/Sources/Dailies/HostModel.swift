import DailiesBindings
import Foundation

/// What the window shows: the sidebar and Home from the overview, a session screen from its
/// session.
struct Snapshot {
    var overview: OverviewView
    var sessions: [SessionView]

    /// The session `reference` (`<project>/<slug>`) names, if it exists.
    func session(_ reference: String) -> SessionView? {
        sessions.first { $0.reference == reference }
    }
}

/// What the window shows: Home, or one session's screen.
enum Selection: Hashable {
    case home
    case session(String)
}

/// The tabs of a session's screen.
enum SessionTab: Hashable {
    case agent
}

/// The host this app runs, and the projects and sessions it reports.
@MainActor
final class HostModel: ObservableObject {
    enum State {
        case starting
        case running(Snapshot)
        case anotherHostRunning(String)
        case failed(String)
    }

    /// How long a refresh waits for more events, so a burst of them (a restore, a crash
    /// loop) reads the core once.
    private static let coalescing: Duration = .milliseconds(150)

    @Published private(set) var state = State.starting
    /// Stays on its session through refreshes; goes back to Home once the session is gone.
    @Published var selection: Selection = .home
    /// The tab a session's screen shows.
    @Published var sessionTab: SessionTab = .agent
    /// The Add project dialog is open.
    @Published var isAddingProject = false
    /// Shown once after adding a project whose `.dailies.toml` Dailies wrote: new worktree
    /// sessions won't read it until it is committed.
    @Published var addedNote: String?
    private var host: DailiesHost?
    private var core: DailiesCore?
    private var subscription: Subscription?
    private var isRefreshing = false
    /// Asked to refresh while it was: read the core once more.
    private var refreshAgain = false
    /// A refresh is waiting out `coalescing`.
    private var refreshScheduled = false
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
            let snapshot = try await read(core)
            NSLog("Dailies: the host lists %d sessions", snapshot.sessions.count)
            state = .running(snapshot)
        } catch let HostError.AlreadyRunning(_, message) {
            state = .anotherHostRunning(message)
        } catch {
            state = .failed(String(describing: error))
        }
    }

    /// Reads the core again after any event, once a burst of them is over. An agent that
    /// started gets a new terminal in the core, so its view attaches again.
    private func handle(_ event: EventView) async {
        if case .agentStarted(let session, _) = event, let terminal = terminals[session] {
            await terminal.attach()
        }
        scheduleRefresh()
    }

    /// Refreshes once `coalescing` has passed without another call starting one.
    func scheduleRefresh() {
        if refreshScheduled { return }
        refreshScheduled = true
        Task {
            try? await Task.sleep(for: Self.coalescing)
            refreshScheduled = false
            await refresh()
        }
    }

    /// Shows the session `reference` names, with its Agent tab.
    func openTerminal(of reference: String) {
        selection = .session(reference)
        sessionTab = .agent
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

    /// A project preview of the folder at `path` with `choices`. Stores and writes nothing.
    func previewProject(path: String, choices: ProjectChoices) async throws -> ProjectPreviewView {
        guard let core else { throw CoreError.Api(kind: .failed, message: "the Dailies host isn't running") }
        return try await core.previewProject(path: path, choices: choices)
    }

    /// Adds the project; the sidebar and Home show it when the core says it was added.
    /// Notes once that a `.dailies.toml` Dailies wrote isn't committed.
    func addProject(path: String, choices: ProjectChoices) async throws {
        guard let core else { throw CoreError.Api(kind: .failed, message: "the Dailies host isn't running") }
        let added = try await core.addProject(path: path, choices: choices)
        if added.writtenFile != nil, let note = added.note { addedNote = note }
    }

    /// Reads the overview and the sessions again. Calls that come while it reads make it
    /// read once more.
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
                let snapshot = try await read(core)
                guard case .running = state else { return }
                state = .running(snapshot)
                if case .session(let reference) = selection, snapshot.session(reference) == nil {
                    selection = .home
                }
            } catch {
                NSLog("Dailies: could not read the overview: %@", String(describing: error))
            }
        } while refreshAgain
    }

    private func read(_ core: DailiesCore) async throws -> Snapshot {
        async let overview = core.overview()
        async let sessions = core.sessions()
        return try await Snapshot(overview: overview, sessions: sessions)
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

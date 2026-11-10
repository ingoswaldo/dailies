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
            let forwarder = EventForwarder { [weak self] in
                Task { @MainActor in await self?.refresh() }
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
        core = nil
        defer { host = nil }
        return host
    }
}

/// Logs the host's events, and calls `handle` for each.
final class EventForwarder: EventListener {
    private let handle: @Sendable () -> Void

    init(handle: @escaping @Sendable () -> Void) {
        self.handle = handle
    }

    func onEvent(event: EventView) {
        NSLog("Dailies event: %@", String(describing: event))
        handle()
    }
}

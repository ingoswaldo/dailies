import AppKit
import DailiesBindings
import SwiftUI

/// The app is the Dailies host (ADR-0001): it starts one when it opens and shuts it down
/// when it quits, which releases the host lock.
@main
struct DailiesApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        WindowGroup("Dailies") {
            SessionsView(model: delegate.model)
        }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let model = HostModel()
    private var sigtermSource: DispatchSourceSignal?
    /// A quit came while the host was starting: quit once it has.
    private var quitWhenStarted = false

    func applicationDidFinishLaunching(_ notification: Notification) {
        // Run from `swift run`, the executable isn't in an .app bundle; show it as an app.
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
        // As Rust programs such as `dailies serve` do: the core writing to a closed pipe gets
        // an error instead of killing the app. The processes it starts get the default back.
        signal(SIGPIPE, SIG_IGN)
        quitOnSigterm()
        Task {
            await model.start()
            if quitWhenStarted { NSApp.terminate(nil) }
        }
    }

    /// SIGTERM (`kill`) quits like ⌘Q, so the host still shuts down and frees its lock.
    private func quitOnSigterm() {
        // A handler that does nothing, not SIG_IGN, stops SIGTERM from killing the app at
        // once: the session processes the host starts would inherit SIG_IGN and ignore the
        // SIGTERM that stops them, but a handler resets to the default when they start.
        signal(SIGTERM) { _ in }
        let source = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
        source.setEventHandler { NSApp.terminate(nil) }
        source.resume()
        sigtermSource = source
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if model.isStarting {
            // The host being started can't be shut down yet. Waiting for it here would hang:
            // see below. Cancel this quit and quit again once it has started.
            quitWhenStarted = true
            return .terminateCancel
        }
        guard let host = model.stop() else { return .terminateNow }
        // While AppKit waits for the reply, the main run loop runs only in its modal panel
        // mode, where neither main-actor tasks nor the main queue run: shut down off the
        // main actor, and reply in that mode.
        Task.detached {
            do {
                try await host.shutdown()
            } catch {
                NSLog("Dailies: the host failed to shut down: %@", String(describing: error))
            }
            RunLoop.main.perform(inModes: [.modalPanel, .default]) {
                MainActor.assumeIsolated { NSApp.reply(toApplicationShouldTerminate: true) }
            }
        }
        return .terminateLater
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }
}

/// Logs the host's events.
final class EventLogger: EventListener {
    func onEvent(event: EventView) {
        NSLog("Dailies event: %@", String(describing: event))
    }
}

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
    private var subscription: Subscription?

    /// Until `start()` returns.
    var isStarting: Bool {
        if case .starting = state { true } else { false }
    }

    func start() async {
        do {
            let host = try await DailiesHost.start(home: nil, proxyPort: nil, httpPort: nil)
            self.host = host
            let core = host.core()
            subscription = try await core.subscribe(listener: EventLogger())
            let sessions = try await core.sessions()
            NSLog("Dailies: the host lists %d sessions", sessions.count)
            state = .running(sessions)
        } catch let HostError.AlreadyRunning(_, message) {
            state = .anotherHostRunning(message)
        } catch {
            state = .failed(String(describing: error))
        }
    }

    /// Stops listening and hands over the host for the caller to shut down.
    func stop() -> DailiesHost? {
        subscription?.cancel()
        subscription = nil
        defer { host = nil }
        return host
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
                Text("Another Dailies host is running, such as `dailies serve`. Stop it, then open Dailies again.\n\n\(message)")
                    .multilineTextAlignment(.center)
            case .failed(let message):
                Text("Dailies couldn't start.\n\n\(message)").multilineTextAlignment(.center)
            }
        }
        .padding()
        .frame(minWidth: 480, minHeight: 320)
    }
}

extension SessionView {
    /// `<project>/<slug>`: unique, where a slug is unique only within its project.
    var reference: String { "\(project)/\(slug)" }
}

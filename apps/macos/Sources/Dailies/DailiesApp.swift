import AppKit
import DailiesBindings
import DailiesDesign
import DailiesModel
import DailiesUI
import SwiftUI

/// The app is the Dailies host (ADR-0001): it starts one when it opens, which restores the
/// sessions that were running, and shuts it down when it quits, which releases the host
/// lock. Closing the window leaves both running, in the menu bar.
@main
struct DailiesApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        Window("Dailies", id: MainWindow.id) {
            MainView(model: delegate.model)
                .environment(delegate.terminals)
                // Amber, not system blue, for links, borderless buttons and toggles, in
                // the window and its sheets. The text shade, as most of what it colours is
                // text; filled buttons use the button styles.
                .tint(Color(.accentText))
        }
        // The panels reach the top of the window, as in the prototype.
        .windowStyle(.hiddenTitleBar)
        .commands {
            CommandGroup(replacing: .newItem) {
                Button("New Session…") { delegate.model.openNewSession() }
                    .keyboardShortcut("n")
            }
            CommandGroup(after: .newItem) {
                RemoveProjectMenu(model: delegate.model)
            }
            CommandMenu("Session") {
                SessionMenu(model: delegate.model)
            }
        }
        // Settings… (⌘,) in the app menu: a window of its own, apart from the main one.
        Settings {
            SettingsView(model: delegate.model)
                .tint(Color(.accentText))
        }
        MenuBarExtra {
            MenuBarMenu(model: delegate.model)
        } label: {
            Image(nsImage: Logo.menuBarIcon)
                .accessibilityLabel("Dailies")
        }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    /// Whether quitting goes ahead without asking.
    private enum Confirmation {
        case notAsked
        /// The quit confirmation is up, so another quit doesn't ask a second time.
        case asking
        /// The user confirmed, or the quit doesn't ask (SIGTERM, or nothing runs).
        case confirmed
    }

    let model = HostModel()
    /// The agent terminals, attached again as the model's agents start.
    let terminals: TerminalStore
    private var sigtermSource: DispatchSourceSignal?
    /// A quit came while the host was starting: quit once it has.
    private var quitWhenStarted = false
    private var confirmation = Confirmation.notAsked

    override init() {
        terminals = TerminalStore(model: model)
        super.init()
        model.cleanUrlsSystem = MacCleanUrlsSystem()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        // Run from `swift run`, the executable isn't in an .app bundle; show it as an app.
        // It keeps its Dock icon while its window is closed, as the way back to it besides
        // the menu-bar item.
        NSApp.setActivationPolicy(.regular)
        // An .app has its icon from its bundle; the bare executable would show the generic,
        // terminal-like one in the Dock and ⌘-Tab.
        if Bundle.main.bundleURL.pathExtension != "app" {
            NSApp.applicationIconImage = Logo.appIcon
        }
        NSApp.activate()
        // As Rust programs such as `dailies serve` do: the core writing to a closed pipe gets
        // an error instead of killing the app. The processes it starts get the default back.
        signal(SIGPIPE, SIG_IGN)
        quitOnSigterm()
        Task {
            await model.start()
            if quitWhenStarted { NSApp.terminate(nil) }
        }
    }

    /// The host keeps running in the menu bar.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    /// SIGTERM (`kill`) quits like ⌘Q, without asking, so the host still shuts down and
    /// frees its lock. The main queue runs while the quit confirmation is up, so it quits
    /// then too.
    private func quitOnSigterm() {
        // A handler that does nothing, not SIG_IGN, stops SIGTERM from killing the app at
        // once: the session processes the host starts would inherit SIG_IGN and ignore the
        // SIGTERM that stops them, but a handler resets to the default when they start.
        signal(SIGTERM) { _ in }
        let source = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
        source.setEventHandler { [weak self] in self?.quitWithoutAsking() }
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
        if model.isHosting && confirmation != .confirmed && !Self.isSystemQuit {
            // What quitting stops comes from the core, asynchronously: cancel this quit and
            // quit again once the user confirms.
            if confirmation == .notAsked {
                confirmation = .asking
                Task { await confirmQuit() }
            }
            return .terminateCancel
        }
        terminals.detachAll()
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

    /// Whether the system is quitting the app to log out, restart or shut down. It doesn't
    /// wait for an answer, so the app quits without asking.
    private static var isSystemQuit: Bool {
        guard let event = NSAppleEventManager.shared().currentAppleEvent,
              event.eventClass == AEEventClass(kCoreEventClass),
              event.eventID == AEEventID(kAEQuitApplication),
              let reason = event.attributeDescriptor(forKeyword: AEKeyword(kAEQuitReason))
        else { return false }
        let systemReasons = [
            kAELogOut, kAEReallyLogOut, kAEShowRestartDialog, kAERestart,
            kAEShowShutdownDialog, kAEShutDown,
        ].map { OSType($0) }
        return systemReasons.contains(reason.enumCodeValue)
    }

    /// Asks before quitting stops anything, listing what the core says will stop. Quits
    /// without asking when nothing runs.
    private func confirmQuit() async {
        let alert = NSAlert()
        alert.addButton(withTitle: "Quit")
        alert.addButton(withTitle: "Cancel")
        do {
            let stops = try await model.quitStops()
            if stops.sessions.isEmpty {
                quitWithoutAsking()
                return
            }
            alert.messageText = "Quit Dailies and stop \(counted(stops.sessions.count, "session"))?"
            var text = "Their processes stop now and start again when you open Dailies."
            if stops.sessions.contains(where: \.hasAgentRunning) {
                text += " Their agents stop and don't start again on their own."
            }
            if stops.sessions.contains(where: { $0.status == .creating }) {
                text += " A setup still running stops, and its session fails."
            }
            alert.informativeText =
                text + "\n\n" + stops.sessions.map(\.quitLine).joined(separator: "\n")
        } catch {
            alert.messageText = "Quit Dailies?"
            alert.informativeText =
                "Dailies couldn't list what is running (\(error)). Quitting stops every session."
        }
        NSApp.activate()
        if alert.runModal() == .alertFirstButtonReturn {
            quitWithoutAsking()
        } else if confirmation == .asking {
            confirmation = .notAsked
        }
    }

    private func quitWithoutAsking() {
        confirmation = .confirmed
        NSApp.terminate(nil)
    }
}

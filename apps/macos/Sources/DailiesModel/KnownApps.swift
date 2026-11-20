import DailiesBindings

/// What Settings › Browser and Settings › General show (EN-7, RV-3): the settings, and the
/// known browsers and editors in the core's order, each with whether it is detected and
/// chosen.
public struct KnownApps: Equatable, Sendable {
    public var settings: SettingsView
    public var browsers: [BrowserView]
    public var editors: [EditorView]

    public init(settings: SettingsView, browsers: [BrowserView], editors: [EditorView]) {
        self.settings = settings
        self.browsers = browsers
        self.editors = editors
    }

    /// The browsers Open sessions in offers after System default: each detected one, and
    /// the chosen one even when it is no longer detected.
    public var browserChoices: [BrowserView] { browsers.filter { $0.detected || $0.chosen } }

    /// The editors Open files in offers after First detected: each detected one, and the
    /// chosen one even when it is no longer detected.
    public var editorChoices: [EditorView] { editors.filter { $0.detected || $0.chosen } }
}

/// Settings › Browser and Settings › General, as the core last said.
public enum KnownAppsLoad: Equatable, Sendable {
    case loading
    case loaded(KnownApps)
    /// Why the core couldn't say.
    case failed(String)
}

extension HostModel {
    /// Reads the settings and lists the known browsers and editors again, which reruns
    /// detection: Settings › Browser and General do it when they appear. Waits for the host
    /// while it starts, and shows why it didn't start.
    public func loadKnownApps() async {
        switch state {
        case .starting: return
        case .failed(let why), .anotherHostRunning(let why): knownApps = .failed(why)
        case .running:
            guard let core else { return }
            do {
                let settings = try await core.settings()
                let browsers = try await core.browsers()
                let editors = try await core.editors()
                knownApps = .loaded(KnownApps(settings: settings, browsers: browsers, editors: editors))
            } catch {
                knownApps = .failed(message(of: error))
            }
        }
    }

    /// Sets the browser to the known browser `key` names, or to System default when it is
    /// `nil`, then reads the section again. What the core refuses is thrown, with its
    /// message.
    public func setBrowser(_ key: String?) async throws {
        _ = try await runningCore().setBrowser(key: key)
        await loadKnownApps()
    }

    /// Sets the editor to the known editor `key` names, or to First detected when it is
    /// `nil`, then reads the section again. What the core refuses is thrown, with its
    /// message.
    public func setEditor(_ key: String?) async throws {
        _ = try await runningCore().setEditor(key: key)
        await loadKnownApps()
    }

    /// Opens the session `reference` names in the browser: a worktree session's session
    /// URL, or a single session's main checkout URL. The core decides whether it can;
    /// `openProblem` shows what it refused.
    public func openInBrowser(session reference: String) async {
        await open { _ = try await $0.openSession(session: reference) }
    }

    /// Opens the main checkout URL of `project` in the browser; `openProblem` shows what the
    /// core refused.
    public func openMainCheckout(project: String) async {
        await open { _ = try await $0.openMainCheckout(project: project) }
    }

    /// Opens a checkout in the editor: `target` is `<project>` for the main checkout or
    /// `<project>/<slug>` for the session's own; with `path`, that file or folder inside it.
    /// `openProblem` shows what the core refused.
    public func openInEditor(_ target: String, path: String? = nil) async {
        await open { _ = try await $0.openInEditor(target: target, path: path) }
    }

    /// Runs `call`, which opens something outside Dailies, keeping why it failed in
    /// `openProblem`. Leaves the selection as it is.
    private func open(_ call: (any DailiesCoreProtocol) async throws -> Void) async {
        do {
            try await call(try runningCore())
        } catch {
            openProblem = message(of: error)
        }
    }
}

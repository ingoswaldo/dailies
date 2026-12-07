import DailiesBindings
import Foundation

/// What Settings › Domains & HTTPS shows (EN-6): the settings with the session URL port,
/// clean URLs as the core finds the system, and the certificate authority's trust.
public struct Domains: Equatable, Sendable {
    public var settings: SettingsView
    public var cleanUrls: CleanUrlsView
    public var authority: CertificateAuthorityView

    public init(settings: SettingsView, cleanUrls: CleanUrlsView, authority: CertificateAuthorityView) {
        self.settings = settings
        self.cleanUrls = cleanUrls
        self.authority = authority
    }
}

/// Settings › Domains & HTTPS, as the core last said.
public enum DomainsLoad: Equatable, Sendable {
    case loading
    case loaded(Domains)
    /// Why the core couldn't say.
    case failed(String)
}

/// What only the app can do for clean URLs (ADR-0014): register its `LaunchAgent`, which
/// launchd gives port 443, and run the admin command that writes or removes
/// `/etc/resolver/localhost`. The core says what to run and checks the result.
public protocol CleanUrlsSystem: Sendable {
    /// Registers Dailies' `LaunchAgent`, afresh if it already is: a socket that lost port
    /// 443 to another program stays dead until it is registered again.
    func registerAgent() async throws
    /// Unregisters the `LaunchAgent`, which frees port 443. Nothing to do when it isn't.
    func unregisterAgent() async throws
    /// Runs `command` as root after the system's admin password prompt, which says `why`.
    /// Throws `CleanUrlsCancelled` when the user cancels it.
    func runAsAdmin(_ command: String, why: String) async throws
}

/// The user cancelled the admin password prompt.
public struct CleanUrlsCancelled: Error, Equatable, Sendable {
    public init() {}
}

extension HostModel {
    /// Reads Settings › Domains & HTTPS again: when the section appears, and after each change.
    /// Waits for the host while it starts, and shows why it didn't start.
    public func loadDomains() async {
        switch state {
        case .starting: return
        case .failed(let why), .anotherHostRunning(let why): domains = .failed(why)
        case .running:
            guard let core else { return }
            do {
                let settings = try await core.settings()
                let cleanUrls = try await core.cleanUrls()
                let authority = try await core.certificateAuthority()
                domains = .loaded(Domains(settings: settings, cleanUrls: cleanUrls, authority: authority))
            } catch {
                domains = .failed(message(of: error))
            }
        }
    }

    /// Sets the session URL port, which applies when Dailies next starts. What the core
    /// refuses is thrown, with its message, and nothing changes.
    public func setSessionUrlPort(_ port: UInt16) async throws {
        _ = try await runningCore().setSessionUrlPort(port: port)
        await loadDomains()
    }

    /// Sets the port the clean URLs resolver answers on. The core refuses it while clean URLs
    /// are on; what it refuses is thrown, with its message, and nothing changes.
    public func setResolverPort(_ port: UInt16) async throws {
        _ = try await runningCore().setResolverPort(port: port)
        await loadDomains()
    }

    /// Set up clean URLs…: the core checks port 443 and starts its resolver; the app
    /// registers its `LaunchAgent` unless another program has port 443 and, on macOS 14 and
    /// 15, runs the admin command the core gives; then the core checks that names resolve and
    /// turns clean URLs on. When a step fails or the prompt is cancelled, what was done is
    /// undone, the setting stays as it was, and `domainsProblem` says why.
    public func setUpCleanUrls() async {
        await changeDomains(cancelled: Self.setupCancelled) { core in
            let system = try self.requireCleanUrlsSystem()
            let wasOn = try await core.cleanUrls().on
            let prepared = try await core.prepareCleanUrls()
            var registered = false
            var installed = false
            do {
                if prepared.takePort443 {
                    try await system.registerAgent()
                    registered = true
                }
                if let command = prepared.installCommand {
                    try await system.runAsAdmin(command, why: Self.installWhy)
                    installed = true
                }
                _ = try await core.finishCleanUrls()
            } catch {
                if installed, let command = try? await core.cleanUrls().removeCommand {
                    try? await system.runAsAdmin(command, why: Self.undoWhy)
                }
                if registered && !wasOn { try? await system.unregisterAgent() }
                _ = try? await core.cancelCleanUrls()
                throw error
            }
        }
    }

    /// Turn off clean URLs: the admin command that removes `/etc/resolver/localhost`, when
    /// it is there, then the `LaunchAgent` goes, then the core turns clean URLs off. When the
    /// prompt is cancelled or a step fails, clean URLs stay on and `domainsProblem` says why.
    public func turnOffCleanUrls() async {
        await changeDomains(cancelled: Self.turnOffCancelled) { core in
            let system = try self.requireCleanUrlsSystem()
            if let command = try await core.cleanUrls().removeCommand {
                try await system.runAsAdmin(command, why: Self.removeWhy)
            }
            try await system.unregisterAgent()
            _ = try await core.turnOffCleanUrls()
        }
    }

    /// Reinstall certificate: stops trusting the certificate authority, then trusts it again.
    public func reinstallCertificate() async {
        await changeDomains { core in
            _ = try await core.untrust()
            _ = try await core.trust()
        }
    }

    /// Runs `change` with the core, one change at a time, then reads the section again. Why
    /// it failed is kept in `domainsProblem`: `cancelled` when the user cancelled the admin
    /// password prompt, otherwise what the core or the system said.
    private func changeDomains(
        cancelled: String = "", _ change: (any DailiesCoreProtocol) async throws -> Void
    ) async {
        guard !isChangingDomains else { return }
        isChangingDomains = true
        domainsProblem = nil
        do {
            try await change(try runningCore())
        } catch is CleanUrlsCancelled {
            domainsProblem = cancelled
        } catch {
            domainsProblem = message(of: error)
        }
        isChangingDomains = false
        await loadDomains()
    }

    private func requireCleanUrlsSystem() throws -> any CleanUrlsSystem {
        guard let cleanUrlsSystem else {
            throw CoreError.Api(kind: .failed, message: "clean URLs are set up only by the Dailies app")
        }
        return cleanUrlsSystem
    }

    static let setupCancelled = "The admin password prompt was cancelled, so nothing changed."
    static let turnOffCancelled =
        "The admin password prompt was cancelled, so clean URLs stay on: /etc/resolver/localhost is still there."
    static let installWhy = "Dailies wants to make macOS resolve *.localhost session URLs, by writing /etc/resolver/localhost."
    static let undoWhy = "Dailies wants to remove /etc/resolver/localhost, as setting up clean URLs failed."
    static let removeWhy = "Dailies wants to stop macOS sending *.localhost lookups to it, by removing /etc/resolver/localhost."
}

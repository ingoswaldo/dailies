import DailiesBindings
import DailiesModel
import Foundation
import ServiceManagement

/// What only the app can do for clean URLs (ADR-0014): register Dailies' `LaunchAgent` from
/// the app bundle, whose launchd socket on port 443 relays to the proxy, and run the admin
/// commands the core gives behind the system's password prompt.
///
/// The agent's plist is `Contents/Library/LaunchAgents/dev.dailies.clean-urls.plist`
/// (`Support/LaunchAgents`), and its program `Contents/MacOS/DailiesCleanURLs`. Run from
/// `swift run` there is no bundle, so registering fails, with the system's reason.
struct MacCleanUrlsSystem: CleanUrlsSystem {
    static let plistName = "dev.dailies.clean-urls.plist"

    func registerAgent() async throws {
        let agent = SMAppService.agent(plistName: Self.plistName)
        do {
            if agent.status == .enabled {
                try await agent.unregister()
            }
            try agent.register()
        } catch {
            throw CoreError.Api(
                kind: .failed,
                message: "macOS didn't register Dailies' background item for port 443: \(error.localizedDescription)")
        }
        if agent.status == .requiresApproval {
            // Turned off in Login Items before: the user turns it on there. The core then
            // finds nothing on port 443 and says so.
            SMAppService.openSystemSettingsLoginItems()
        }
    }

    func unregisterAgent() async throws {
        let agent = SMAppService.agent(plistName: Self.plistName)
        guard agent.status == .enabled || agent.status == .requiresApproval else { return }
        do {
            try await agent.unregister()
        } catch {
            throw CoreError.Api(
                kind: .failed,
                message: "macOS didn't remove Dailies' background item for port 443: \(error.localizedDescription)")
        }
    }

    func runAsAdmin(_ command: String, why: String) async throws {
        let script = "do shell script \"\(Self.quoted(command))\" with prompt \"\(Self.quoted(why))\" "
            + "with administrator privileges"
        let (status, said) = try await Self.osascript(script)
        if status == 0 { return }
        // -128: the user cancelled the password prompt.
        if said.contains("(-128)") { throw CleanUrlsCancelled() }
        throw CoreError.Api(kind: .failed, message: "the admin command failed: \(said)")
    }

    /// `text` inside an AppleScript string literal.
    private static func quoted(_ text: String) -> String {
        text.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
    }

    /// Runs `script` with `osascript`, off the main thread, and returns its exit status and
    /// what it wrote to standard error.
    private static func osascript(_ script: String) async throws -> (Int32, String) {
        try await withCheckedThrowingContinuation { continuation in
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
            process.arguments = ["-e", script]
            let errors = Pipe()
            process.standardError = errors
            process.standardOutput = FileHandle.nullDevice
            process.terminationHandler = { process in
                let data = errors.fileHandleForReading.readDataToEndOfFile()
                let said = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                continuation.resume(returning: (process.terminationStatus, said))
            }
            do {
                try process.run()
            } catch {
                continuation.resume(throwing: error)
            }
        }
    }
}

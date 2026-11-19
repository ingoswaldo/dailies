// The clean URLs agent (EN-6, ADR-0014): the program Dailies' `LaunchAgent` runs. launchd
// binds 127.0.0.1:443 and [::1]:443 for it, as its plist's `Listeners` say
// (Support/LaunchAgents/dev.dailies.clean-urls.plist), and starts it on the first
// connection. It checks the sockets out of launchd and hands them to the core's relay,
// which passes each connection to the proxy of the Dailies host that runs now.
import CLaunch
import DailiesBindings
import Foundation

/// Writes `message` to standard error, which launchd keeps in the agent's log, and exits.
func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("dailies-clean-urls: \(message)\n".utf8))
    exit(EXIT_FAILURE)
}

// launch.h declares the array's pointer non-null, so launchd fills in a slot set aside for it,
// only on success.
let slot = UnsafeMutablePointer<UnsafeMutablePointer<Int32>>.allocate(capacity: 1)
var count = 0
let failed = launch_activate_socket("Listeners", slot, &count)
guard failed == 0, count > 0 else {
    fail("launchd gave no sockets: \(String(cString: strerror(failed)))")
}
let descriptors = slot.pointee
slot.deallocate()
let listeners = (0..<count).map { descriptors[$0] }
free(descriptors)

do {
    try runCleanUrlRelay(listeners: listeners)
} catch {
    fail("\(error)")
}

// The clean URLs agent (EN-6, ADR-0014): the program Dailies' `LaunchAgent` runs. launchd
// binds 127.0.0.1:443 and [::1]:443 for it, as its plist's `Listeners` say
// (Support/LaunchAgents/dev.dailies.clean-urls.plist), and starts it on the first
// connection. The core checks the sockets out of launchd and relays each connection to the
// proxy of the Dailies host that runs now.
import DailiesBindings
import Foundation

do {
    try runCleanUrlRelay(home: nil)
} catch {
    FileHandle.standardError.write(Data("dailies-clean-urls: \(error)\n".utf8))
    exit(EXIT_FAILURE)
}

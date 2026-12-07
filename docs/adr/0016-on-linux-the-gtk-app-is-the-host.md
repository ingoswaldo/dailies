# On Linux, the GTK app is the host

On Linux, Dailies is a GTK4 and libadwaita app, and it is the **host**, as the macOS app is ([ADR-0001](0001-one-host-process-runs-the-core.md)). The core picks the system it works on (macOS or Linux) when the host starts; what differs between them (trusting the certificate authority, detecting browsers and editors, opening a URL, opening the editor) goes through the core's platform layer.

Closing the Linux app's window quits the host, after the same confirmation the macOS app shows when quitting. The macOS app stays alive in the menu bar when its window closes; GNOME has no menu bar or tray of its own, so a Linux host without a window would keep environments and agents running where the user can't see or stop them. `dailies serve` stays the way to run Dailies without a window.

A reader might expect Windows developers who work inside WSL to be served by this app. We chose not to: Windows gets its own app (M5), and supporting WSL would be a second way to do the same thing on Windows, with its own trust, browser and editor handling to build and keep working.

## Considered Options

- **Run the Linux app under WSL, with Windows as the side that holds the browser and editor.** Rejected: it is an alternative to the Windows app, not a step towards it, and it would add a third platform to the core's platform layer.
- **Keep the Linux host alive without a window** (a background service, or a tray icon through a GNOME extension). Rejected: stock GNOME shows no tray icons, so the user would have no visible way back to a running host short of starting the app again.

## Consequences

- The core's platform layer has two platforms, macOS and Linux. Settings store browsers and editors by the same keys on both.
- Session URLs keep the proxy's port on Linux: clean URLs are macOS only for now.
- Running the Linux app under WSL isn't supported or verified.

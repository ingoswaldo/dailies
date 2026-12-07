import AppKit
import DailiesModel
import SwiftUI

/// The menu-bar item's menu: the way back to the window, what runs, and Quit.
public struct MenuBarMenu: View {
    let model: HostModel

    public init(model: HostModel) {
        self.model = model
    }
    @Environment(\.openWindow) private var openWindow

    public var body: some View {
        Button("Open Dailies") {
            openWindow(id: MainWindow.id)
            NSApp.activate()
        }
        Divider()
        Text(summary)
        Divider()
        Button("Quit Dailies") { NSApp.terminate(nil) }
            .keyboardShortcut("q")
    }

    private var summary: String {
        switch model.state {
        case .starting:
            return "Starting…"
        case .running(let snapshot):
            let running = counted(snapshot.sessions.filter(\.hasEnvironmentUp).count, "environment")
            return running.prefix(1).uppercased() + running.dropFirst() + " running"
        case .anotherHostRunning:
            return "Another Dailies host is running"
        case .failed:
            return "Dailies couldn't start"
        }
    }
}

#Preview("Menu-bar menu") {
    VStack(alignment: .leading) {
        MenuBarMenu(model: PreviewData.model())
    }
    .padding()
}

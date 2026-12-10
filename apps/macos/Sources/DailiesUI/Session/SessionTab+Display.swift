import DailiesModel
import SwiftUI

/// How a session tab reads on its tab and on its Session menu item.
extension SessionTab {
    var title: String {
        switch self {
        case .agent: "Agent"
        case .changes: "Changes"
        case .environment: "Environment"
        }
    }

    /// ⌘ and the tab's place on the screen, as Safari and Xcode number their tabs and the
    /// Linux app's Alt+1–3 do.
    var shortcut: KeyboardShortcut {
        switch self {
        case .agent: KeyboardShortcut("1")
        case .changes: KeyboardShortcut("2")
        case .environment: KeyboardShortcut("3")
        }
    }
}

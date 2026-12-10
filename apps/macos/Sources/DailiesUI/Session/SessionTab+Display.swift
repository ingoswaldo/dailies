import DailiesModel
import SwiftUI

/// How a session tab reads on its tab.
extension SessionTab {
    var title: String {
        switch self {
        case .agent: "Agent"
        case .changes: "Changes"
        case .environment: "Environment"
        }
    }
}

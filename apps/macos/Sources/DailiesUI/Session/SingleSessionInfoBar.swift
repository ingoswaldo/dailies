import DailiesDesign
import SwiftUI

/// What a single session is (prototype screen 06): no environment of its own, its agent
/// working in the main checkout.
struct SingleSessionInfoBar: View {
    /// The main checkout's path.
    let mainCheckout: String

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "shield")
                .foregroundStyle(Color(.signalSuccess))
                .accessibilityHidden(true)
            Text(
                "No environment of its own: the agent works in \(Text(tilde(mainCheckout)).monospaced()), which you run yourself. \(Text("End").bold().foregroundStyle(Color(.textSoft))) stops the agent and leaves the main checkout exactly as it is."
            )
            .fixedSize(horizontal: false, vertical: true)
        }
        .font(.system(size: 12.5))
        .foregroundStyle(Color(.textMuted))
        .lineSpacing(3)
        .padding(.vertical, 10)
        .padding(.horizontal, 24)
        .frame(maxWidth: .infinity, alignment: .leading)
        .bottomBorder()
    }
}

#Preview("Single session info bar") {
    SingleSessionInfoBar(mainCheckout: "/Users/me/Code/shop")
        .frame(width: 700)
        .background(Color(.surfaceApp))
}

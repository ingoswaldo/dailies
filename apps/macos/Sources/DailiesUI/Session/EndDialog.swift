import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// End… for a single session: its agent stops and the session leaves Dailies, while the
/// main checkout stays exactly as it is. Ending deletes nothing, but the agent's terminal
/// output is lost, so it always asks.
struct EndDialog: View {
    let model: HostModel
    let session: SessionView
    @Environment(\.dismiss) private var dismiss
    @State private var isEnding = false
    @State private var problem: String?

    var body: some View {
        ConfirmationSheet(
            title: "End \(session.name)?", confirmTitle: "End", isDestructive: true, isRunning: isEnding,
            problem: problem, confirm: end
        ) {
            VStack(alignment: .leading, spacing: 8) {
                ConfirmationLine(
                    systemImage: "terminal",
                    text: Text(
                        session.hasAgentRunning
                            ? "Its agent stops and its terminal output is lost." : "Its agent isn't running."))
                ConfirmationLine(systemImage: "rectangle.portrait.and.arrow.right", text: Text("The session leaves Dailies."))
                if let mainCheckout = session.mainCheckout {
                    ConfirmationLine(
                        systemImage: "checkmark.shield", colour: .signalSuccess,
                        text: Text(
                            "The main checkout \(Text(tilde(mainCheckout)).monospaced()) stays exactly as it is: its files, branch and uncommitted changes."
                        ))
                }
            }
        }
    }

    private func end() {
        isEnding = true
        problem = nil
        Task {
            defer { isEnding = false }
            do {
                try await model.endSession(session.reference)
                dismiss()
            } catch {
                problem = message(of: error)
            }
        }
    }
}

#Preview("End") {
    EndDialog(model: PreviewData.model(), session: PreviewData.singleSession)
        .padding(24)
        .background(Color(.surfaceBackdrop))
}

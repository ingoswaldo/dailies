import DailiesDesign
import DailiesModel
import SwiftUI

/// A dialog that asks before a session outcome runs: the question, what happens, then
/// Cancel and the outcome's own button, which runs `confirm`. Cancel is the default button
/// and Escape's, so Return alone never confirms. While `confirm` runs its button shows
/// progress and nothing closes the dialog; once it succeeds the dialog closes, and why it
/// failed shows above the buttons.
struct ConfirmationSheet<Content: View>: View {
    let title: String
    /// The outcome's button: `Stop`, `End`.
    let confirmTitle: String
    let isDestructive: Bool
    let confirm: () async throws -> Void
    @ViewBuilder let content: () -> Content
    @Environment(\.dismiss) private var dismiss
    @State private var isRunning = false
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            DialogHeader(title) { dismiss() }
                .disabled(isRunning)
            VStack(alignment: .leading, spacing: 14) {
                content()
                if let problem {
                    Text(problem)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .box(.error)
                }
            }
            .font(.system(size: 13))
            .frame(maxWidth: .infinity, alignment: .leading)
            .dialogBody()
            HStack(spacing: 10) {
                Spacer()
                Button("Cancel") { dismiss() }
                    .buttonStyle(.secondary)
                    .keyboardShortcut(.defaultAction)
                    .disabled(isRunning)
                Button(action: run) {
                    HStack(spacing: 8) {
                        if isRunning { ProgressView().controlSize(.small) }
                        Text(confirmTitle)
                    }
                }
                .buttonStyle(isDestructive ? DailiesButtonStyle.danger : .secondary)
                .disabled(isRunning)
            }
            .controlSize(.large)
            .dialogFooter()
        }
        .frame(width: 540)
        .dialogSheet()
        .interactiveDismissDisabled(isRunning)
        .cancelsOnEscape(isEnabled: !isRunning) { dismiss() }
    }

    private func run() {
        isRunning = true
        problem = nil
        Task {
            defer { isRunning = false }
            do {
                try await confirm()
                dismiss()
            } catch {
                problem = message(of: error)
            }
        }
    }
}

/// One thing a confirmation says happens, after its symbol.
struct ConfirmationLine: View {
    let systemImage: String
    var colour: ColorToken = .textMuted
    let text: Text

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: systemImage)
                .foregroundStyle(Color(colour))
                .frame(width: 16)
                .accessibilityHidden(true)
            text
                .foregroundStyle(Color(.textPrimary))
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

#Preview("Confirmation") {
    ConfirmationSheet(title: "Stop checkout-v2?", confirmTitle: "Stop", isDestructive: false, confirm: {}) {
        ConfirmationLine(systemImage: "gearshape.2", text: Text("Its processes"))
    }
    .padding(24)
    .background(Color(.surfaceBackdrop))
}

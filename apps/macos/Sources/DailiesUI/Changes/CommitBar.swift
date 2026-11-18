import DailiesDesign
import DailiesModel
import SwiftUI

/// The commit box under the uncommitted changes (the prototype's commit form): a message
/// and Commit, enabled once something is staged and the message isn't empty. A failed
/// commit, a failing hook's output included, shows under it.
struct CommitBar: View {
    /// Files with staged changes.
    let staged: Int
    /// Commits with the message; throws what went wrong.
    let commit: (String) async throws -> Void
    @State private var message = ""
    @State private var isCommitting = false
    @State private var failure: String?

    private var canCommit: Bool {
        staged > 0 && !message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !isCommitting
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let failure {
                ScrollView(.vertical) {
                    Text(failure)
                        .font(.system(size: 12, design: .monospaced))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(12)
                }
                .frame(maxHeight: 140)
                .fixedSize(horizontal: false, vertical: true)
                .box(.error)
            }
            HStack(spacing: 10) {
                TextField("Commit message", text: $message, axis: .vertical)
                    .lineLimit(1...4)
                    .textFieldStyle(.field)
                    .onSubmit(submit)
                Button(staged > 0 ? "Commit \(counted(staged, "file"))" : "Commit", action: submit)
                    .buttonStyle(.secondary)
                    .controlSize(.large)
                    .disabled(!canCommit)
                    .help(staged > 0 ? "Commit the staged files" : "Stage the files to commit first")
            }
        }
        .padding(.horizontal, 24)
        .padding(.vertical, 14)
        .background(Color(.surfaceSidebar))
        .edgeBorder(.top)
    }

    private func submit() {
        guard canCommit else { return }
        isCommitting = true
        Task {
            defer { isCommitting = false }
            do {
                try await commit(message)
                message = ""
                failure = nil
            } catch {
                failure = DailiesModel.message(of: error)
            }
        }
    }
}

#Preview("Commit box") {
    CommitBar(staged: 2) { _ in }
        .frame(width: 900)
}

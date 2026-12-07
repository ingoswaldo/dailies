import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// What the commit box asks the core to do for its session.
struct CommitActions {
    /// Commits with the message; throws what went wrong.
    let commit: (String) async throws -> Void
    /// Commits with the message, then pushes; throws what went wrong with the commit, and
    /// returns why the push failed after the commit went in.
    let commitAndPush: (String) async throws -> String?
    /// Pushes the branch; throws what went wrong.
    let push: () async throws -> Void
}

/// The commit box at the foot of the Changes tab (the prototype's commit form). Under the
/// uncommitted changes: a message, Commit and Commit & push, enabled once something is
/// staged and the message isn't empty. In either view: Push whenever the branch has
/// something to push (RV-8), staged files or not, so an agent's own commits can be pushed.
/// A failed commit or push, a failing hook's output or git's own words included, shows
/// above it, as does why Dailies won't push.
struct CommitBar: View {
    /// Files with staged changes; `nil` in the branch view, which has no commit form.
    let staged: Int?
    /// What pushing the branch would send; `nil` when there is nothing to push.
    let push: PushView?
    let actions: CommitActions
    @State private var message = ""
    @State private var isWorking = false
    @State private var failure: String?

    private var canCommit: Bool {
        (staged ?? 0) > 0 && !message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !isWorking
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
            if let refused = push?.refused {
                Text("Can't push: \(refused)")
                    .font(.system(size: 12.5))
                    .foregroundStyle(Color(.textMuted))
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: 10) {
                if let staged {
                    commitForm(staged: staged)
                } else {
                    Spacer(minLength: 0)
                }
                if let push {
                    Button(push.label, action: pushBranch)
                        .buttonStyle(.primary)
                        .controlSize(.large)
                        .disabled(isWorking || push.refused != nil)
                        .help(push.help)
                }
            }
        }
        .padding(.horizontal, 24)
        .padding(.vertical, 14)
        .background(Color(.surfaceSidebar))
        .edgeBorder(.top)
    }

    @ViewBuilder
    private func commitForm(staged: Int) -> some View {
        TextField("Commit message", text: $message, axis: .vertical)
            .lineLimit(1...4)
            .textFieldStyle(.field)
            .onSubmit(commit)
        Button(staged > 0 ? "Commit \(counted(staged, "file"))" : "Commit", action: commit)
            .buttonStyle(.secondary)
            .controlSize(.large)
            .disabled(!canCommit)
            .help(staged > 0 ? "Commit the staged files" : "Stage the files to commit first")
        Button("Commit & push", action: commitAndPush)
            .buttonStyle(.secondary)
            .controlSize(.large)
            .disabled(!canCommit || push?.refused != nil)
            .help(push?.refused ?? (staged > 0 ? "Commit the staged files, then push the branch" : "Stage the files to commit first"))
    }

    private func commit() {
        guard canCommit else { return }
        work {
            try await actions.commit(message)
            message = ""
            failure = nil
        }
    }

    private func commitAndPush() {
        guard canCommit, push?.refused == nil else { return }
        work {
            let pushFailure = try await actions.commitAndPush(message)
            // The commit went in either way, so its message is done with.
            message = ""
            failure = pushFailure
        }
    }

    private func pushBranch() {
        guard !isWorking, push != nil, push?.refused == nil else { return }
        work {
            try await actions.push()
            failure = nil
        }
    }

    /// Runs `action` with the buttons disabled, showing what it throws.
    private func work(_ action: @escaping () async throws -> Void) {
        isWorking = true
        Task {
            defer { isWorking = false }
            do {
                try await action()
            } catch {
                failure = DailiesModel.message(of: error)
            }
        }
    }
}

#Preview("Commit box") {
    let actions = CommitActions(commit: { _ in }, commitAndPush: { _ in nil }, push: {})
    VStack(spacing: 0) {
        CommitBar(staged: 2, push: PreviewData.push, actions: actions)
        CommitBar(staged: 0, push: PreviewData.refusedPush, actions: actions)
        CommitBar(staged: nil, push: PreviewData.push, actions: actions)
    }
    .frame(width: 900)
}

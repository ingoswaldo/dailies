import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The Keep dialog (prototype screens 09, 10 and 11): reads the Keep check, shows where the
/// merge runs and whether the main checkout is ready, then keeps the session with the
/// strategy, messages and clean-up items picked, and shows what keeping did. The core
/// decides everything; this view shows what it returns and sends what the user picked. In a
/// `pull-request` project Keep merges nothing: it goes ahead once the pull request is
/// merged, or once the user confirms it was when the code host can't be asked.
struct KeepDialog: View {
    let model: HostModel
    /// `<project>/<slug>`.
    let session: String
    @Environment(\.dismiss) private var dismiss

    @State private var check: KeepCheckView?
    @State private var kept: KeptView?
    /// Why the Keep check couldn't be read.
    @State private var checkProblem: String?
    /// `squash`, `merge` or `rebase`.
    @State private var strategy = "squash"
    @State private var squashMessage = ""
    @State private var commitMessage = ""
    /// The user confirms the branch was merged on the code host, when the core asks.
    @State private var isMergeConfirmed = false
    @State private var selection: KeepSelection?
    @State private var isKeeping = false
    @State private var isChecking = false
    /// Merging conflicts: nothing changed.
    @State private var conflict: KeepConflictView?
    /// Whether the agent was asked to rebase.
    @State private var askedAgent = false
    /// A `before_delete` hook failed after the merge: its output.
    @State private var hookFailure: String?
    /// Why keeping, ending a single session or asking the agent failed.
    @State private var problem: String?

    /// `check` seeds the dialog once, for previews; the dialog reads the core's either way.
    init(model: HostModel, session: String, check: KeepCheckView? = nil) {
        self.model = model
        self.session = session
        _check = State(initialValue: check)
        _squashMessage = State(initialValue: check?.squashMessage ?? "")
        _selection = State(initialValue: check.map { KeepSelection(items: $0.cleanup) })
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let kept {
                KeptSummary(kept: kept) { dismiss() }
            } else {
                DialogHeader(title, subtitle: subtitle) { dismiss() }
                    .disabled(isKeeping)
                // As tall as its content, scrolling only once that is taller than the dialog.
                ViewThatFits(in: .vertical) {
                    form
                    ScrollView { form }
                }
                footer
            }
        }
        .frame(width: 620)
        .frame(maxHeight: 820)
        .dialogSheet()
        .interactiveDismissDisabled(isKeeping)
        .task { await readCheck() }
    }

    // MARK: Header

    private var title: String {
        "Keep \(check?.branch ?? session)"
    }

    private var subtitle: Text? {
        guard let check else { return nil }
        let base = Text(check.baseBranch).monospaced()
        if check.landing == .pullRequest {
            guard let pullRequest = check.pullRequest else {
                return Text("Lands in \(base) through its pull request, so Keep merges nothing")
            }
            return Text("Lands in \(base) through #\(pullRequest.number), so Keep merges nothing, then cleans up")
        }
        if check.isMerged {
            return Text("Merged into \(base); only the clean-up is left")
        }
        return Text(
            "Merge into \(base), then clean up · \(counted(Int(check.commits), "commit")) · \(counted(Int(check.files), "file")) · "
        )
            + Text("+\(check.added)").foregroundStyle(Color(.signalSuccess))
            + Text(" −\(check.removed)").foregroundStyle(Color(.signalDanger))
    }

    // MARK: Body

    private var form: some View {
        VStack(alignment: .leading, spacing: 16) {
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .dialogBody()
    }

    @ViewBuilder
    private var content: some View {
        if let check {
            notices(check)
            if check.isMerged {
                cleanUp(check)
            } else if !check.canKeep {
                RefusedSection(check: check, endSession: endSession)
            } else {
                ready(check)
            }
        } else if let checkProblem {
            Text(checkProblem).padding(12).frame(maxWidth: .infinity, alignment: .leading).box(.error)
        } else {
            ProgressView("Reading the Keep check…").frame(maxWidth: .infinity)
        }
    }

    /// What keeping last said: a conflict, a failing hook, or another problem.
    @ViewBuilder
    private func notices(_ check: KeepCheckView) -> some View {
        if let conflict {
            ConflictBox(conflict: conflict, askedAgent: askedAgent) { await askAgent() }
        }
        if let hookFailure {
            VStack(alignment: .leading, spacing: 10) {
                Text("The merge is done, but a before_delete hook failed, so nothing was removed:")
                    .fontWeight(.medium)
                Text(hookFailure)
                    .font(.system(size: 12, design: .monospaced))
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                Button("Clean up without the hooks") { Task { await keep(skippingHooks: true) } }
                    .buttonStyle(.secondary)
                    .disabled(isKeeping)
            }
            .font(.system(size: 13))
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.error)
        }
        if let problem {
            Text(problem)
                .font(.system(size: 13))
                .fixedSize(horizontal: false, vertical: true)
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .box(.error)
        }
    }

    @ViewBuilder
    private func ready(_ check: KeepCheckView) -> some View {
        if check.landing == .pullRequest {
            landed(check)
        } else {
            merging(check)
        }
    }

    /// A `pull-request` project: the pull request is merged, or the user confirms it was.
    @ViewBuilder
    private func landed(_ check: KeepCheckView) -> some View {
        if let reason = check.confirmMerged {
            VStack(alignment: .leading, spacing: 10) {
                Text("\(reason).")
                    .fixedSize(horizontal: false, vertical: true)
                HStack(spacing: 8) {
                    Checkbox("Merged on the code host", state: isMergeConfirmed ? .on : .off) {
                        isMergeConfirmed.toggle()
                    }
                    Text("\(Text(check.branch).monospaced()) was merged into \(Text(check.baseBranch).monospaced()) on the code host")
                }
            }
            .font(.system(size: 13))
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.warning)
        } else if let pullRequest = check.pullRequest {
            HStack(alignment: .top, spacing: 12) {
                Image(systemName: "checkmark")
                    .foregroundStyle(Color(.signalSuccess))
                    .accessibilityHidden(true)
                Text("#\(pullRequest.number) is merged on the code host, so Keep merges nothing: it only cleans up.")
                    .fixedSize(horizontal: false, vertical: true)
            }
            .font(.system(size: 13))
            .padding(.vertical, 12)
            .padding(.horizontal, 16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.success)
        }
        cleanUp(check)
    }

    @ViewBuilder
    private func merging(_ check: KeepCheckView) -> some View {
        if check.isNothingToMerge {
            Text("The branch has nothing to merge, so keeping it only cleans up.")
                .font(.system(size: 13))
                .foregroundStyle(Color(.textMuted))
        } else {
            Field(label: "Strategy", problem: nil) {
                HStack(spacing: 24) {
                    Radio("Squash", detail: "default", isOn: strategy == "squash") { strategy = "squash" }
                    Radio(
                        "Merge commit", detail: "keeps the \(counted(Int(check.commits), "commit"))",
                        isOn: strategy == "merge"
                    ) { strategy = "merge" }
                    Radio("Rebase", isOn: strategy == "rebase") { strategy = "rebase" }
                }
                .padding(.top, 4)
            }
            if strategy == "squash" {
                Field(label: "Squash message", problem: nil) {
                    TextEditor(text: $squashMessage)
                        .font(.system(size: 13))
                        .fieldEditor(minHeight: 64)
                }
            }
        }
        if !check.uncommitted.isEmpty {
            Field(
                label: "\(counted(check.uncommitted.count, "session file")) \(check.uncommitted.count == 1 ? "is" : "are") uncommitted. Commit \(check.uncommitted.count == 1 ? "it" : "them") first as",
                problem: nil
            ) {
                TextField("What these changes do", text: $commitMessage)
                    .textFieldStyle(.field)
            }
        }
        MergePlaceSection(check: check)
        cleanUp(check)
    }

    @ViewBuilder
    private func cleanUp(_ check: KeepCheckView) -> some View {
        if let selection {
            CleanupSection(selection: selection) { kind in self.selection?.toggle(kind) }
        }
        Footnote(check: check)
    }

    // MARK: Footer

    private var footer: some View {
        HStack(spacing: 10) {
            if isKeeping {
                ProgressView().controlSize(.small)
                Text("Keeping…").font(.system(size: 13)).foregroundStyle(Color(.textMuted))
            }
            Spacer()
            Button("Cancel") { dismiss() }
                .buttonStyle(.secondary)
                .disabled(isKeeping)
            if let check, !check.canKeep {
                Button("Check again") { Task { await readCheck() } }
                    .buttonStyle(.secondary)
                    .disabled(isChecking)
            }
            Button(check?.isMerged == true ? "Clean up" : "Keep") { Task { await keep(skippingHooks: false) } }
                .buttonStyle(.primary)
                .disabled(!canKeep)
                .keyboardShortcut(.defaultAction)
        }
        .controlSize(.large)
        .dialogFooter()
    }

    /// Everything Keep needs is there and nothing is running.
    private var canKeep: Bool {
        guard let check, check.canKeep, !isKeeping, !isChecking, selection != nil else { return false }
        if check.isMerged { return true }
        if check.landing == .pullRequest { return check.confirmMerged == nil || isMergeConfirmed }
        if !check.uncommitted.isEmpty && commitMessage.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return false
        }
        let needsSquashMessage = strategy == "squash" && !check.isNothingToMerge
        return !needsSquashMessage || !squashMessage.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    // MARK: Actions

    /// Reads the Keep check again, keeping what the user typed and ticked.
    private func readCheck() async {
        isChecking = true
        defer { isChecking = false }
        do {
            let read = try await model.keepCheck(of: session)
            if check == nil || squashMessage.isEmpty { squashMessage = read.squashMessage }
            if selection?.items != read.cleanup { selection = KeepSelection(items: read.cleanup) }
            check = read
            checkProblem = nil
        } catch where check == nil {
            checkProblem = message(of: error)
        } catch {
            problem = message(of: error)
        }
    }

    private func keep(skippingHooks: Bool) async {
        guard let check, let selection else { return }
        isKeeping = true
        conflict = nil
        hookFailure = nil
        problem = nil
        askedAgent = false
        defer { isKeeping = false }
        // An untouched squash message lets the core name the commit it is about to make.
        let message = strategy == "squash" && squashMessage != check.squashMessage ? squashMessage : nil
        let choices = KeepChoices(
            strategy: strategy, message: message,
            commitMessage: check.uncommitted.isEmpty ? nil : commitMessage,
            leave: selection.leave, skipBeforeDelete: skippingHooks,
            mergedConfirmed: check.landing == .pullRequest && isMergeConfirmed)
        do {
            switch try await model.keep(session, choices: choices) {
            case .kept(let kept): self.kept = kept
            case .conflict(let conflict): self.conflict = conflict
            }
        } catch CoreError.Api(.hookFailed, let message) {
            hookFailure = message
            await readCheck()
        } catch {
            problem = DailiesModel.message(of: error)
            await readCheck()
        }
    }

    private func askAgent() async {
        do {
            _ = try await model.askAgentToRebase(session)
            askedAgent = true
        } catch {
            problem = message(of: error)
        }
    }

    private func endSession(_ reference: String) async {
        do {
            try await model.endSession(reference)
            await readCheck()
        } catch {
            problem = message(of: error)
        }
    }
}

#Preview("Keep · ready") {
    KeepDialog(model: PreviewData.model(), session: "shop/checkout-v2", check: PreviewData.keepCheck)
}

#Preview("Keep · pull request merged") {
    KeepDialog(model: PreviewData.model(), session: "shop/checkout-v2", check: PreviewData.landedKeepCheck)
}

#Preview("Keep · confirm the merge") {
    KeepDialog(model: PreviewData.model(), session: "shop/checkout-v2", check: PreviewData.unconfirmedKeepCheck)
}

#Preview("Keep · refused") {
    KeepDialog(model: PreviewData.model(), session: "shop/checkout-v2", check: PreviewData.refusedKeepCheck)
}

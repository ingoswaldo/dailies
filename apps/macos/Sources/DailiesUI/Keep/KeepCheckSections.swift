import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Where the merge runs (screen 09): the main checkout with its preconditions, all passed,
/// or the line saying Dailies merges without a checkout.
struct MergePlaceSection: View {
    let check: KeepCheckView

    var body: some View {
        switch check.place {
        case .mainCheckout:
            VStack(alignment: .leading, spacing: 8) {
                MainCheckoutLabel(path: check.mainCheckout)
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(check.preconditions, id: \.kind) { precondition in
                        HStack(spacing: 12) {
                            Mark(isPassed: precondition.isPassed)
                            PreconditionText(precondition: precondition, base: check.baseBranch).title
                        }
                    }
                }
                .font(.system(size: 13))
                .padding(.vertical, 12)
                .padding(.horizontal, 16)
                .frame(maxWidth: .infinity, alignment: .leading)
                .checkRow()
            }
        case .withoutCheckout:
            (Text(check.baseBranch).monospaced()
                + Text(" isn't checked out anywhere, so Dailies merges without a checkout."))
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(Color(.textMuted))
                .fixedSize(horizontal: false, vertical: true)
        case nil:
            EmptyView()
        }
    }
}

/// "The merge runs in the main checkout ~/Code/shop", the path in mono.
private struct MainCheckoutLabel: View {
    let path: String

    var body: some View {
        (Text("The merge runs in the main checkout ") + Text(tilde(path)).monospaced().fontWeight(.regular))
            .font(.system(size: 12, weight: .semibold))
            .foregroundStyle(Color(.textMuted))
    }
}

/// Why Dailies can't keep the session yet (screen 10): the banner, then each precondition,
/// a failed one in red with what to do, or what blocks Keep. Nothing has changed.
struct RefusedSection: View {
    let check: KeepCheckView
    let endSession: (String) async -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(alignment: .top, spacing: 12) {
                Image(systemName: "exclamationmark.triangle")
                    .foregroundStyle(Color(.accentIcon))
                    .accessibilityHidden(true)
                Text(banner).fixedSize(horizontal: false, vertical: true)
            }
            .font(.system(size: 13))
            .padding(.vertical, 12)
            .padding(.horizontal, 16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.error)
            if let blocked = check.blocked {
                HStack(alignment: .top, spacing: 12) {
                    Mark(isPassed: false)
                    Text(blocked).fixedSize(horizontal: false, vertical: true)
                }
                .font(.system(size: 13))
                .padding(.vertical, 12)
                .padding(.horizontal, 16)
                .frame(maxWidth: .infinity, alignment: .leading)
                .checkRow(isFailed: true)
            } else if check.place == .mainCheckout {
                VStack(alignment: .leading, spacing: 8) {
                    MainCheckoutLabel(path: check.mainCheckout)
                    ForEach(check.preconditions, id: \.kind) { precondition in
                        PreconditionRow(precondition: precondition, base: check.baseBranch, endSession: endSession)
                    }
                }
                (Text("If ") + Text(check.baseBranch).monospaced()
                    + Text(" isn't checked out anywhere, Dailies merges without a checkout and none of these apply."))
                    .font(.system(size: 12.5))
                    .foregroundStyle(Color(.textMuted))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var banner: String {
        if check.blocked != nil {
            "Dailies can't keep this session. Nothing has changed."
        } else {
            "Dailies can't keep this session yet. It merges inside your main checkout, and the main checkout isn't ready. Nothing has changed."
        }
    }
}

/// One precondition as its own row: what it found, and for a failed one what to do, with
/// End for an active single session.
private struct PreconditionRow: View {
    let precondition: PreconditionView
    let base: String
    let endSession: (String) async -> Void
    @State private var isEnding = false

    var body: some View {
        let text = PreconditionText(precondition: precondition, base: base)
        HStack(alignment: .top, spacing: 12) {
            Mark(isPassed: precondition.isPassed)
            VStack(alignment: .leading, spacing: 3) {
                text.title.foregroundStyle(Color(.textPrimary))
                if let fix = text.fix {
                    Text(fix)
                        .font(.system(size: 12.5))
                        .foregroundStyle(Color(.textMuted))
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            Spacer(minLength: 0)
            ForEach(endable, id: \.session) { single in
                Button("End") {
                    Task {
                        isEnding = true
                        await endSession(single.session)
                        isEnding = false
                    }
                }
                .buttonStyle(.secondary)
                .controlSize(.small)
                .disabled(isEnding)
                .accessibilityLabel("End \(single.name)")
            }
        }
        .font(.system(size: 13))
        .padding(.vertical, 12)
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .checkRow(isFailed: !precondition.isPassed)
    }

    /// The active single sessions End can end.
    private var endable: [ActiveSingleView] {
        precondition.kind == .noActiveSingleSession ? precondition.sessions : []
    }
}

/// What a precondition says: its line, with branch names and paths in mono, and the fix
/// for a failed one.
private struct PreconditionText {
    let precondition: PreconditionView
    let base: String

    var title: Text {
        let mono = { (text: String) in Text(text).monospaced() }
        switch precondition.kind {
        case .onBaseBranch:
            guard let instead = precondition.instead else {
                return Text("On ") + mono(base) + Text(", the base branch")
            }
            let on = precondition.isDetached ? Text("Detached at ") + mono(instead) : Text("On ") + mono(instead)
            return on + Text(", not the base branch ") + mono(base)
        case .noUncommittedChanges:
            if precondition.isPassed { return Text("No uncommitted changes") }
            return Text("\(counted(precondition.files.count, "uncommitted change")): ")
                + mono(precondition.files.joined(separator: ", "))
        case .noActiveSingleSession:
            if precondition.isPassed { return Text("No active single session") }
            let names = precondition.sessions.map(\.name).joined(separator: ", ")
            return Text(
                precondition.sessions.count == 1
                    ? "A single session is active: \(names)" : "Single sessions are active: \(names)")
        }
    }

    var fix: String? {
        guard !precondition.isPassed else { return nil }
        return switch precondition.kind {
        case .onBaseBranch: "Switch it to \(base) yourself; Dailies never changes the main checkout's branch."
        case .noUncommittedChanges: "Commit or stash them first."
        case .noActiveSingleSession: "End it first, so its agent isn't editing while the merge runs."
        }
    }
}

/// A precondition's check mark: green when it passed, a red cross when it didn't.
private struct Mark: View {
    let isPassed: Bool

    var body: some View {
        Image(systemName: isPassed ? "checkmark" : "xmark")
            .font(.system(size: 11, weight: .bold))
            .foregroundStyle(Color(isPassed ? .signalSuccess : .signalDanger))
            .frame(width: 14, height: 18)
            .accessibilityLabel(isPassed ? "Passed" : "Failed")
    }
}

/// "Then clean up": a checkbox row per clean-up item, its name in mono underneath. The
/// processes are always ticked, as a kept session leaves Dailies.
struct CleanupSection: View {
    let selection: KeepSelection
    let toggle: (String) -> Void

    var body: some View {
        Field(label: "Then clean up", problem: nil) {
            VStack(spacing: 10) {
                ForEach(selection.items, id: \.kind) { item in
                    row(item)
                }
            }
        }
    }

    private func row(_ item: CleanupItemView) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Checkbox(title(item), state: selection.isTicked(item.kind) ? .on : .off) { toggle(item.kind) }
                .disabled(item.isRequired)
                .padding(.top, 2)
            VStack(alignment: .leading, spacing: 3) {
                Text(title(item))
                    .font(.system(size: 13))
                    .foregroundStyle(Color(.textPrimary))
                if let name = item.name {
                    Text(item.kind == "worktree" ? tilde(name) : name)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(Color(.textFaint))
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .textSelection(.enabled)
                }
                if item.isRequired {
                    Text("A kept session leaves Dailies, so its processes stop.")
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.textFaint))
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, 12)
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .checkRow()
    }

    private func title(_ item: CleanupItemView) -> String {
        switch item.kind {
        case "processes": item.name == nil ? "Stop the processes" : "Stop the processes and remove the session URL"
        case "database": "Drop the session database"
        case "worktree": "Remove the worktree"
        case "branch": "Delete the branch"
        default: item.kind
        }
    }
}

/// The note under the clean-up: only what Dailies created goes, never the main checkout's
/// database, and a conflict changes nothing.
struct Footnote: View {
    let check: KeepCheckView

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "checkmark.shield")
                .foregroundStyle(Color(.signalSuccess))
                .accessibilityHidden(true)
            Text(text)
                .foregroundStyle(Color(.textMuted))
                .lineSpacing(3)
                .fixedSize(horizontal: false, vertical: true)
        }
        .font(.system(size: 13))
    }

    private var text: String {
        let database = check.mainDatabase.map { "The main checkout's database \($0) is never touched." }
            ?? "The main checkout's database is never touched."
        return
            "Only resources Dailies created are removed. \(database) On a merge conflict nothing changes, and Dailies offers to ask the agent to rebase onto \(check.baseBranch)."
    }
}

/// Merging conflicts: the files, and asking the agent to rebase, or the request to copy
/// when its agent isn't running.
struct ConflictBox: View {
    let conflict: KeepConflictView
    let askedAgent: Bool
    let askAgent: () async -> Void
    @State private var isAsking = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Nothing changed: merging conflicts in")
                .fontWeight(.medium)
            VStack(alignment: .leading, spacing: 2) {
                ForEach(conflict.files, id: \.self) { file in
                    Text(file).font(.system(size: 12.5, design: .monospaced)).textSelection(.enabled)
                }
            }
            if askedAgent {
                Label("Asked the agent to rebase onto \(conflict.baseBranch).", systemImage: "checkmark")
                    .foregroundStyle(Color(.signalSuccess))
            } else if conflict.canAskAgent {
                Button("Ask the agent to rebase") {
                    Task {
                        isAsking = true
                        await askAgent()
                        isAsking = false
                    }
                }
                .buttonStyle(.secondary)
                .disabled(isAsking)
            } else {
                Text("Its agent isn't running. Send it this yourself:")
                HStack(alignment: .top, spacing: 10) {
                    Text(conflict.rebaseRequest)
                        .font(.system(size: 12.5, design: .monospaced))
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 0)
                    Button("Copy") { copyToClipboard(conflict.rebaseRequest) }
                        .buttonStyle(.secondary)
                        .controlSize(.small)
                }
            }
        }
        .font(.system(size: 13))
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .box(.error)
    }
}

extension View {
    /// A row of the Keep dialog (the prototype's `.check`): on the window background with a
    /// `line.strong` edge, or on `box.error.row` with a red edge once it failed.
    fileprivate func checkRow(isFailed: Bool = false) -> some View {
        let shape = RoundedRectangle(cornerRadius: 10)
        return background(Color(isFailed ? .boxErrorRow : .surfaceApp), in: shape)
            .overlay(shape.strokeBorder(Color(isFailed ? .boxErrorBorder : .lineStrong)))
    }
}

#Preview("Keep check sections") {
    ScrollView {
        VStack(alignment: .leading, spacing: 16) {
            MergePlaceSection(check: PreviewData.keepCheck)
            CleanupSection(selection: KeepSelection(items: PreviewData.keepCheck.cleanup)) { _ in }
            Footnote(check: PreviewData.keepCheck)
            RefusedSection(check: PreviewData.refusedKeepCheck) { _ in }
            ConflictBox(conflict: PreviewData.keepConflict, askedAgent: false) {}
        }
        .padding(24)
    }
    .frame(width: 620, height: 900)
    .background(Color(.surfacePanel))
}

import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// What keeping did (screen 11): the base branch's new commit, what was removed, left or
/// couldn't be removed, and the commands the main checkout may need, each to copy. Dailies
/// runs none of them (ADR-0004).
struct KeptSummary: View {
    let kept: KeptView
    let done: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            DialogHeader("Kept \(kept.branch)", subtitle: subtitle, close: done)
            VStack(alignment: .leading, spacing: 16) {
                removedBox
                if !kept.leftBehind.isEmpty {
                    Text("Left in place, and no longer Dailies': \(sentence(kept.leftBehind.map(described)))")
                        .font(.system(size: 13))
                        .foregroundStyle(Color(.textMuted))
                        .fixedSize(horizontal: false, vertical: true)
                }
                if !kept.failed.isEmpty {
                    failedBox
                }
                reminderBox
                ForEach(kept.reminder.commands, id: \.command) { command in
                    CommandRow(command: command)
                }
            }
            .dialogBody()
            HStack {
                Spacer()
                Button("Done", action: done)
                    .buttonStyle(.primary)
                    .controlSize(.large)
                    .keyboardShortcut(.defaultAction)
            }
            .dialogFooter()
        }
    }

    private var subtitle: Text {
        let base = Text(kept.baseBranch).monospaced()
        guard let commit = kept.commit else { return Text("Nothing to merge into \(base)") }
        let hash = Text(commit).monospaced().foregroundStyle(Color(.textHighlight))
        return switch kept.strategy {
        case "merge": Text("Merged into \(base) as \(hash)")
        case "rebase": Text("Rebased onto \(base) at \(hash)")
        default: Text("Squashed into \(base) as \(hash)")
        }
    }

    /// "Removed the processes, the session URL, the session database, the worktree and the
    /// branch." The processes always stop.
    private var removedBox: some View {
        var removed = ["the processes"]
        for resource in kept.removed {
            switch resource.kind {
            case "route": removed.append("the session URL")
            case "database": removed.append("the session database")
            case "worktree": removed.append("the worktree")
            case "branch": removed.append("the branch")
            default: removed.append(resource.name)
            }
        }
        return HStack(alignment: .top, spacing: 12) {
            Image(systemName: "checkmark")
                .foregroundStyle(Color(.signalSuccess))
                .accessibilityHidden(true)
            Text("Removed \(sentence(removed)).")
                .foregroundStyle(Color(.textPrimary))
                .fixedSize(horizontal: false, vertical: true)
        }
        .font(.system(size: 13))
        .padding(.vertical, 12)
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .box(.success)
    }

    private var failedBox: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Dailies couldn't remove everything; keep the session again to retry:")
                .fontWeight(.medium)
            ForEach(kept.failed, id: \.resource.name) { failed in
                Text("\(described(failed.resource)): \(failed.problem)")
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .font(.system(size: 13))
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .box(.error)
    }

    private var reminderBox: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "exclamationmark.triangle")
                .foregroundStyle(Color(.accentIcon))
                .accessibilityHidden(true)
            Text(kept.reminder.general)
                .lineSpacing(3)
                .fixedSize(horizontal: false, vertical: true)
        }
        .font(.system(size: 13))
        .padding(.vertical, 12)
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .box(.warning)
    }

    /// An owned resource as a sentence names it: "the worktree ~/.dailies/…".
    private func described(_ resource: OwnedView) -> String {
        switch resource.kind {
        case "route": "the session URL \(resource.name)"
        case "database": "the session database \(resource.name)"
        case "worktree": "the worktree \(tilde(resource.name))"
        case "branch": "the branch \(resource.name)"
        default: "\(resource.kind) \(resource.name)"
        }
    }
}

/// One command the main checkout may need: the command in mono, why, and Copy.
private struct CommandRow: View {
    let command: ReminderCommandView

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 10)
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(command.command)
                    .font(.system(size: 13, design: .monospaced))
                    .foregroundStyle(Color(.textPrimary))
                    .textSelection(.enabled)
                Text(command.reason)
                    .font(.system(size: 12.5))
                    .foregroundStyle(Color(.textMuted))
                    .lineLimit(2)
                    .truncationMode(.middle)
            }
            Spacer(minLength: 0)
            Button("Copy") { copyToClipboard(command.command) }
                .buttonStyle(.secondary)
                .controlSize(.small)
                .accessibilityLabel("Copy \(command.command)")
        }
        .padding(.vertical, 10)
        .padding(.horizontal, 16)
        .background(Color(.surfaceApp), in: shape)
        .overlay(shape.strokeBorder(Color(.lineStrong)))
    }
}

/// "a", "a and b", "a, b and c".
func sentence(_ items: [String]) -> String {
    switch items.count {
    case 0: ""
    case 1: items[0]
    default: items.dropLast().joined(separator: ", ") + " and " + items[items.count - 1]
    }
}

#Preview("Kept") {
    KeptSummary(kept: PreviewData.kept) {}
        .frame(width: 580)
        .dialogSheet()
        .padding(24)
        .background(Color(.surfaceBackdrop))
}

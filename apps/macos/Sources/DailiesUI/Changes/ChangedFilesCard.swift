import DailiesBindings
import DailiesDesign
import SwiftUI

/// The Changes tab's file list (the prototype's "Changed files" card): one row per file
/// with its kind letter, its path and its counts, and in the uncommitted view a staging
/// checkbox and Stage all / Unstage all.
struct ChangedFilesCard: View {
    let changes: ChangesView
    @Binding var selected: String?
    /// Stages or unstages one file, or every file when it is `nil`.
    let setStaged: (_ file: ChangedFileView?, _ staged: Bool) -> Void

    private var isUncommitted: Bool { changes.view == .uncommitted }

    /// Some file has changes left to stage.
    private var hasUnstaged: Bool { changes.files.contains { $0.staging != .staged } }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(counted(changes.files.count, "file"))
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.textMuted))
                Spacer()
                if isUncommitted, changes.stagedCount > 0 {
                    Button("Unstage all") { setStaged(nil, false) }
                        .buttonStyle(.secondary)
                        .controlSize(.small)
                }
                if isUncommitted, hasUnstaged {
                    Button("Stage all") { setStaged(nil, true) }
                        .buttonStyle(.secondary)
                        .controlSize(.small)
                }
            }
            .padding(.horizontal, 12)
            .frame(minHeight: 48)
            .bottomBorder()
            if changes.files.isEmpty {
                Text(isUncommitted ? "Nothing uncommitted" : "No changes on this branch yet")
                    .font(.system(size: 12.5))
                    .foregroundStyle(Color(.textFaint))
                    .padding(16)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                ScrollView(.vertical) {
                    LazyVStack(spacing: 0) {
                        ForEach(changes.files, id: \.path) { file in
                            FileRow(
                                file: file, isSelected: file.path == selected,
                                select: { selected = file.path },
                                toggle: isUncommitted ? { setStaged(file, file.staging != .staged) } : nil)
                        }
                    }
                    .padding(.vertical, 4)
                }
                .scrollBounceBehavior(.basedOnSize)
                // As tall as its rows, so the card hugs a short list; it scrolls once the
                // column is shorter.
                .frame(maxHeight: CGFloat(changes.files.count) * FileRow.height + 8)
            }
        }
        .card()
        .clipShape(RoundedRectangle(cornerRadius: 12))
    }
}

private struct FileRow: View {
    /// Every row's height: its path never wraps.
    static let height: CGFloat = 34

    let file: ChangedFileView
    let isSelected: Bool
    let select: () -> Void
    /// Stages or unstages the file, in the uncommitted view only.
    let toggle: (() -> Void)?

    var body: some View {
        HStack(spacing: 8) {
            if let toggle {
                Checkbox(
                    file.staging == .staged ? "Unstage \(file.path)" : "Stage \(file.path)",
                    state: file.staging.checkState, action: toggle)
            }
            Button(action: select) {
                HStack(spacing: 8) {
                    Text(file.letter)
                        .font(.system(size: 12.5, weight: .semibold, design: .monospaced))
                        .foregroundStyle(Color(file.kind.colour))
                        .frame(width: 14)
                        .help(file.kind.name)
                    Text(file.path)
                        .font(.system(size: 12.5, design: .monospaced))
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    LineCounts(file: file)
                        .font(.system(size: 11))
                }
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .help(file.oldPath.map { "\(file.path), renamed from \($0)" } ?? file.path)
            .accessibilityLabel("\(file.kind.name) \(file.path)")
            .accessibilityAddTraits(isSelected ? .isSelected : [])
        }
        .padding(.horizontal, 12)
        .frame(height: Self.height)
        .background(isSelected ? Color(.surfaceSelectedAccent) : .clear)
    }
}

/// `+42 −8` in green and red, or `binary`.
struct LineCounts: View {
    let file: ChangedFileView

    var body: some View {
        if let added = file.added, let removed = file.removed {
            HStack(spacing: 4) {
                if added > 0 || removed == 0 {
                    Text("+\(added)").foregroundStyle(Color(.signalSuccess))
                }
                if removed > 0 {
                    Text("−\(removed)").foregroundStyle(Color(.signalDanger))
                }
            }
            .monospacedDigit()
            .fixedSize()
        } else {
            Text("binary").foregroundStyle(Color(.textFaint))
        }
    }
}

extension FileKind {
    /// The colour of its letter: modified files blue, added green, deleted red.
    var colour: ColorToken {
        switch self {
        case .modified, .renamed: .signalInfoText
        case .added, .untracked: .signalSuccess
        case .deleted: .signalDanger
        }
    }

    /// What its letter stands for.
    var name: String {
        switch self {
        case .added: "Added"
        case .modified: "Modified"
        case .deleted: "Deleted"
        case .renamed: "Renamed"
        case .untracked: "Untracked"
        }
    }
}

extension Optional where Wrapped == StagingState {
    /// The checkbox of a file in this staging state: mixed when partly staged.
    fileprivate var checkState: CheckState {
        switch self {
        case .staged: .on
        case .partly: .mixed
        case .unstaged, nil: .off
        }
    }
}

#Preview("Changed files") {
    @Previewable @State var selected: String? = PreviewData.changes.files.first?.path
    ChangedFilesCard(changes: PreviewData.uncommittedChanges, selected: $selected) { _, _ in }
        .frame(width: 360, height: 420)
        .padding(24)
        .background(Color(.surfaceApp))
}

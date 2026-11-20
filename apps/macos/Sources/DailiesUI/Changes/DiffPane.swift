import DailiesBindings
import DailiesDesign
import SwiftUI

/// The diff pane of the Changes tab (the prototype's `.term` beside the file list): the
/// selected file's path, counts, Open in editor and Discard file over its hunks, unified or
/// split. The core pairs a split diff's rows; this only lays them out.
struct DiffPane: View {
    let file: ChangedFileView?
    let shown: ShownDiff?
    let layout: DiffLayout
    /// Why the diff couldn't be read.
    let problem: String?
    /// Opens the file in the editor; disabled for a deleted file, which isn't there to open.
    let openInEditor: (ChangedFileView) -> Void
    /// Discard file, in the uncommitted view only.
    let discard: (() -> Void)?

    var body: some View {
        VStack(spacing: 0) {
            if let file {
                header(file)
                Hairline(.lineTerminal)
            }
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .terminalCard()
    }

    private func header(_ file: ChangedFileView) -> some View {
        HStack(spacing: 12) {
            Text(file.path)
                .font(.system(size: 13, design: .monospaced))
                .lineLimit(1)
                .truncationMode(.middle)
                .help(file.oldPath.map { "\(file.path), renamed from \($0)" } ?? file.path)
                .textSelection(.enabled)
            Spacer(minLength: 8)
            LineCounts(file: file)
                .font(.system(size: 12))
            Button("Open in editor") { openInEditor(file) }
                .buttonStyle(.secondary)
                .controlSize(.small)
                .disabled(file.kind == .deleted)
                .help(file.kind == .deleted ? "Deleted, so there is no file to open" : "Open \(file.path) in your editor")
            if let discard {
                Button("Discard file", action: discard)
                    .buttonStyle(.danger)
                    .controlSize(.small)
            }
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 50)
        .background(Color(.surfaceSidebar))
    }

    @ViewBuilder private var content: some View {
        if file == nil {
            DiffMessage("No changes", detail: "Files the agent changes show up here as it edits.")
        } else if let problem {
            DiffMessage("Could not read the diff", detail: problem)
        } else if let shown {
            if shown.diff.binary {
                DiffMessage("Binary file", detail: "Its changes can't be shown as lines.")
            } else if shown.diff.hunks.isEmpty {
                DiffMessage("No line changes", detail: "Only the file's mode or name changed.")
            } else {
                DiffLines(rows: shown.rows(layout), truncated: shown.diff.truncated)
                    // A new file starts at the top; the same file read again keeps its place.
                    .id(shown.diff.file.path)
            }
        } else {
            ProgressView()
                .controlSize(.small)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

/// The diff's rows, scrolling, created only as they come into view.
private struct DiffLines: View {
    let rows: [DiffRow]
    let truncated: Bool

    var body: some View {
        ScrollView(.vertical) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(rows) { row in
                    switch row.content {
                    case .header(let header): HunkHeader(text: header)
                    case .line(let line): UnifiedLine(line: line)
                    case .pair(let left, let right): SplitLine(left: left, right: right)
                    }
                }
                if truncated {
                    Text("Diff truncated at 10,000 lines")
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.textFaint))
                        .padding(.horizontal, 14)
                        .padding(.vertical, 10)
                }
            }
            .font(.system(size: 12.5, design: .monospaced))
            .textSelection(.enabled)
        }
    }
}

private struct HunkHeader: View {
    let text: String

    var body: some View {
        Text(text)
            .foregroundStyle(Color(.signalInfoText))
            .lineLimit(1)
            .padding(.horizontal, 14)
            .padding(.vertical, 4)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(.diffHunkBackground))
    }
}

/// A line of a unified diff: both line numbers, its mark, its text.
private struct UnifiedLine: View {
    let line: DiffLineView

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 0) {
            LineNumber(line.old)
            LineNumber(line.new)
            Text(line.kind.mark)
                .foregroundStyle(Color(line.kind.markColour))
                .frame(width: 16)
            LineText(line: line)
        }
        .background(line.kind.background.map { Color($0) } ?? .clear)
    }
}

/// A row of a split diff: the old line on the left, the new on the right, and the empty
/// side of a line only one side has.
private struct SplitLine: View {
    let left: DiffLineView?
    let right: DiffLineView?

    var body: some View {
        HStack(alignment: .top, spacing: 0) {
            side(left, number: left?.old)
            Rectangle().fill(Color(.lineTerminal)).frame(width: 1)
            side(right, number: right?.new)
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private func side(_ line: DiffLineView?, number: UInt32?) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 0) {
            LineNumber(number)
            if let line {
                LineText(line: line)
            } else {
                Spacer(minLength: 0)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(line.map { $0.kind.background.map { Color($0) } ?? .clear } ?? Color(.surfaceSidebar))
    }
}

private struct LineNumber: View {
    let number: UInt32?

    init(_ number: UInt32?) {
        self.number = number
    }

    var body: some View {
        Text(number.map(String.init) ?? "")
            .foregroundStyle(Color(.textLineNumber))
            .frame(width: 40, alignment: .trailing)
            .padding(.trailing, 8)
            .textSelection(.disabled)
            .accessibilityHidden(number == nil)
    }
}

/// A line's text, wrapping, and a note when it is the last of a file with no newline.
private struct LineText: View {
    let line: DiffLineView

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(line.text)
                .foregroundStyle(Color(line.kind.textColour))
                .fixedSize(horizontal: false, vertical: true)
            if line.noNewline {
                Text("no newline at end of file")
                    .font(.system(size: 11))
                    .foregroundStyle(Color(.textFaint))
            }
        }
        .padding(.vertical, 2)
        .padding(.trailing, 14)
        .frame(maxWidth: .infinity, minHeight: 21, alignment: .leading)
    }
}

/// A message in the middle of the pane: no file, a binary file, a diff that failed.
private struct DiffMessage: View {
    let title: String
    let detail: String

    init(_ title: String, detail: String) {
        self.title = title
        self.detail = detail
    }

    var body: some View {
        VStack(spacing: 6) {
            Text(title)
                .font(.system(size: 14, weight: .semibold))
            Text(detail)
                .font(.system(size: 12.5))
                .foregroundStyle(Color(.textMuted))
                .multilineTextAlignment(.center)
                .textSelection(.enabled)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

extension DiffLineKind {
    fileprivate var mark: String {
        switch self {
        case .context: ""
        case .added: "+"
        case .removed: "−"
        }
    }

    fileprivate var markColour: ColorToken {
        switch self {
        case .context: .textLineNumber
        case .added: .signalSuccess
        case .removed: .signalDanger
        }
    }

    fileprivate var textColour: ColorToken {
        switch self {
        case .context: .textCode
        case .added: .diffAddedText
        case .removed: .diffRemovedText
        }
    }

    fileprivate var background: ColorToken? {
        switch self {
        case .context: nil
        case .added: .diffAddedBackground
        case .removed: .diffRemovedBackground
        }
    }
}

#Preview("Unified") {
    DiffPane(
        file: PreviewData.diff.file, shown: ShownDiff(PreviewData.diff), layout: .unified, problem: nil,
        openInEditor: { _ in }, discard: {}
    )
    .padding(24)
    .frame(width: 900, height: 520)
    .background(Color(.surfaceApp))
}

#Preview("Split") {
    DiffPane(
        file: PreviewData.diff.file, shown: ShownDiff(PreviewData.diff), layout: .split, problem: nil,
        openInEditor: { _ in }, discard: nil
    )
    .padding(24)
    .frame(width: 900, height: 520)
    .background(Color(.surfaceApp))
}

#Preview("No changes") {
    DiffPane(file: nil, shown: nil, layout: .unified, problem: nil, openInEditor: { _ in }, discard: nil)
        .padding(24)
        .frame(width: 600, height: 300)
        .background(Color(.surfaceApp))
}

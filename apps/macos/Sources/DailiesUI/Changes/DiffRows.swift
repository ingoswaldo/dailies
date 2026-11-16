import DailiesBindings

/// How the diff pane lays a diff out, remembered app-wide.
enum DiffLayout: String, Hashable {
    case unified
    case split
}

/// One row the diff pane shows: a hunk's header, a line, or a split row's two sides.
struct DiffRow: Identifiable {
    enum Content {
        case header(String)
        case line(DiffLineView)
        /// The old side's line on the left, the new side's on the right.
        case pair(DiffLineView?, DiffLineView?)
    }

    /// Stable across reads of the same diff, so the pane keeps its scroll position: a line
    /// is known by its old and new numbers, which no other line of the file shares.
    let id: String
    let content: Content
}

/// A diff read from the core, laid out both ways once, so switching layout or redrawing
/// doesn't redo it.
struct ShownDiff {
    let diff: DiffView
    let unified: [DiffRow]
    let split: [DiffRow]

    init(_ diff: DiffView) {
        self.diff = diff
        var unified: [DiffRow] = []
        var split: [DiffRow] = []
        for hunk in diff.hunks {
            let header = DiffRow(id: "@\(hunk.header)", content: .header(hunk.header))
            unified.append(header)
            split.append(header)
            for line in hunk.lines {
                unified.append(DiffRow(id: Self.id(of: line), content: .line(line)))
            }
            for row in hunk.split {
                let left = row.left.map { hunk.lines[Int($0)] }
                let right = row.right.map { hunk.lines[Int($0)] }
                let id = "\(left.map(Self.id) ?? "-")|\(right.map(Self.id) ?? "-")"
                split.append(DiffRow(id: id, content: .pair(left, right)))
            }
        }
        self.unified = unified
        self.split = split
    }

    func rows(_ layout: DiffLayout) -> [DiffRow] {
        layout == .unified ? unified : split
    }

    private static func id(of line: DiffLineView) -> String {
        "\(line.old ?? 0):\(line.new ?? 0)"
    }
}

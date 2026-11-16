import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The bar over the Changes tab (prototype screen 03): Uncommitted / Branch vs base for a
/// worktree session, Unified / Split, the totals, and whether it updates live.
struct ChangesToolbar: View {
    let model: HostModel
    let session: SessionView
    /// The view last read, for its totals.
    let changes: ChangesView?
    @Binding var layout: DiffLayout

    private var counts: ChangeCounts? { model.changeCounts[session.reference] }

    private var kind: Binding<ChangesKind> {
        Binding(
            get: { model.changesKind(of: session) },
            set: { model.setChangesKind($0, of: session) })
    }

    var body: some View {
        HStack(spacing: 16) {
            if session.mode == .worktree {
                SegmentedControl("Changes to show", selection: kind, segments: kindSegments)
            }
            SegmentedControl(
                "Diff layout", selection: $layout,
                segments: [.init(.unified, "Unified"), .init(.split, "Split")])
            if let changes, changes.problem == nil {
                totals(changes)
            }
            Spacer(minLength: 0)
            if changes?.live == true {
                HStack(spacing: 6) {
                    Circle().fill(Color(.signalInfo)).frame(width: 6, height: 6)
                    Text("Live — updates as the agent edits")
                }
                .font(.system(size: 12))
                .foregroundStyle(Color(.textFaint))
                .accessibilityElement(children: .combine)
            }
        }
        .padding(.horizontal, 24)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .bottomBorder()
    }

    private var kindSegments: [SegmentedControl<ChangesKind>.Segment] {
        let base = session.baseBranch ?? "base"
        return [
            .init(.uncommitted, "Uncommitted" + (counts.map { " · \($0.uncommitted)" } ?? "")),
            .init(.branch, "Branch vs \(base)" + (counts?.branch.map { " · \($0)" } ?? "")),
        ]
    }

    private func totals(_ changes: ChangesView) -> some View {
        let scope = changes.view == .branch ? " on this branch" : " uncommitted"
        return (Text("+\(changes.added)").foregroundStyle(Color(.signalSuccess)) + Text(" ")
            + Text("−\(changes.removed)").foregroundStyle(Color(.signalDanger))
            + Text(scope).foregroundStyle(Color(.textMuted)))
            .font(.system(size: 13))
            .monospacedDigit()
    }
}

#Preview("Changes toolbar") {
    @Previewable @State var layout = DiffLayout.unified
    ChangesToolbar(
        model: PreviewData.model(), session: PreviewData.session, changes: PreviewData.changes, layout: $layout)
        .frame(width: 1000)
        .background(Color(.surfaceApp))
}

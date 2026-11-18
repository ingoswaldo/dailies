import DailiesBindings
import DailiesDesign
import SwiftUI

/// A cut that couldn't remove everything: what it removed, what is left and why. The
/// session stays, broken, and cutting it again retries what is left.
struct PartlyCutSummary: View {
    let cut: CutView
    /// The session's name: its branch.
    let name: String
    let done: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            DialogHeader("Partly cut \(name)", close: done)
            VStack(alignment: .leading, spacing: 16) {
                if !cut.removed.isEmpty {
                    box(.success, title: "Removed:", lines: cut.removed.map(\.described))
                }
                box(.error, title: "Left:", lines: cut.left.map { "\($0.resource.described): \($0.problem)" })
                if let branch = cut.keptBranch {
                    Text("The branch \(Text(branch).monospaced()) stays: Dailies didn't create it.")
                        .foregroundStyle(Color(.textMuted))
                }
                Text("The session stays, broken. Cut it again to retry what is left.")
                    .fixedSize(horizontal: false, vertical: true)
            }
            .font(.system(size: 13))
            .frame(maxWidth: .infinity, alignment: .leading)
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

    private func box(_ kind: BoxKind, title: String, lines: [String]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).fontWeight(.medium)
            ForEach(lines, id: \.self) { line in
                Text(line)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .box(kind)
    }
}

#Preview("Partly cut") {
    PartlyCutSummary(cut: PreviewData.partlyCut, name: "checkout-v2") {}
        .frame(width: 620)
        .dialogSheet()
        .padding(24)
        .background(Color(.surfaceBackdrop))
}

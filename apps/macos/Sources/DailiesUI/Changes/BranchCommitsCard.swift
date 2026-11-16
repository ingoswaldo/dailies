import DailiesBindings
import DailiesDesign
import SwiftUI

/// "Commits on this branch · N" (prototype screen 03): each commit the base branch doesn't
/// have, newest first, with its hash, subject, author and how long ago.
struct BranchCommitsCard: View {
    let commits: [BranchCommitView]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Commits on this branch · \(commits.count)")
                .textCase(.uppercase)
                .font(.system(size: 12, weight: .medium))
                .tracking(0.7)
                .foregroundStyle(Color(.textMuted))
                .accessibilityAddTraits(.isHeader)
            if commits.isEmpty {
                Text("No commits yet: the branch is where its base branch was.")
                    .font(.system(size: 12.5))
                    .foregroundStyle(Color(.textFaint))
            }
            // A long branch scrolls inside the card, in what the column has left.
            ViewThatFits(in: .vertical) {
                list
                ScrollView(.vertical) { list }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .layoutPriority(1)
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(commits, id: \.id) { commit in
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Text(commit.id)
                        .font(.system(size: 12.5, design: .monospaced))
                        .foregroundStyle(Color(.textHighlight))
                        .textSelection(.enabled)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(commit.subject)
                            .font(.system(size: 12.5))
                            .fixedSize(horizontal: false, vertical: true)
                        (Text(commit.author) + Text(" · ") + Text(commit.date, format: .relative(presentation: .named)))
                            .font(.system(size: 11.5))
                            .foregroundStyle(Color(.textFaint))
                    }
                }
                .accessibilityElement(children: .combine)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

extension BranchCommitView {
    var date: Date { Date(timeIntervalSince1970: TimeInterval(time)) }
}

#Preview("Commits on this branch") {
    BranchCommitsCard(commits: PreviewData.changes.commits)
        .frame(width: 360)
        .padding(24)
        .background(Color(.surfaceApp))
}

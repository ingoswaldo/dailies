import DailiesBindings
import DailiesDesign
import SwiftUI

/// One thing cutting a session loses (NF-6), as the core lists it: what it is, what
/// happens to it, and the uncommitted files or commits that go with it.
struct LossRow: View {
    let loss: LossView

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(kind)
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(Color(.textMuted))
            headline
                .font(.system(size: 13))
                .foregroundStyle(Color(.textPrimary))
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
            details
        }
        .padding(.vertical, 12)
        .padding(.horizontal, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .checkRow()
    }

    private var kind: String {
        switch loss {
        case .sessionUrl: "Session URL"
        case .database: "Session database"
        case .worktree: "Worktree"
        case .branch: "Branch"
        case .unreadable: "Unreadable record"
        }
    }

    private var headline: Text {
        switch loss {
        case .sessionUrl(let url):
            Text("\(mono(url)) stops answering")
        case .database(.mysql, let name, let server?):
            Text("MySQL database \(mono(name)) on \(mono(server)) is dropped")
        case .database(.mysql, let name, nil):
            Text("MySQL database \(mono(name)) is dropped")
        case .database(.sqlite, let name, _):
            Text("SQLite file \(mono(tilde(name))) is deleted")
        case .worktree(let path, _):
            Text("\(mono(tilde(path))) is removed")
        case .branch(let name, _, _, _):
            Text("\(mono(name)) is deleted")
        case .unreadable(let resource):
            mono("\(resource.kind) \(resource.name)")
        }
    }

    @ViewBuilder
    private var details: some View {
        switch loss {
        case .worktree(_, .listed(let files)) where files.isEmpty:
            note(Text("It has no uncommitted changes."))
        case .worktree(_, .listed(let files)):
            note(Text("with uncommitted changes in:"))
            Capped(items: files) { file in mono(file) }
        case .worktree(_, .unknown(let problem)):
            unknown(Text("Dailies can't list its uncommitted changes: \(problem)"))
        case .branch(_, let base, let lost, let pushed):
            lostCommits(lost, base: base)
            ForEach(pushed, id: \.self) { remote in
                note(Text("\(mono(remote)) stays on the remote, with its pull request if it has one."))
            }
        case .unreadable:
            note(Text("A record Dailies can't read; the cut tries to remove it."))
        case .sessionUrl, .database:
            EmptyView()
        }
    }

    /// The commits the branch takes with it: those neither its base branch nor any remote
    /// branch has.
    @ViewBuilder
    private func lostCommits(_ lost: CommitListingView, base: String) -> some View {
        switch lost {
        case .listed(let commits) where commits.isEmpty:
            note(Text("It has no commits that aren't in \(mono(base)) or on a remote branch."))
        case .listed(let commits):
            note(Text("with \(counted(commits.count, "commit")) that neither \(mono(base)) nor any remote branch has:"))
            Capped(items: commits) { commit in
                Text("\(mono(commit.id).foregroundStyle(Color(.textHighlight))) \(commit.subject)")
            }
        case .unknown(let problem):
            unknown(Text("Dailies can't list the commits that neither \(mono(base)) nor a remote branch has: \(problem)"))
        }
    }

    private func mono(_ text: String) -> Text {
        Text(text).monospaced()
    }

    private func note(_ text: Text) -> some View {
        text
            .font(.system(size: 12.5))
            .foregroundStyle(Color(.textMuted))
            .fixedSize(horizontal: false, vertical: true)
    }

    /// What git couldn't list: the cut loses it all the same.
    private func unknown(_ text: Text) -> some View {
        text
            .font(.system(size: 12.5))
            .foregroundStyle(Color(.boxWarningText))
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
    }
}

/// The first items of a listing, one a line, then how many more there are: a branch's
/// commits or a worktree's files can run to thousands.
private struct Capped<Item: Hashable>: View {
    /// How many items show before "and N more".
    static var shown: Int { 50 }

    let items: [Item]
    let line: (Item) -> Text

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(items.prefix(Self.shown), id: \.self) { item in
                line(item)
                    .font(.system(size: 12.5))
                    .foregroundStyle(Color(.textSoft))
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .textSelection(.enabled)
            }
            if items.count > Self.shown {
                Text("and \(items.count - Self.shown) more")
                    .font(.system(size: 12.5))
                    .foregroundStyle(Color(.textMuted))
            }
        }
        .padding(.leading, 12)
    }
}

#Preview("Loss rows") {
    ScrollView {
        VStack(spacing: 12) {
            ForEach(PreviewData.cutLosses.losses, id: \.self) { loss in
                LossRow(loss: loss)
            }
            LossRow(loss: .worktree(path: "/Users/me/.dailies/worktrees/shop/x", uncommitted: .unknown(problem: "the worktree's .git file is missing")))
            LossRow(loss: .unreadable(resource: OwnedView(kind: "volume", name: "shop-x")))
        }
        .padding(24)
    }
    .frame(width: 620, height: 700)
    .background(Color(.surfacePanel))
}

import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// A session's Changes tab (prototype screens 03 and 06): its uncommitted changes or, for a
/// worktree session, its branch changes, as a file list beside the selected file's diff,
/// with staging, Discard file and the commit box. It reads the core again whenever an event
/// says the session's changes changed, and never polls.
struct ChangesTab: View {
    let model: HostModel
    let session: SessionView
    @AppStorage("changes.diffLayout") private var layout = DiffLayout.unified
    /// What the core last said. Kept while the next read runs, so nothing flashes.
    @State private var changes: ChangesView?
    /// Why the core couldn't say, when it couldn't.
    @State private var problem: String?
    @State private var selected: String?
    @State private var shown: ShownDiff?
    @State private var diffProblem: String?
    /// Why the last staging or discarding failed.
    @State private var actionFailure: String?
    /// The file Discard file asks about.
    @State private var discarding: ChangedFileView?

    private var kind: ChangesKind { model.changesKind(of: session) }
    private var revision: Int { model.changesRevisions[session.reference] ?? 0 }

    /// What reading the changes again depends on.
    private struct ReadKey: Hashable {
        let kind: ChangesKind
        let revision: Int
    }

    /// What reading the diff again depends on, besides a read of the changes.
    private struct DiffKey: Hashable {
        let kind: ChangesKind
        let path: String?
    }

    var body: some View {
        VStack(spacing: 0) {
            ChangesToolbar(model: model, session: session, changes: changes, layout: $layout)
            // A read that failed after one that worked: the last files stay, with why.
            if changes != nil, let problem {
                failure(problem, dismiss: nil)
            }
            if let actionFailure {
                failure(actionFailure) { self.actionFailure = nil }
            }
            content
            // The branch view has no commit form, but an agent's own commits may wait to be
            // pushed there too.
            if let changes, changes.problem == nil, changes.view == .uncommitted || changes.push != nil {
                CommitBar(
                    staged: changes.view == .uncommitted ? Int(changes.stagedCount) : nil,
                    push: changes.push, actions: commitActions)
            }
        }
        .task(id: ReadKey(kind: kind, revision: revision)) { await load() }
        .task(id: DiffKey(kind: kind, path: selected)) { await loadDiff() }
        .alert(
            "Discard the changes to \(discarding.map { ($0.path as NSString).lastPathComponent } ?? "the file")?",
            isPresented: Binding(get: { discarding != nil }, set: { if !$0 { discarding = nil } }),
            presenting: discarding
        ) { file in
            Button("Discard", role: .destructive) { Task { await discard(file) } }
            Button("Cancel", role: .cancel) {}
        } message: { file in
            Text(discardMessage(file))
        }
    }

    @ViewBuilder private var content: some View {
        if let changes, let problem = changes.problem {
            message(problem)
        } else if let changes {
            HStack(alignment: .top, spacing: 16) {
                VStack(spacing: 16) {
                    ChangedFilesCard(changes: changes, selected: $selected) { file, staged in
                        Task { await setStaged(file, staged) }
                    }
                    if changes.view == .branch {
                        BranchCommitsCard(commits: changes.commits)
                    }
                    Spacer(minLength: 0)
                }
                .frame(width: 340)
                DiffPane(
                    file: changes.files.first { $0.path == selected },
                    shown: shown?.diff.file.path == selected ? shown : nil,
                    layout: layout, problem: diffProblem,
                    openInEditor: { file in
                        Task { await model.openInEditor(session.reference, path: file.path) }
                    },
                    discard: changes.view == .uncommitted ? { discarding = changes.files.first { $0.path == selected } } : nil)
            }
            .padding(EdgeInsets(top: 14, leading: 24, bottom: 16, trailing: 24))
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        } else if let problem {
            message(problem)
        } else {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var commitActions: CommitActions {
        let (model, reference) = (model, session.reference)
        return CommitActions(
            commit: { message in _ = try await model.commit(in: reference, message: message) },
            commitAndPush: { message in try await model.commitAndPush(in: reference, message: message).pushFailure },
            push: { _ = try await model.push(in: reference) })
    }

    private func failure(_ text: String, dismiss: (() -> Void)?) -> some View {
        HStack(alignment: .top, spacing: 10) {
            Text(text).textSelection(.enabled)
            Spacer(minLength: 0)
            if let dismiss {
                Button(action: dismiss) { Image(systemName: "xmark") }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Dismiss")
            }
        }
        .font(.system(size: 13))
        .padding(12)
        .box(.error)
        .padding(EdgeInsets(top: 14, leading: 24, bottom: 0, trailing: 24))
    }

    private func message(_ text: String) -> some View {
        Text(text)
            .foregroundStyle(Color(.textMuted))
            .textSelection(.enabled)
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func discardMessage(_ file: ChangedFileView) -> String {
        let what = "\(file.discard ?? file.path)."
        let place =
            session.mode == .single
            ? " The file is in the main checkout, \(session.mainCheckout.map(tilde) ?? "the project's folder")."
            : ""
        return "\(what)\(place) This can't be undone."
    }

    private func load() async {
        // A burst of events reads the core once.
        if changes != nil {
            try? await Task.sleep(for: .milliseconds(100))
        }
        guard !Task.isCancelled else { return }
        do {
            let read = try await model.changes(of: session.reference, view: kind)
            guard !Task.isCancelled else { return }
            changes = read
            problem = nil
            let kept = ChangesSelection.keeping(selected, in: read.files.map(\.path))
            if kept == selected {
                // The same file: its diff may have changed too.
                await loadDiff()
            } else {
                selected = kept
            }
        } catch {
            guard !Task.isCancelled else { return }
            problem = DailiesModel.message(of: error)
        }
    }

    private func loadDiff() async {
        // Until the view switched to is read, its files aren't known: `load` reads the diff.
        guard changes?.view == kind else { return }
        guard let selected, changes?.problem == nil else {
            shown = nil
            diffProblem = nil
            return
        }
        do {
            let diff = try await model.fileDiff(of: session.reference, view: kind, path: selected)
            guard !Task.isCancelled, diff.file.path == self.selected else { return }
            shown = ShownDiff(diff)
            diffProblem = nil
        } catch {
            guard !Task.isCancelled else { return }
            diffProblem = DailiesModel.message(of: error)
        }
    }

    private func setStaged(_ file: ChangedFileView?, _ staged: Bool) async {
        let paths = file.map { [$0.path] }
        do {
            if staged {
                try await model.stage(in: session.reference, paths: paths)
            } else {
                try await model.unstage(in: session.reference, paths: paths)
            }
            actionFailure = nil
        } catch {
            actionFailure = DailiesModel.message(of: error)
        }
    }

    private func discard(_ file: ChangedFileView) async {
        do {
            try await model.discard(in: session.reference, paths: [file.path])
            actionFailure = nil
        } catch {
            actionFailure = DailiesModel.message(of: error)
        }
    }
}

#Preview("Changes tab") {
    // As the tab's parts look once the core has answered: previews have no core to ask.
    @Previewable @State var layout = DiffLayout.unified
    @Previewable @State var selected: String? = PreviewData.diff.file.path
    VStack(spacing: 0) {
        ChangesToolbar(
            model: PreviewData.model(), session: PreviewData.session, changes: PreviewData.changes, layout: $layout)
        HStack(alignment: .top, spacing: 16) {
            VStack(spacing: 16) {
                ChangedFilesCard(changes: PreviewData.changes, selected: $selected) { _, _ in }
                BranchCommitsCard(commits: PreviewData.changes.commits)
            }
            .frame(width: 340)
            DiffPane(
                file: PreviewData.diff.file, shown: ShownDiff(PreviewData.diff), layout: layout, problem: nil,
                openInEditor: { _ in }, discard: nil)
        }
        .padding(24)
    }
    .frame(width: 1200, height: 800)
    .background(Color(.surfaceApp))
}

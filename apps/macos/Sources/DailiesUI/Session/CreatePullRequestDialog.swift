import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Create pull request (RV-5): a title, a body and Draft, starting from what the core
/// proposes, against the session's base branch. The core pushes the branch first when it
/// needs to, then opens the pull request on the code host through `gh` or `glab`.
struct CreatePullRequestDialog: View {
    let model: HostModel
    /// `<project>/<slug>`.
    let session: String
    @Environment(\.dismiss) private var dismiss

    @State private var title: String
    @State private var bodyText: String
    @State private var isDraft = false
    @State private var isCreating = false
    /// Why creating failed, as the core or the code host said.
    @State private var problem: String?
    private let proposal: PullRequestProposalView?
    private let codeHost: String

    /// The title and body are seeded once, from what the core proposed when the dialog
    /// opened; what the user types then is theirs, and a later read doesn't replace it.
    init(model: HostModel, session: String) {
        self.model = model
        self.session = session
        let status = model.pullRequest(of: session)
        proposal = status?.proposal
        codeHost = status?.codeHost ?? "the code host"
        _title = State(initialValue: status?.proposal?.title ?? "")
        _bodyText = State(initialValue: status?.proposal?.body ?? "")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            DialogHeader("Create pull request", subtitle: subtitle) { dismiss() }
                .disabled(isCreating)
            VStack(alignment: .leading, spacing: 16) {
                if let problem {
                    Text(problem)
                        .font(.system(size: 13))
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .box(.error)
                }
                Field(label: "Title", problem: nil) {
                    TextField("What the change does", text: $title)
                        .textFieldStyle(.field)
                }
                Field(label: "Body", problem: nil) {
                    TextEditor(text: $bodyText)
                        .font(.system(size: 13))
                        .fieldEditor(minHeight: 120)
                }
                HStack(spacing: 8) {
                    Checkbox("Draft", state: isDraft ? .on : .off) { isDraft.toggle() }
                    Text("Draft").font(.system(size: 13))
                    Text("· reviewers see it isn't ready yet")
                        .font(.system(size: 13))
                        .foregroundStyle(Color(.textMuted))
                }
            }
            .dialogBody()
            HStack(spacing: 10) {
                if isCreating {
                    ProgressView().controlSize(.small)
                    Text("Pushing and creating…").font(.system(size: 13)).foregroundStyle(Color(.textMuted))
                }
                Spacer()
                Button("Cancel") { dismiss() }
                    .buttonStyle(.secondary)
                    .disabled(isCreating)
                Button("Create pull request") { Task { await create() } }
                    .buttonStyle(.primary)
                    .disabled(!canCreate)
                    .keyboardShortcut(.defaultAction)
            }
            .controlSize(.large)
            .dialogFooter()
        }
        .frame(width: 560)
        .dialogSheet()
        .interactiveDismissDisabled(isCreating)
    }

    private var subtitle: Text? {
        guard let proposal else { return nil }
        return Text("On \(codeHost), into \(Text(proposal.baseBranch).monospaced()). The branch is pushed first when it needs to be.")
    }

    private var canCreate: Bool {
        !isCreating && proposal?.refused == nil
            && !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private func create() async {
        isCreating = true
        problem = nil
        defer { isCreating = false }
        do {
            try await model.createPullRequest(
                in: session, new: NewPullRequest(title: title, body: bodyText, draft: isDraft))
            dismiss()
        } catch {
            problem = message(of: error)
        }
    }
}

#Preview("Create pull request") {
    CreatePullRequestDialog(model: PreviewData.model(), session: PreviewData.session.reference)
        .padding(24)
        .background(Color(.surfaceBackdrop))
}

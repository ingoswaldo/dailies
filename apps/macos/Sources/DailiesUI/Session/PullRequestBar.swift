import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// A worktree session's pull request in a `pull-request` project (RV-5), under its
/// header's buttons: the chip `#123 · open`, which opens it on the code host, Create pull
/// request… when the core proposes one, and Refresh, which reads it again. Dailies never
/// polls the code host, so it reads it when the session's screen opens, after Create, and
/// on Refresh. A merge project shows nothing.
struct PullRequestBar: View {
    let model: HostModel
    let session: SessionView
    @Environment(\.openURL) private var openURL

    var body: some View {
        let reference = session.reference
        let status = model.pullRequest(of: reference)
        if status?.landing == .pullRequest {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 10) {
                    if let pullRequest = shownPullRequest(status) {
                        Button {
                            if let url = URL(string: pullRequest.url) { openURL(url) }
                        } label: {
                            PullRequestChip(pullRequest: pullRequest)
                        }
                        .buttonStyle(.plain)
                        .help("Open the pull request on \(status?.codeHost ?? "the code host")")
                    }
                    if let proposal = status?.proposal {
                        Button("Create pull request…") { model.openCreatePullRequest(for: reference) }
                            .buttonStyle(.secondary)
                            .disabled(proposal.refused != nil)
                            .help(proposal.refused ?? "Push the branch and open a pull request against \(proposal.baseBranch)")
                    }
                    if model.isReadingPullRequest(of: reference) {
                        ProgressView().controlSize(.small)
                    } else {
                        Button {
                            Task { await model.readPullRequest(of: reference) }
                        } label: {
                            Image(systemName: "arrow.clockwise")
                        }
                        .buttonStyle(.icon)
                        .accessibilityLabel("Refresh the pull request")
                        .help("Ask the code host for the pull request again")
                    }
                }
                if let problem = model.pullRequestProblem(of: reference) ?? status?.problem {
                    Text(problem)
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.textMuted))
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }
}

extension PullRequestBar {
    /// What the core just read, else what it recorded on the session, as when the code host
    /// can't be reached; nothing once no `gh` or `glab` is logged in to it.
    fileprivate func shownPullRequest(_ status: PullRequestStatusView?) -> PullRequestView? {
        guard let status, status.codeHost != nil else { return nil }
        return status.pullRequest ?? session.pullRequest
    }
}

/// `#123 · open`, its dot in the state's colour.
struct PullRequestChip: View {
    let pullRequest: PullRequestView

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "arrow.triangle.pull")
                .font(.system(size: 10))
                .foregroundStyle(Color(pullRequest.state.colour))
                .accessibilityHidden(true)
            Text("#\(pullRequest.number) · \(pullRequest.state.label)")
                .monospacedDigit()
        }
        .badge()
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Pull request \(pullRequest.number), \(pullRequest.state.label)")
    }
}

extension PullRequestState {
    /// `open`, `draft`, `merged` or `closed`, as the chip says it.
    var label: String {
        switch self {
        case .open: "open"
        case .draft: "draft"
        case .merged: "merged"
        case .closed: "closed"
        }
    }

    var colour: ColorToken {
        switch self {
        case .open: .stateGreenDot
        case .draft: .stateGreyDot
        case .merged: .stateBlueDot
        case .closed: .stateRedDot
        }
    }
}

#Preview("Pull request bar") {
    VStack(alignment: .leading, spacing: 12) {
        PullRequestChip(pullRequest: PreviewData.pullRequest)
        PullRequestChip(pullRequest: PullRequestView(number: 13, state: .merged, url: ""))
        PullRequestChip(pullRequest: PullRequestView(number: 14, state: .closed, url: ""))
        PullRequestBar(model: PreviewData.model(), session: PreviewData.session)
    }
    .padding(24)
    .background(Color(.surfaceApp))
}

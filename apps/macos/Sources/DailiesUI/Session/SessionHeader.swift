import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The top of a session's screen (prototype screens 02 and 06): where the session sits, its
/// name with its mode, agent and row state, and its URL. One row while it fits, the URL under
/// the title when it doesn't.
///
/// Open in editor, then the session outcomes the core offers, sit under its name, as it
/// lists them: a worktree session's Keep…, Stop… or Start, and Cut…; a single session's
/// End…. Open in editor opens the session's checkout: a worktree session's worktree, a
/// single session's main checkout. The URL chip's Open in browser opens a worktree
/// session's session URL, or a single session's main checkout URL. Whether either can open
/// is the core's call; what it refuses shows in the main window's alert. In a
/// `pull-request` project a worktree session's pull request shows under them.
struct SessionHeader: View {
    let model: HostModel
    let session: SessionView
    /// Its row state, as its sidebar row shows it; `nil` until the overview has the session.
    let rowState: RowStateView?
    /// The project's main checkout URL, which a single session shows instead of its own.
    let mainCheckoutURL: String?

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 16) {
                title
                Spacer(minLength: 0)
                urlChip
            }
            VStack(alignment: .leading, spacing: 12) {
                title
                urlChip
            }
        }
        .padding(.vertical, 16)
        .padding(.horizontal, 24)
        .frame(maxWidth: .infinity, alignment: .leading)
        .bottomBorder()
    }

    private var isSingle: Bool { session.mode == .single }

    private var title: some View {
        VStack(alignment: .leading, spacing: 6) {
            crumb
                .font(.system(size: 12))
                .foregroundStyle(Color(.textMuted))
            HStack(spacing: 8) {
                Text(session.name)
                    .font(.system(size: 19, weight: .semibold))
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .padding(.trailing, 4)
                Text(isSingle ? "Single" : "Worktree").badge()
                if !isSingle, let agent = session.agent {
                    Text(agent.name).badge()
                }
                if let rowState {
                    RowStateBadge(rowState: rowState)
                }
            }
            HStack(spacing: 10) {
                Button("Open in editor") {
                    Task { await model.openInEditor(session.reference) }
                }
                .buttonStyle(.secondary)
                .help(isSingle ? "Open the main checkout in your editor" : "Open the worktree in your editor")
                ForEach(session.outcomes, id: \.outcome) { offered in
                    OutcomeButton(
                        offered: offered,
                        isRunning: model.runningOutcome(of: session.reference) == offered.outcome,
                        canChoose: model.canChoose(offered.outcome, for: session)
                    ) {
                        model.choose(offered.outcome, for: session)
                    }
                }
            }
            .padding(.top, 8)
            if !isSingle {
                PullRequestBar(model: model, session: session)
            }
            if let problem = model.startProblem(of: session.reference) {
                Text(problem)
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.signalDangerText))
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var crumb: Text {
        if isSingle {
            Text("\(session.project) / single session · in the main checkout on \(Text(session.branch).monospaced())")
        } else if let base = session.baseBranch {
            Text("\(session.project) / worktree session · base branch \(Text(base).monospaced())")
        } else {
            Text("\(session.project) / worktree session")
        }
    }

    @ViewBuilder
    private var urlChip: some View {
        if isSingle, let mainCheckoutURL {
            URLChip(
                icon: "house", iconColor: .textMuted, text: mainCheckoutURL, label: "Main checkout URL", open: open)
        } else if !isSingle, let url = session.url {
            URLChip(icon: "lock", iconColor: .signalSuccess, text: withoutScheme(url), label: "Session URL", open: open)
        }
    }

    private func open() async {
        await model.openInBrowser(session: session.reference)
    }
}

/// One session outcome the core offers: disabled with why while it can't be chosen, its
/// symbol giving way to progress while it runs.
private struct OutcomeButton: View {
    let offered: OfferedOutcome
    let isRunning: Bool
    let canChoose: Bool
    let choose: () -> Void

    var body: some View {
        let outcome = offered.outcome
        Button(action: choose) {
            HStack(spacing: 6) {
                if isRunning {
                    ProgressView().controlSize(.mini)
                } else if let systemImage = outcome.systemImage {
                    Image(systemName: systemImage)
                        .font(.system(size: 10))
                        .accessibilityHidden(true)
                }
                Text(outcome.title)
            }
        }
        .buttonStyle(outcome.isDestructive ? DailiesButtonStyle.danger : .secondary)
        .disabled(!canChoose)
        .help(offered.help)
    }
}

/// The row state: its dot and label in its colour family, on blue while the agent works.
private struct RowStateBadge: View {
    let rowState: RowStateView

    var body: some View {
        let isWorking = rowState.colour == .blue
        HStack(spacing: 6) {
            Circle().fill(rowState.colour.color).frame(width: 6, height: 6)
            Text(rowState.label)
        }
        .foregroundStyle(isWorking ? Color(.boxInfoText) : rowState.colour.textColor)
        .badge(fill: isWorking ? .boxInfoBackground : .surfaceRaised, border: isWorking ? .boxInfoBorder : .lineStrong)
    }
}

/// The prototype's `.urlchip`: an icon and a URL in mono on a panel, with Open in browser.
private struct URLChip: View {
    let icon: String
    let iconColor: ColorToken
    let text: String
    let label: String
    let open: () async -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 10)
        HStack(spacing: 8) {
            Image(systemName: icon)
                .foregroundStyle(Color(iconColor))
                .accessibilityHidden(true)
            Text(text)
                .font(.system(size: 13, design: .monospaced))
                .lineLimit(1)
                .truncationMode(.tail)
                .textSelection(.enabled)
                .accessibilityLabel(label)
                .accessibilityValue(text)
            Button {
                Task { await open() }
            } label: {
                Label("Open in browser", systemImage: "arrow.up.forward.square")
            }
            .buttonStyle(.primary)
            .controlSize(.small)
            .fixedSize()
        }
        .padding(.leading, 12)
        .padding(.trailing, 4)
        .frame(minHeight: 44)
        .background(Color(.surfacePanel), in: shape)
        .overlay(shape.strokeBorder(Color(.lineControl)))
        .accessibilityElement(children: .contain)
    }
}

#Preview("Worktree session header") {
    SessionHeader(
        model: PreviewData.model(), session: PreviewData.session, rowState: PreviewData.running.state,
        mainCheckoutURL: nil)
        .frame(width: 900)
        .background(Color(.surfaceApp))
}

#Preview("Session being set up") {
    var session = PreviewData.session
    session.status = .creating
    session.outcomes = [
        OfferedOutcome(outcome: .keep, disabled: "still being set up"),
        OfferedOutcome(outcome: .cut, disabled: "still being set up"),
    ]
    return SessionHeader(
        model: PreviewData.model(), session: session, rowState: PreviewData.running.state, mainCheckoutURL: nil)
        .frame(width: 900)
        .background(Color(.surfaceApp))
}

#Preview("Single session header") {
    SessionHeader(
        model: PreviewData.model(), session: PreviewData.singleSession, rowState: PreviewData.single.state,
        mainCheckoutURL: PreviewData.mainCheckout.url)
        .frame(width: 900)
        .background(Color(.surfaceApp))
}

#Preview("Narrow header") {
    SessionHeader(
        model: PreviewData.model(), session: PreviewData.session, rowState: PreviewData.running.state,
        mainCheckoutURL: nil)
        .frame(width: 520)
        .background(Color(.surfaceApp))
}

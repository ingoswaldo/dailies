import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Cut… for a worktree session (SE-8, NF-6): reads the exact list of what cutting it loses
/// once, shows it, and cuts only when asked. Cancel is the default button, so Return alone
/// never cuts. A failing `before_delete` hook changes nothing and offers to cut without the
/// hooks; a cut that can't remove everything says what is left. A session cut entirely
/// leaves Dailies, and the model closes the dialog.
struct CutDialog: View {
    let model: HostModel
    let session: SessionView
    @Environment(\.dismiss) private var dismiss

    @State private var losses: LossesView?
    /// Why the losses couldn't be read.
    @State private var readProblem: String?
    @State private var isCutting = false
    /// A `before_delete` hook failed, so nothing was removed: its output.
    @State private var hookFailure: String?
    /// Why the cut failed otherwise.
    @State private var problem: String?
    /// What a cut that couldn't remove everything did.
    @State private var partlyCut: CutView?

    /// `losses` and `partlyCut` seed the dialog once, for previews.
    init(model: HostModel, session: SessionView, losses: LossesView? = nil, partlyCut: CutView? = nil) {
        self.model = model
        self.session = session
        _losses = State(initialValue: losses)
        _partlyCut = State(initialValue: partlyCut)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let partlyCut {
                PartlyCutSummary(cut: partlyCut, name: session.name) { dismiss() }
            } else {
                DialogHeader(
                    "Cut \(session.name)?",
                    subtitle: Text(
                        "Cutting stops its agent and processes, then removes everything Dailies created for it, without merging:"
                    )
                ) { dismiss() }
                .disabled(isCutting)
                // As tall as its content, scrolling only once that is taller than the dialog.
                ViewThatFits(in: .vertical) {
                    form
                    ScrollView { form }
                }
                footer
            }
        }
        .frame(width: 620)
        .frame(maxHeight: 820)
        .dialogSheet()
        .interactiveDismissDisabled(isCutting)
        .cancelsOnEscape(isEnabled: !isCutting) { dismiss() }
        .task { await readLosses() }
    }

    private var form: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let losses {
                if losses.losses.isEmpty {
                    Text("Dailies created nothing else for it.")
                        .foregroundStyle(Color(.textMuted))
                }
                ForEach(losses.losses, id: \.self) { loss in
                    LossRow(loss: loss)
                }
                if let branch = losses.keptBranch {
                    Text("The branch \(Text(branch).monospaced()) stays: Dailies didn't create it.")
                        .fixedSize(horizontal: false, vertical: true)
                }
                footnote
                if let hookFailure {
                    hookFailureBox(hookFailure)
                }
                if let problem {
                    errorBox(Text(problem))
                }
            } else if let readProblem {
                errorBox(Text("Dailies couldn't read what cutting loses: \(readProblem)"))
            } else {
                ProgressView("Reading what cutting loses…")
                    .frame(maxWidth: .infinity)
            }
        }
        .font(.system(size: 13))
        .frame(maxWidth: .infinity, alignment: .leading)
        .dialogBody()
    }

    private var footnote: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "checkmark.shield")
                .foregroundStyle(Color(.signalSuccess))
                .accessibilityHidden(true)
            Text(
                "Only resources Dailies created are removed. The main checkout's files, branch and database are never touched."
            )
            .foregroundStyle(Color(.textMuted))
            .lineSpacing(3)
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.top, 4)
    }

    private func hookFailureBox(_ output: String) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Nothing was removed. A before_delete hook failed:")
                .fontWeight(.medium)
            Text(output)
                .font(.system(size: 12, design: .monospaced))
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .box(.error)
    }

    private func errorBox(_ text: Text) -> some View {
        text
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.error)
    }

    private var footer: some View {
        HStack(spacing: 10) {
            if isCutting {
                ProgressView().controlSize(.small)
                Text("Cutting…").font(.system(size: 13)).foregroundStyle(Color(.textMuted))
            }
            Spacer()
            if losses == nil && readProblem != nil {
                Button("Close") { dismiss() }
                    .buttonStyle(.secondary)
                    .keyboardShortcut(.defaultAction)
            } else {
                Button("Cancel") { dismiss() }
                    .buttonStyle(.secondary)
                    .keyboardShortcut(.defaultAction)
                    .disabled(isCutting)
                if hookFailure != nil {
                    Button("Cut without the hooks") { cut(.skip) }
                        .buttonStyle(.danger)
                        .disabled(isCutting)
                } else {
                    Button("Cut") { cut(.run) }
                        .buttonStyle(.danger)
                        .disabled(losses == nil || isCutting)
                }
            }
        }
        .controlSize(.large)
        .dialogFooter()
    }

    /// Reads the losses once, when the dialog opens.
    private func readLosses() async {
        guard losses == nil else { return }
        do {
            losses = try await model.cutLosses(of: session.reference)
        } catch {
            readProblem = message(of: error)
        }
    }

    private func cut(_ beforeDelete: BeforeDelete) {
        isCutting = true
        hookFailure = nil
        problem = nil
        Task {
            defer { isCutting = false }
            do {
                let cut = try await model.cutSession(session.reference, beforeDelete: beforeDelete)
                if cut.left.isEmpty { dismiss() } else { partlyCut = cut }
            } catch CoreError.Api(.hookFailed, let output) {
                hookFailure = output
            } catch {
                problem = message(of: error)
            }
        }
    }
}

#Preview("Cut") {
    CutDialog(model: PreviewData.model(), session: PreviewData.session, losses: PreviewData.cutLosses)
}

#Preview("Cut · partly") {
    CutDialog(
        model: PreviewData.model(), session: PreviewData.session, losses: PreviewData.cutLosses,
        partlyCut: PreviewData.partlyCut)
}

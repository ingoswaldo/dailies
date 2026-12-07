import DailiesBindings
import DailiesDesign
import SwiftUI

/// The steps of the session's setup, each done, running or failed with its error, with what
/// it did and how long it took, and how long setup took in all.
struct SetupStepsCard: View {
    let steps: [SetupStepView]
    let readyInMs: UInt64?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Setup").font(.system(size: 13, weight: .semibold))
            if steps.isEmpty {
                Text("No recorded steps: this session was set up before Dailies recorded them.")
                    .font(.system(size: 13))
                    .foregroundStyle(Color(.textMuted))
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(steps, id: \.position) { StepRow(step: $0) }
                }
            }
            if let readyInMs {
                Text("Ready in \(duration(readyInMs))")
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.textFaint))
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Setup")
    }
}

private struct StepRow: View {
    let step: SetupStepView

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            mark.frame(width: 16)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline) {
                    Text(step.label).font(.system(size: 13))
                    Spacer(minLength: 8)
                    if let took = step.durationMs {
                        Text(duration(took))
                            .font(.system(size: 12))
                            .foregroundStyle(Color(.textFaint))
                    }
                }
                if !step.detail.isEmpty {
                    Text(step.detail)
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.textFaint))
                }
                if case .failed(let error) = step.outcome {
                    Text(error)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(Color(.signalDangerText))
                }
            }
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var mark: some View {
        switch step.outcome {
        case .done:
            Image(systemName: "checkmark")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(Color(.signalSuccess))
                .accessibilityLabel("Done")
        case .running:
            ProgressView().controlSize(.mini).accessibilityLabel("Running")
        case .failed:
            Image(systemName: "xmark")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(Color(.signalDanger))
                .accessibilityLabel("Failed")
        }
    }
}

/// `120 ms`, `2.4 s`, `21 s`, `3 min 5 s`.
func duration(_ milliseconds: UInt64) -> String {
    switch milliseconds {
    case ..<1_000: "\(milliseconds) ms"
    case ..<10_000: "\(milliseconds / 1_000).\(milliseconds % 1_000 / 100) s"
    case ..<60_000: "\(milliseconds / 1_000) s"
    default: "\(milliseconds / 60_000) min \(milliseconds % 60_000 / 1_000) s"
    }
}

#Preview("Setup") {
    VStack(spacing: 16) {
        SetupStepsCard(steps: PreviewData.environment.setupSteps, readyInMs: PreviewData.environment.readyInMs)
        SetupStepsCard(
            steps: [
                SetupStepView(
                    position: 0, label: "Created worktree and branch", detail: "~/.dailies/worktrees/shop/x from main",
                    durationMs: 412, outcome: .done),
                SetupStepView(
                    position: 1, label: "Cloning the database", detail: "", durationMs: 1_830,
                    outcome: .failed(error: "the main checkout's database shop isn't on the MySQL server")),
            ], readyInMs: nil)
        SetupStepsCard(steps: [], readyInMs: nil)
    }
    .padding(24)
    .frame(width: 440)
    .background(Color(.surfaceApp))
}

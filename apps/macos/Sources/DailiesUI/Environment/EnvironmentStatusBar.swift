import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The Environment tab's status bar: the environment's status and how long setup took, how
/// many processes run when some don't, where its config and processes come from, and the
/// buttons its status allows. A crashing, broken or failed environment says why in red.
struct EnvironmentStatusBar: View {
    let model: HostModel
    let environment: EnvironmentView
    @State private var isActing = false
    @State private var failure: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 14) {
                HStack(spacing: 8) {
                    StateDot(colour: environment.status.environmentColour)
                    Text(headline).font(.system(size: 13))
                }
                .fixedSize()
                .accessibilityElement(children: .combine)
                Text(origin)
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.textFaint))
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .help(origin)
                Spacer(minLength: 0)
                buttons
            }
            if let problem = shownProblem {
                Text(problem)
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(Color(.signalDangerText))
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let failure {
                Text(failure)
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.signalDangerText))
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.vertical, 12)
        .padding(.horizontal, 24)
        .frame(maxWidth: .infinity, alignment: .leading)
        .bottomBorder()
    }

    @ViewBuilder private var buttons: some View {
        switch environment.status {
        case .running, .crashing, .noProcesses:
            HStack(spacing: 8) {
                Button("Restart all") { act { try await model.restart(environment.session) } }
                Button("Stop environment") { act { try await model.stopEnvironment(of: environment.session) } }
            }
            .buttonStyle(.secondary.height(36))
            .disabled(isActing)
        case .stopped:
            Button("Start environment") { act { try await model.startEnvironment(of: environment.session) } }
                .buttonStyle(.secondary.height(36))
                .disabled(isActing)
        case .creating, .failed, .broken:
            EmptyView()
        }
    }

    /// `Environment running · ready in 21 s · 2 of 3 processes running`.
    private var headline: String {
        var parts = [environment.status.environmentHeadline]
        if environment.status == .running || environment.status == .crashing,
            let ready = environment.readyInMs
        {
            parts.append("ready in \(duration(ready))")
        }
        let isUp = [.running, .crashing].contains(environment.status)
        let running = environment.processes.filter(\.state.isRunning).count
        if isUp && running < environment.processes.count {
            parts.append("\(running) of \(environment.processes.count) processes running")
        }
        return parts.joined(separator: " · ")
    }

    /// `laravel preset · .dailies.toml · processes from php artisan dev`.
    private var origin: String {
        var parts: [String] = []
        if let preset = environment.preset { parts.append("\(preset) preset") }
        parts += environment.configFiles
        if let source = environment.processSource { parts.append("processes from \(source)") }
        return parts.joined(separator: " · ")
    }

    /// The problem, for the statuses that have one to show.
    private var shownProblem: String? {
        switch environment.status {
        case .crashing, .broken, .failed: environment.problem
        default: nil
        }
    }

    private func act(_ action: @escaping @MainActor () async throws -> Void) {
        isActing = true
        Task {
            defer { isActing = false }
            do {
                try await action()
                failure = nil
            } catch {
                failure = message(of: error)
            }
        }
    }
}

extension SessionStatus {
    /// How the Environment tab's status bar names the environment.
    var environmentHeadline: String {
        switch self {
        case .creating: "Setting up the environment"
        case .running: "Environment running"
        case .crashing: "Environment crashing"
        case .noProcesses: "Environment up, with no processes"
        case .stopped: "Environment stopped"
        case .broken: "Environment broken"
        case .failed: "Setup failed"
        }
    }

    /// The colour of the environment's status dot.
    var environmentColour: ColourFamily {
        switch self {
        case .creating: .blue
        case .running, .noProcesses: .green
        case .crashing, .broken, .failed: .red
        case .stopped: .grey
        }
    }
}

#Preview("Running") {
    EnvironmentStatusBar(model: PreviewData.model(), environment: PreviewData.environment)
        .frame(width: 1000)
        .background(Color(.surfaceApp))
}

#Preview("Crashing") {
    var environment = PreviewData.environment
    environment.status = .crashing
    environment.problem = "queue crashed (exit status: 1); it starts again on its own\n  Connection refused [tcp://127.0.0.1:6379]"
    return EnvironmentStatusBar(model: PreviewData.model(), environment: environment)
        .frame(width: 1000)
        .background(Color(.surfaceApp))
}

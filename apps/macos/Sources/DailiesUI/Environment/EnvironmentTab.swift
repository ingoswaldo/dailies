import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// A worktree session's Environment tab (prototype screen 04): its status bar, then its
/// processes with their logs, its database, the env values Dailies wrote and its setup steps.
/// It reads the core's environment view again whenever an event says the session's
/// environment changed, and never polls.
struct EnvironmentTab: View {
    let model: HostModel
    let session: SessionView
    /// What the core last said, and when it said it, for the waits a crashed process counts
    /// down. Kept while the next read runs, so the tab doesn't flash empty.
    @State private var read: Read?
    /// Why the core couldn't say, when it couldn't.
    @State private var problem: String?

    /// One read of the environment view.
    struct Read {
        let environment: EnvironmentView
        let at: Date
    }

    private var revision: Int { model.environmentRevisions[session.reference] ?? 0 }

    var body: some View {
        VStack(spacing: 0) {
            if let read {
                EnvironmentStatusBar(model: model, environment: read.environment)
                ScrollView(.vertical) {
                    cards(read)
                        .padding(EdgeInsets(top: 16, leading: 24, bottom: 24, trailing: 24))
                }
                .scrollBounceBehavior(.basedOnSize)
            } else if let problem {
                Text(problem)
                    .foregroundStyle(Color(.signalDangerText))
                    .textSelection(.enabled)
                    .padding(24)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: revision) { await load() }
    }

    private func cards(_ read: Read) -> some View {
        let environment = read.environment
        return VStack(alignment: .leading, spacing: 16) {
            ProcessesCard(model: model, environment: environment, readAt: read.at)
            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: 300), spacing: 16, alignment: .top)],
                alignment: .leading, spacing: 16
            ) {
                DatabaseCard(model: model, session: environment.session, database: environment.database)
                EnvValuesCard(env: environment.env)
                SetupStepsCard(steps: environment.setupSteps, readyInMs: environment.readyInMs)
            }
        }
    }

    private func load() async {
        // A burst of events, such as a setup's steps, reads the core once.
        if read != nil {
            try? await Task.sleep(for: .milliseconds(100))
        }
        guard !Task.isCancelled else { return }
        do {
            let environment = try await model.environment(of: session.reference)
            guard !Task.isCancelled else { return }
            read = Read(environment: environment, at: .now)
            problem = nil
        } catch {
            guard !Task.isCancelled else { return }
            problem = message(of: error)
        }
    }
}

#Preview("Environment tab") {
    EnvironmentTabPreview()
        .frame(width: 1100, height: 900)
        .background(Color(.surfaceApp))
}

/// The tab as it looks once the core has answered: previews have no core to ask.
private struct EnvironmentTabPreview: View {
    var body: some View {
        let environment = PreviewData.environment
        VStack(spacing: 0) {
            EnvironmentStatusBar(model: PreviewData.model(), environment: environment)
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    ProcessesCard(model: PreviewData.model(), environment: environment, readAt: .now)
                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 300), spacing: 16, alignment: .top)],
                        alignment: .leading, spacing: 16
                    ) {
                        DatabaseCard(
                            model: PreviewData.model(), session: environment.session,
                            database: environment.database)
                        EnvValuesCard(env: environment.env)
                        SetupStepsCard(steps: environment.setupSteps, readyInMs: environment.readyInMs)
                    }
                }
                .padding(EdgeInsets(top: 16, leading: 24, bottom: 24, trailing: 24))
            }
        }
    }
}

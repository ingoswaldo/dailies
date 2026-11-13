import DailiesBindings
import DailiesDesign
import SwiftUI

/// A worktree session's summary beside its agent (prototype screen 02): its environment.
///
/// The Changes card joins with #28. "What the agent knows" (AG-6) is P1.
struct SessionSummary: View {
    let session: SessionView

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            EnvironmentCard(session: session)
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Session summary")
    }
}

/// The session's processes, each running or stopped, and its session database.
///
/// The prototype's Details link goes to the Environment tab once #27 lands.
private struct EnvironmentCard: View {
    let session: SessionView

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Environment").font(.system(size: 13, weight: .semibold))
            if session.processes.isEmpty {
                Text("No processes yet.")
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.textMuted))
            } else {
                Grid(alignment: .leading, horizontalSpacing: 10, verticalSpacing: 12) {
                    ForEach(session.processes, id: \.name) { process in
                        ProcessRow(process: process)
                    }
                }
            }
            if let database {
                Hairline()
                HStack(spacing: 8) {
                    Image(systemName: "cylinder")
                        .foregroundStyle(Color(.textMuted))
                        .accessibilityHidden(true)
                    // The core names a session database by its file's path: the file name is
                    // its name, the path a hover away.
                    Text((database.name as NSString).lastPathComponent)
                        .font(.system(size: 12, design: .monospaced))
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .textSelection(.enabled)
                }
                .help(tilde(database.name))
                .accessibilityElement(children: .combine)
                .accessibilityLabel("Session database")
                .accessibilityValue(database.name)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }

    /// Its session database, from what the core recorded it owns.
    private var database: OwnedView? {
        session.owned.first { $0.kind == "database" }
    }
}

/// A process's dot, name, port and whether it runs.
private struct ProcessRow: View {
    let process: ProcessView

    var body: some View {
        let family: ColourFamily = process.running ? .green : .grey
        GridRow {
            StateDot(colour: family)
            Text(process.name)
                .font(.system(size: 13, weight: .medium))
                .lineLimit(1)
            Text(verbatim: ":\(process.port)")
                .font(.system(size: 12, design: .monospaced))
                .foregroundStyle(Color(.textMuted))
                .frame(maxWidth: .infinity, alignment: .leading)
            Text(process.running ? "Running" : "Stopped")
                .font(.system(size: 12))
                .foregroundStyle(family.textColor)
        }
    }
}

#Preview("Session summary") {
    SessionSummary(session: PreviewData.session)
        .padding(24)
        .frame(width: 330)
        .background(Color(.surfaceApp))
}

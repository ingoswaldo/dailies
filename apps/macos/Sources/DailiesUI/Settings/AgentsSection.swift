import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Settings › Agents: every agent definition the core lists, built in first then custom,
/// with whether its command was detected. Listed again when the section appears, on
/// Rescan, and after each add, edit or remove; never by polling.
struct AgentsSection: View {
    let model: HostModel
    @State private var form: AgentFormRequest?
    @State private var isRescanning = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            AgentsHeader(isRescanning: isRescanning, rescan: rescan) { form = .add }
            switch model.agents {
            case .loading:
                ProgressView()
                    .controlSize(.small)
                    .frame(maxWidth: .infinity)
                    .padding(24)
            case .failed(let why):
                Text(why)
                    .font(.system(size: 13))
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(12)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .box(.error)
                    .padding(18)
            case .loaded(let agents):
                AgentsTable(agents: agents) { form = .edit($0) }
            }
        }
        .card()
        .clipShape(RoundedRectangle(cornerRadius: 12))
        // Runs when the section appears, and again once the host has started.
        .task(id: model.isStarting) { await model.loadAgents() }
        .sheet(item: $form) { request in
            AgentForm(model: model, request: request)
        }
    }

    /// Lists the agents again, which reruns detection.
    private func rescan() {
        isRescanning = true
        Task {
            await model.loadAgents()
            isRescanning = false
        }
    }
}

/// The section's title, what it lists, Rescan and Add custom agent.
private struct AgentsHeader: View {
    let isRescanning: Bool
    let rescan: () -> Void
    let add: () -> Void

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Agents")
                    .font(.system(size: 15, weight: .semibold))
                    .accessibilityAddTraits(.isHeader)
                Text("Found on your PATH or in the folders agent installers use. Each runs in a terminal with its own login — Dailies never sees an API key.")
                    .font(.system(size: 12.5))
                    .foregroundStyle(Color(.textMuted))
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 12)
            Button(action: rescan) {
                HStack(spacing: 8) {
                    if isRescanning { ProgressView().controlSize(.mini) }
                    Text("Rescan")
                }
            }
            .buttonStyle(DailiesButtonStyle.secondary.height(36))
            .disabled(isRescanning)
            Button("Add custom agent", action: add)
                .buttonStyle(DailiesButtonStyle.primary.height(36))
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 16)
        .bottomBorder()
    }
}

/// The agents, one row each, under the column headings.
private struct AgentsTable: View {
    let agents: [AgentView]
    let edit: (AgentView) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            AgentColumns(
                agent: heading("Agent"), command: heading("Command"), status: heading("Status"),
                trailing: Color.clear
            )
            .padding(.vertical, 10)
            .edgeBorder(.bottom, .lineRow)
            .accessibilityHidden(true)
            ForEach(agents, id: \.key) { agent in
                if agent.builtIn {
                    AgentRow(agent: agent)
                } else {
                    Button { edit(agent) } label: { AgentRow(agent: agent) }
                        .buttonStyle(EditableRowStyle())
                        .accessibilityHint("Edits this custom agent")
                }
            }
        }
    }

    private func heading(_ title: String) -> some View {
        Text(title)
            .font(.system(size: 12.5))
            .foregroundStyle(Color(.textMuted))
    }
}

/// One agent: its name and origin, its command line, and whether it was detected. A custom
/// agent ends with its edit control; a built-in one has none.
private struct AgentRow: View {
    let agent: AgentView

    var body: some View {
        AgentColumns(
            agent: name, command: command, status: AgentStatus(found: agent.found),
            // Hidden rather than left out, so a built-in row keeps the column.
            trailing: Image(systemName: "pencil")
                .foregroundStyle(Color(.textMuted))
                .opacity(agent.builtIn ? 0 : 1)
                .accessibilityHidden(true)
        )
        .padding(.vertical, 11)
        .contentShape(Rectangle())
        .edgeBorder(.bottom, .lineRow)
        .accessibilityElement(children: .combine)
    }

    private var name: some View {
        HStack(spacing: 8) {
            Text(agent.name)
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(Color(.textPrimary))
                .lineLimit(1)
            Text(agent.builtIn ? "Built-in" : "Custom")
                .badge()
        }
    }

    /// The command, then its arguments, each as the core keeps it.
    private var command: some View {
        Text(([agent.command] + agent.arguments).joined(separator: " "))
            .font(.system(size: 12, design: .monospaced))
            .foregroundStyle(Color(.textSoft))
            .lineLimit(2)
            .truncationMode(.middle)
            .textSelection(.enabled)
    }
}

/// Detected, with the path the command was found at, or Not found.
private struct AgentStatus: View {
    let found: String?

    var body: some View {
        if let found {
            VStack(alignment: .leading, spacing: 2) {
                Text("Detected")
                    .font(.system(size: 13))
                    .foregroundStyle(Color(.stateGreenText))
                Text(found)
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(Color(.textFaint))
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .help(found)
        } else {
            Text("Not found")
                .font(.system(size: 13))
                .foregroundStyle(Color(.textMuted))
        }
    }
}

/// The table's columns, so the headings and every row line up.
private struct AgentColumns<Agent: View, Command: View, Status: View, Trailing: View>: View {
    let agent: Agent
    let command: Command
    let status: Status
    let trailing: Trailing

    var body: some View {
        HStack(alignment: .center, spacing: 16) {
            agent.frame(width: 210, alignment: .leading)
            command.frame(maxWidth: .infinity, alignment: .leading)
            status.frame(width: 220, alignment: .leading)
            trailing.frame(width: 16)
        }
        .padding(.horizontal, 18)
    }
}

/// A custom agent's row: `surface.hover` under the pointer, as it opens its edit form.
private struct EditableRowStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        EditableRow(configuration: configuration)
    }
}

private struct EditableRow: View {
    let configuration: ButtonStyleConfiguration
    @State private var isHovered = false

    var body: some View {
        configuration.label
            .background(isHovered || configuration.isPressed ? Color(.surfaceHover) : .clear)
            .onHover { isHovered = $0 }
    }
}

#Preview("Agents") {
    AgentsSection(model: PreviewData.model(agents: .loaded(PreviewData.agents)))
        .padding(24)
        .frame(width: 900)
        .background(Color(.surfaceApp))
}

#Preview("Agents, failed") {
    AgentsSection(model: PreviewData.model(agents: .failed("could not look for the agents")))
        .padding(24)
        .frame(width: 900)
        .background(Color(.surfaceApp))
}

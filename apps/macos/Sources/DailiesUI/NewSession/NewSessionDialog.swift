import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The New session dialog (prototype screen 07): the project, the mode, a worktree
/// session's branch, base branch and database, the agent and its first prompt. Every change
/// previews again through the core, which checks the branch, picks the defaults, builds the
/// session URL and describes the database; this view only shows what it returns. Creating
/// closes the dialog once the session is recorded, before its setup ends.
struct NewSessionDialog: View {
    let model: HostModel
    @Environment(\.dismiss) private var dismiss

    @State private var project: String
    /// `worktree` or `single`; nil until picked, so the preview's default mode applies.
    @State private var mode: String?
    @State private var branch = ""
    /// nil for the default base branch.
    @State private var baseBranch: String?
    /// `shared`, `clone` or `empty`; nil for the config's mode.
    @State private var database: String?
    /// The agent's key; nil for No agent once `isAgentPicked`.
    @State private var agent: String?
    /// The user picked an agent chip, so a new preview doesn't preselect one.
    @State private var isAgentPicked = false
    @State private var prompt = ""
    /// The user confirmed starting a single session beside an active one (SE-5).
    @State private var isActiveAcknowledged = false
    @State private var preview: SessionPreviewView?
    /// The inputs `preview` is of; Create waits until it matches the form.
    @State private var previewed: Inputs?
    /// Why the core couldn't preview the form.
    @State private var previewProblem: String?
    /// Why creating failed; the dialog stays open with it.
    @State private var createProblem: String?
    @State private var isCreating = false

    init(model: HostModel, project: String?) {
        self.model = model
        _project = State(initialValue: project ?? model.projects.first?.name ?? "")
    }

    /// What the preview depends on; a change previews again.
    private struct Inputs: Hashable {
        var project: String
        var mode: String?
        var branch: String
        var baseBranch: String?
        var database: String?
        var agent: String?
    }

    private var inputs: Inputs {
        Inputs(
            project: project, mode: mode, branch: branch, baseBranch: baseBranch,
            database: database, agent: agent)
    }

    /// How long typing pauses before the core previews again.
    private static let debounce: Duration = .milliseconds(250)

    private var isWorktree: Bool { (preview?.mode ?? .worktree) == .worktree }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    projectField
                    modeField
                    if let preview {
                        if isWorktree {
                            worktreeFields(preview)
                        } else {
                            singleFields(preview)
                        }
                        agentField(preview)
                        promptField
                        FlowStrip(preview: preview, agentName: agentName(preview), mainCheckoutURL: mainCheckoutURL)
                    }
                }
                .padding(24)
            }
            Divider()
            footer
        }
        .frame(minWidth: 620, idealWidth: 680, minHeight: 600, idealHeight: 760)
        .background(Color(.surfacePanel))
        .task(id: inputs) { await refreshPreview() }
    }

    private var header: some View {
        HStack {
            Text("New session").font(.title.weight(.bold))
            Spacer()
            Button { dismiss() } label: { Image(systemName: "xmark") }
                .buttonStyle(.close)
                .accessibilityLabel("Close")
        }
        .padding(24)
    }

    private var projectField: some View {
        Field(label: "Project", problem: nil) {
            Picker("Project", selection: projectBinding) {
                ForEach(model.projects, id: \.name) { project in
                    Text(projectLabel(project)).tag(project.name)
                }
            }
            .fieldPicker()
        }
    }

    private var modeField: some View {
        Field(label: "Mode", problem: nil) {
            HStack(alignment: .top, spacing: 10) {
                ChoiceCard(
                    title: "Worktree session",
                    text: "Own branch, folder, database and URL. Runs in parallel. Agent optional.",
                    isOn: isWorktree
                ) { pickMode("worktree") }
                ChoiceCard(
                    title: "Single session",
                    text:
                        "An agent in the main checkout \(tilde(preview?.mainCheckout ?? "")), on its current branch. No setup.",
                    isOn: !isWorktree
                ) { pickMode("single") }
            }
        }
    }

    @ViewBuilder
    private func worktreeFields(_ preview: SessionPreviewView) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Field(label: "Branch · new, or a teammate's", problem: nil) {
                TextField("feat-checkout-v2", text: $branch)
                    .textFieldStyle(.field)
                    .font(.body.monospaced())
                    .onChange(of: branch) { createProblem = nil }
                if let check = preview.branch, previewed?.branch == branch {
                    Text(check.message)
                        .font(.callout)
                        .foregroundStyle(Color(check.outcome == .problem ? .signalDanger : .textMuted))
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity)
            Field(label: "Base branch", problem: preview.baseBranchProblem) {
                Picker("Base branch", selection: baseBinding(preview)) {
                    ForEach(preview.baseBranches, id: \.name) { base in
                        Text(base.isDefault ? "\(base.name) (default)" : base.name)
                            .tag(String?.some(base.name))
                    }
                }
                .font(.body.monospaced())
                .fieldPicker()
            }
            .frame(maxWidth: .infinity)
        }
        if let problem = preview.configProblem {
            Text(problem).font(.callout).foregroundStyle(Color(.signalDanger)).fixedSize(horizontal: false, vertical: true)
        }
        if preview.database != nil || preview.databaseProblem != nil {
            Field(label: "Database", problem: preview.databaseProblem) {
                if let shown = preview.database {
                    HStack(spacing: 8) {
                        ForEach(Self.databaseModes, id: \.mode) { option in
                            Chip(label: option.label, isOn: shown.mode == option.mode) {
                                database = option.mode
                            }
                        }
                    }
                    Text(shown.description)
                        .font(.callout)
                        .foregroundStyle(Color(.textMuted))
                        .fixedSize(horizontal: false, vertical: true)
                    Text("Default: \(shown.defaultMode), from the \(shown.defaultOrigin)")
                        .font(.caption)
                        .foregroundStyle(Color(.textFaint))
                }
            }
        }
    }

    private static let databaseModes: [(mode: String, label: String)] = [
        ("shared", "Shared with main"), ("clone", "Clone from main"), ("empty", "Empty"),
    ]

    @ViewBuilder
    private func singleFields(_ preview: SessionPreviewView) -> some View {
        Text("Works in \(tilde(preview.mainCheckout)), on \(preview.mainCheckoutBranch).")
            .font(.callout)
            .foregroundStyle(Color(.textMuted))
        if let warning = preview.singleWarning {
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Color(.accentIcon))
                VStack(alignment: .leading, spacing: 8) {
                    Text(warning).fixedSize(horizontal: false, vertical: true)
                    Toggle("Start anyway", isOn: $isActiveAcknowledged)
                        // Checkboxes take the amber fill, not the darker text shade.
                        .tint(Color(.accentFill))
                }
            }
            .padding(12)
            .box(.warning)
        }
    }

    @ViewBuilder
    private func agentField(_ preview: SessionPreviewView) -> some View {
        let detected = preview.agents.filter { $0.found != nil }
        let shownProblem = detected.isEmpty && !isWorktree ? nil : preview.agentProblem
        Field(
            label: isWorktree ? "Agent · optional · detected on this Mac" : "Agent · detected on this Mac",
            problem: shownProblem
        ) {
            HStack(spacing: 8) {
                ForEach(detected, id: \.key) { found in
                    Chip(label: found.name, isOn: agent == found.key) { pickAgent(found.key) }
                }
                if isWorktree {
                    if !detected.isEmpty { Divider().frame(height: 20) }
                    Chip(label: "No agent", isOn: agent == nil) { pickAgent(nil) }
                }
            }
            Text(agentHint(detected: detected))
                .font(.callout)
                .foregroundStyle(Color(.textMuted))
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func agentHint(detected: [AgentView]) -> String {
        if !isWorktree {
            return detected.isEmpty
                ? "No agent was found on this Mac. Agents are set up in Settings › Agents."
                : "A single session always has an agent. It works in the main checkout, on its current branch."
        }
        return agent == nil
            ? "No agent: a running copy of the branch, for example to try a teammate's work. You can start an agent later."
            : "Optional for a worktree session."
    }

    private var promptField: some View {
        Field(label: "First prompt (optional)", problem: nil) {
            TextEditor(text: $prompt)
                .font(.body)
                .fieldEditor()
                .frame(maxHeight: 120)
                .disabled(agent == nil)
                .opacity(agent == nil ? 0.45 : 1)
        }
    }

    private var footer: some View {
        HStack {
            if let problem = createProblem ?? previewProblem {
                Text(problem).foregroundStyle(Color(.signalDanger)).textSelection(.enabled).lineLimit(3)
            }
            Spacer()
            Button("Cancel") { dismiss() }
                .keyboardShortcut(.cancelAction)
                .buttonStyle(.secondary)
                .controlSize(.large)
            Button("Create session", action: create)
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.primary)
                .controlSize(.large)
                .disabled(!canCreate)
        }
        .padding(16)
    }

    /// The core sees no problem in the form as it is now, and a single session beside an
    /// active one is confirmed.
    private var canCreate: Bool {
        guard let preview, !isCreating, previewed == inputs, preview.canCreate else { return false }
        return isWorktree || preview.singleWarning == nil || isActiveAcknowledged
    }

    private var projectBinding: Binding<String> {
        Binding(
            get: { project },
            set: { newProject in
                guard newProject != project else { return }
                project = newProject
                mode = nil
                baseBranch = nil
                database = nil
                isAgentPicked = false
                isActiveAcknowledged = false
                createProblem = nil
            })
    }

    private func baseBinding(_ preview: SessionPreviewView) -> Binding<String?> {
        Binding(
            get: { baseBranch ?? preview.baseBranch },
            set: { baseBranch = $0 })
    }

    private func pickMode(_ picked: String) {
        mode = picked
        createProblem = nil
        if picked == "single", agent == nil { isAgentPicked = false }
    }

    private func pickAgent(_ key: String?) {
        agent = key
        isAgentPicked = true
    }

    /// The name of the agent picked, for the footer strip.
    private func agentName(_ preview: SessionPreviewView) -> String? {
        guard let agent else { return nil }
        return preview.agents.first { $0.key == agent }?.name
    }

    /// The main checkout URL of the chosen project, if the user set one.
    private var mainCheckoutURL: String? {
        model.projects.first { $0.name == project }?.mainCheckout.url
    }

    private func projectLabel(_ project: ProjectOverviewView) -> String {
        let preset = project.preset.map { "\($0.prefix(1).uppercased())\($0.dropFirst()) · " } ?? ""
        return "\(project.name) — \(preset)\(tilde(project.mainCheckout.path))"
    }

    private var choices: SessionChoices {
        SessionChoices(
            agent: agent,
            firstPrompt: agent == nil || prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? nil : prompt,
            baseBranch: isWorktree ? baseBranch : nil,
            database: isWorktree ? database : nil)
    }

    /// Previews the form once typing pauses. A newer change cancels this one. Preselects the
    /// first detected agent until the user picks one.
    private func refreshPreview() async {
        guard !project.isEmpty else { return }
        let asked = inputs
        try? await Task.sleep(for: Self.debounce)
        if Task.isCancelled { return }
        var request = choices
        request.firstPrompt = nil
        do {
            let result = try await model.previewSession(
                project: project, mode: mode, branch: branch, choices: request)
            if Task.isCancelled { return }
            preview = result
            previewed = asked
            previewProblem = nil
            if !isAgentPicked {
                let first = result.agents.first { $0.found != nil }?.key
                if agent != first {
                    agent = first
                    return
                }
            }
        } catch {
            if Task.isCancelled { return }
            previewProblem = message(of: error)
        }
    }

    private func create() {
        guard let preview else { return }
        isCreating = true
        createProblem = nil
        let (project, branch, choices) = (project, branch, choices)
        let isWorktree = isWorktree
        let acknowledge = preview.singleWarning != nil && isActiveAcknowledged
        Task {
            defer { isCreating = false }
            do {
                if isWorktree {
                    try await model.createSession(project: project, branch: branch, choices: choices)
                } else if let agent = choices.agent {
                    try await model.createSingleSession(
                        project: project, agent: agent, firstPrompt: choices.firstPrompt,
                        acknowledgeActive: acknowledge)
                }
                dismiss()
            } catch {
                createProblem = message(of: error)
            }
        }
    }
}

/// What happens once Create session is pressed, under the form, and the session URL.
private struct FlowStrip: View {
    let preview: SessionPreviewView
    let agentName: String?
    /// Where the user's own setup serves the main checkout, named for a single session.
    var mainCheckoutURL: String?

    /// Where the user's app stays while a single session works in the main checkout.
    private var mainCheckoutNote: String {
        mainCheckoutURL.map { "Your app stays at \($0); Dailies doesn't run or change it." }
            ?? "Dailies doesn't change the main checkout."
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if preview.mode == .worktree {
                HStack(spacing: 8) {
                    Text("Worktree and branch")
                    Image(systemName: "arrow.right").foregroundStyle(Color(.textFaint))
                    Text("Environment: files, dependencies, database, processes")
                    if let agentName {
                        Image(systemName: "arrow.right").foregroundStyle(Color(.textFaint))
                        Text("\(agentName) starts once it's ready").fontWeight(.medium)
                    }
                }
                if let url = preview.branch?.sessionUrl {
                    let suffixed = preview.branch?.isSlugSuffixed == true
                        ? " · another session has this name, so a suffix is added" : ""
                    Text("Live at \(url)\(suffixed)")
                        .font(.caption)
                        .foregroundStyle(Color(.textMuted))
                }
            } else {
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: "house").foregroundStyle(Color(.textMuted))
                    Text(
                        "\(agentName ?? "The agent") starts in \(tilde(preview.mainCheckout)) right away, with no setup. \(mainCheckoutNote)"
                    )
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .font(.callout)
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(.surfaceApp), in: RoundedRectangle(cornerRadius: 10))
        .overlay(
            RoundedRectangle(cornerRadius: 10).strokeBorder(style: StrokeStyle(lineWidth: 1, dash: [4]))
                .foregroundStyle(Color(.lineDashed)))
    }
}

/// A mode card: its title, what it means, and whether it is picked.
private struct ChoiceCard: View {
    let title: String
    let text: String
    let isOn: Bool
    let pick: () -> Void

    var body: some View {
        Button(action: pick) {
            VStack(alignment: .leading, spacing: 4) {
                Text(title).font(.headline)
                Text(text).font(.callout).foregroundStyle(Color(.textMuted))
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .topLeading)
            .background(Color(isOn ? .accentTint : .surfaceApp), in: RoundedRectangle(cornerRadius: 10))
            .overlay(
                RoundedRectangle(cornerRadius: 10).strokeBorder(Color(isOn ? .accentFill : .lineStrong)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

/// A pill to pick one of a few options.
private struct Chip: View {
    let label: String
    let isOn: Bool
    let pick: () -> Void

    var body: some View {
        Button(action: pick) {
            Text(isOn ? "✓ \(label)" : label)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .foregroundStyle(Color(isOn ? .accentOnFill : .textSoft))
                .background(Color(isOn ? .accentFill : .surfaceApp), in: Capsule())
                .overlay(Capsule().strokeBorder(Color(isOn ? .accentFill : .lineStrong)))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

#Preview("New session") {
    NewSessionDialog(model: PreviewData.model(), project: "shop")
}

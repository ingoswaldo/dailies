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
    /// The user lets the branch's own `.dailies.toml` run. Another branch needs it again.
    @State private var isConfigAccepted = false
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
            DialogHeader("New session") { dismiss() }
            ScrollView {
                VStack(alignment: .leading, spacing: 13) {
                    projectField
                    modeField
                    if let preview {
                        if isWorktree {
                            worktreeFields(preview)
                        } else {
                            singleFields(preview)
                        }
                        agentField(preview)
                        // No agent, no prompt: hidden rather than dimmed, as in the prototype.
                        if agent != nil {
                            promptField
                        }
                        FlowStrip(preview: preview, agentName: agentName(preview), mainCheckoutURL: mainCheckoutURL)
                    }
                }
                .dialogBody()
            }
            footer
        }
        .frame(minWidth: 620, idealWidth: 680, minHeight: 600, idealHeight: 760)
        .dialogSheet()
        .task(id: inputs) { await refreshPreview() }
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
            // Both cards as tall as the taller one.
            .fixedSize(horizontal: false, vertical: true)
            .padding(.top, 2)
        }
    }

    @ViewBuilder
    private func worktreeFields(_ preview: SessionPreviewView) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Field(label: "Branch", detail: "· new, or a teammate's", problem: nil) {
                TextField("feat-checkout-v2", text: $branch)
                    .textFieldStyle(.field)
                    .font(.body.monospaced())
                    .onChange(of: branch) {
                        createProblem = nil
                        isConfigAccepted = false
                    }
                if let check = preview.branch, previewed?.branch == branch {
                    Text(check.message)
                        .font(.system(size: 12))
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
            Text(problem).font(.system(size: 12)).foregroundStyle(Color(.signalDanger))
                .fixedSize(horizontal: false, vertical: true)
        }
        if let warning = preview.configWarning {
            ConsentBox(warning: warning, consent: "I've read it; run its commands", isOn: $isConfigAccepted)
        }
        if preview.database != nil || preview.databaseProblem != nil {
            Field(label: "Database", problem: preview.databaseProblem) {
                if let shown = preview.database {
                    WrappingHStack(spacing: 8, lineSpacing: 8) {
                        ForEach(Self.databaseModes, id: \.mode) { option in
                            Chip(label: option.label, isOn: shown.mode == option.mode, height: 38, marksPick: false) {
                                database = option.mode
                            }
                        }
                    }
                    .padding(.top, 2)
                    Hint(shown.description)
                    Text("Default: \(shown.defaultMode), from the \(shown.defaultOrigin)")
                        .font(.system(size: 11))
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
        Hint("Works in \(tilde(preview.mainCheckout)), on \(preview.mainCheckoutBranch).")
        if let warning = preview.singleWarning {
            ConsentBox(warning: warning, consent: "Start anyway", isOn: $isActiveAcknowledged)
        }
    }

    @ViewBuilder
    private func agentField(_ preview: SessionPreviewView) -> some View {
        let detected = preview.agents.filter { $0.found != nil }
        let shownProblem = detected.isEmpty && !isWorktree ? nil : preview.agentProblem
        Field(
            label: "Agent",
            detail: isWorktree ? "· optional · detected on this Mac" : "· detected on this Mac",
            problem: shownProblem
        ) {
            WrappingHStack(spacing: 8, lineSpacing: 8) {
                ForEach(detected, id: \.key) { found in
                    Chip(label: found.name, isOn: agent == found.key) { pickAgent(found.key) }
                }
                if isWorktree {
                    if !detected.isEmpty {
                        Rectangle()
                            .fill(Color(.lineStrong))
                            .frame(width: 1, height: 32)
                            .padding(.horizontal, 2)
                            .padding(.vertical, 4)
                            .accessibilityHidden(true)
                    }
                    Chip(label: "No agent", isOn: agent == nil) { pickAgent(nil) }
                }
            }
            .padding(.top, 2)
            Hint(agentHint(detected: detected))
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
        Field(label: "First prompt", detail: "(optional)", problem: nil) {
            TextEditor(text: $prompt)
                .font(.body)
                .lineSpacing(3)
                .fieldEditor(minHeight: 60)
                .frame(maxHeight: 120)
        }
    }

    private var footer: some View {
        HStack(spacing: 10) {
            if let problem = createProblem ?? previewProblem {
                Text(problem).font(.system(size: 12)).foregroundStyle(Color(.signalDanger))
                    .textSelection(.enabled).lineLimit(3)
            }
            Spacer(minLength: 0)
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
        .dialogFooter()
    }

    /// The core sees no problem in the form as it is now, and a single session beside an
    /// active one is confirmed, or a branch's own config accepted.
    private var canCreate: Bool {
        guard let preview, !isCreating, previewed == inputs, preview.canCreate else { return false }
        return isWorktree
            ? preview.configWarning == nil || isConfigAccepted
            : preview.singleWarning == nil || isActiveAcknowledged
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
                isConfigAccepted = false
                createProblem = nil
            })
    }

    private func baseBinding(_ preview: SessionPreviewView) -> Binding<String?> {
        Binding(
            get: { baseBranch ?? preview.baseBranch },
            set: {
                baseBranch = $0
                isConfigAccepted = false
            })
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
            database: isWorktree ? database : nil,
            acceptsBranchConfig: isWorktree && isConfigAccepted)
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

/// A warning that needs the user's consent before the session can be created.
private struct ConsentBox: View {
    let warning: String
    /// What the checkbox says.
    let consent: String
    @Binding var isOn: Bool

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "exclamationmark.triangle").foregroundStyle(Color(.accentIcon))
            VStack(alignment: .leading, spacing: 8) {
                Text(warning).fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
                Toggle(consent, isOn: $isOn)
                    .toggleStyle(.checkbox)
                    .foregroundStyle(Color(.textPrimary))
                    // Checkboxes take the amber fill, not the darker text shade.
                    .tint(Color(.accentFill))
            }
        }
        .font(.system(size: 13))
        .lineSpacing(3)
        .padding(.vertical, 10)
        .padding(.horizontal, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .box(.warning)
    }
}

/// What happens once Create session is pressed, under the form, and the session URL: the
/// prototype's dashed strip.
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
        let shape = RoundedRectangle(cornerRadius: 8)
        VStack(alignment: .leading, spacing: 6) {
            if preview.mode == .worktree {
                WrappingHStack(spacing: 8, lineSpacing: 4) {
                    Text("Worktree and branch")
                    arrow
                    Text("Environment: files, dependencies, database, processes")
                    if let agentName {
                        arrow
                        Text("\(agentName) starts once it's ready")
                            .fontWeight(.medium)
                            .foregroundStyle(Color(.textPrimary))
                    }
                }
                if let url = preview.branch?.sessionUrl {
                    Text("Live at \(url)\(urlNote)")
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.textFaint))
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else {
                HStack(alignment: .top, spacing: 10) {
                    Image(systemName: "house").foregroundStyle(Color(.textMuted))
                    Text(
                        "\(agentName ?? "The agent") starts in \(tilde(preview.mainCheckout)) right away, with no setup. \(mainCheckoutNote)"
                    )
                    .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .font(.system(size: 13))
        .foregroundStyle(Color(.textSoft))
        .padding(.vertical, 12)
        .padding(.horizontal, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(.surfaceApp), in: shape)
        .overlay(shape.strokeBorder(Color(.lineStronger), style: StrokeStyle(lineWidth: 1, dash: [4, 3])))
    }

    private var arrow: some View {
        Text("→").foregroundStyle(Color(.textFaint)).accessibilityHidden(true)
    }

    /// What follows the URL: a slug suffix, and that the agent waits for the setup.
    private var urlNote: String {
        var note = ""
        if preview.branch?.isSlugSuffixed == true {
            note += " · another session has this name, so a suffix is added"
        }
        if agentName != nil {
            note += " · the agent never races dependency installs or the database clone"
        }
        return note
    }
}

/// A mode card (the prototype's `.choice`): its title, what it means, and whether it is
/// picked, on the amber tint once picked.
private struct ChoiceCard: View {
    let title: String
    let text: String
    let isOn: Bool
    let pick: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 10)
        Button(action: pick) {
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Color(.textPrimary))
                Text(text)
                    .font(.system(size: 12))
                    .lineSpacing(2)
                    .foregroundStyle(Color(.textMuted))
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.vertical, 12)
            .padding(.horizontal, 14)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(Color(isOn ? .accentTint : .surfaceApp), in: shape)
            .overlay(shape.strokeBorder(Color(isOn ? .accentFill : .lineStrong)))
            .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

/// A pill to pick one of a few options (the prototype's `.pill`): amber once picked, with a
/// "✓" before the label when `marksPick`, as the agent pills.
private struct Chip: View {
    let label: String
    let isOn: Bool
    var height: CGFloat = 40
    var marksPick = true
    let pick: () -> Void

    var body: some View {
        Button(action: pick) {
            Text(isOn && marksPick ? "✓ \(label)" : label)
                .font(.system(size: 13, weight: .medium))
                .lineLimit(1)
                .padding(.horizontal, 14)
                .frame(minHeight: height)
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

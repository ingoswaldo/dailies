import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Which form Settings › Agents opens: a new custom agent, or one to edit.
enum AgentFormRequest: Identifiable {
    case add
    case edit(AgentView)

    var id: String {
        switch self {
        case .add: ""
        case .edit(let agent): agent.key
        }
    }
}

/// What the user typed into the agent form. Swift checks nothing beyond Name and Command
/// being filled in, and never splits a string into arguments: the core is the only
/// validator.
struct AgentDraft {
    /// One argument row, with an identity that survives editing and reordering.
    struct Argument: Identifiable {
        let id = UUID()
        var value: String
    }

    /// How the agent takes its first prompt, as the form offers it.
    enum Prompt: CaseIterable {
        case none, positional, flag
    }

    /// How the agent resumes its conversation, as the form offers it.
    enum Resume: CaseIterable {
        case none, latest, exact
    }

    var name = ""
    var command = ""
    var arguments: [Argument] = []
    var prompt = Prompt.none
    /// The flag before the prompt; kept while another choice is picked.
    var flag = ""
    var resume = Resume.none
    /// The arguments that resume the latest conversation; kept while another choice is
    /// picked, as are the flags.
    var resumeArguments: [Argument] = []
    var startFlag = ""
    var resumeFlag = ""

    init() {}

    init(_ agent: AgentView) {
        name = agent.name
        command = agent.command
        arguments = agent.arguments.map { Argument(value: $0) }
        switch agent.prompt {
        case .none: prompt = .none
        case .positional: prompt = .positional
        case .flag(let flag):
            prompt = .flag
            self.flag = flag
        }
        switch agent.resume {
        case .none: resume = .none
        case .latest(let arguments):
            resume = .latest
            resumeArguments = arguments.map { Argument(value: $0) }
        case .exact(let startFlag, let resumeFlag):
            resume = .exact
            self.startFlag = startFlag
            self.resumeFlag = resumeFlag
        case .reported:
            // Only a built-in agent has it, and the form never edits one.
            resume = .none
        }
    }

    var canSave: Bool { !name.isEmpty && !command.isEmpty }

    var promptArgument: PromptArgumentView {
        switch prompt {
        case .none: .none
        case .positional: .positional
        case .flag: .flag(flag: flag)
        }
    }

    var resumeArgument: ResumeArgumentView {
        switch resume {
        case .none: .none
        case .latest: .latest(arguments: resumeArguments.map(\.value))
        case .exact: .exact(startFlag: startFlag, resumeFlag: resumeFlag)
        }
    }

    var newAgent: NewAgent {
        NewAgent(
            name: name, command: command, arguments: arguments.map(\.value), prompt: promptArgument,
            resume: resumeArgument)
    }

    /// Every field, so an edit can change any of them, the prompt and resume arguments back
    /// to none too.
    var edit: AgentEdit {
        AgentEdit(
            name: name, command: command, arguments: arguments.map(\.value), prompt: promptArgument,
            resume: resumeArgument)
    }
}

extension [AgentDraft.Argument] {
    /// Moves the argument `id` names `offset` rows, staying within the list.
    mutating func move(_ id: AgentDraft.Argument.ID, by offset: Int) {
        guard let index = firstIndex(where: { $0.id == id }) else { return }
        let target = index + offset
        guard indices.contains(target) else { return }
        swapAt(index, target)
    }
}

/// Add custom agent, or the edit form of a custom agent with its key shown and Remove. It
/// sends what the user typed; what the core refuses keeps the form open with its message.
struct AgentForm: View {
    let model: HostModel
    let request: AgentFormRequest
    @Environment(\.dismiss) private var dismiss
    /// Seeded once from `request`; the form owns it from then on.
    @State private var draft: AgentDraft
    @State private var isSaving = false
    @State private var problem: String?
    @State private var isConfirmingRemoval = false

    init(model: HostModel, request: AgentFormRequest) {
        self.model = model
        self.request = request
        switch request {
        case .add: _draft = State(initialValue: AgentDraft())
        case .edit(let agent): _draft = State(initialValue: AgentDraft(agent))
        }
    }

    /// The agent being edited; `nil` when adding one.
    private var editing: AgentView? {
        if case .edit(let agent) = request { agent } else { nil }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            DialogHeader(editing.map { "Edit \($0.name)" } ?? "Add custom agent") { dismiss() }
                .disabled(isSaving)
            VStack(alignment: .leading, spacing: 16) {
                if let editing {
                    Field(label: "Key", detail: "· how commands name it; it stays", problem: nil) {
                        Text(editing.key)
                            .font(.system(size: 13, design: .monospaced))
                            .foregroundStyle(Color(.textSoft))
                            .textSelection(.enabled)
                    }
                }
                Field(label: "Name", problem: nil) {
                    TextField("Aider", text: $draft.name).textFieldStyle(.field)
                }
                Field(label: "Command", problem: nil) {
                    TextField("aider", text: $draft.command)
                        .textFieldStyle(.field)
                        .font(.system(size: 13, design: .monospaced))
                    Hint("One program: a name found on your PATH or in the folders agent installers use, or an absolute path. It saves even before it is detected.")
                }
                Field(label: "Arguments", detail: "· one per row, passed as typed", problem: nil) {
                    ArgumentRows(arguments: $draft.arguments)
                }
                PromptField(draft: $draft)
                ResumeField(draft: $draft)
                if let problem {
                    Text(problem)
                        .font(.system(size: 13))
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .box(.error)
                }
            }
            .dialogBody()
            footer
        }
        .frame(width: 560)
        .dialogSheet()
        .interactiveDismissDisabled(isSaving)
        .cancelsOnEscape(isEnabled: !isSaving) { dismiss() }
        .alert(
            "Remove \(editing?.name ?? "this agent")?", isPresented: $isConfirmingRemoval
        ) {
            Button("Remove", role: .destructive, action: remove)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("New sessions can no longer use it. Agents already running keep running.")
        }
    }

    private var footer: some View {
        HStack(spacing: 10) {
            if editing != nil {
                Button("Remove…") { isConfirmingRemoval = true }
                    .buttonStyle(.danger)
                    .disabled(isSaving)
            }
            Spacer()
            Button("Cancel") { dismiss() }
                .buttonStyle(.secondary)
                .disabled(isSaving)
            Button(action: save) {
                HStack(spacing: 8) {
                    if isSaving { ProgressView().controlSize(.small) }
                    Text(editing == nil ? "Add agent" : "Save")
                }
            }
            .buttonStyle(.primary)
            .keyboardShortcut(.defaultAction)
            .disabled(isSaving || !draft.canSave)
        }
        .controlSize(.large)
        .dialogFooter()
    }

    private func save() {
        let draft = draft
        run {
            if let editing {
                try await model.editAgent(editing.key, edit: draft.edit)
            } else {
                try await model.addAgent(draft.newAgent)
            }
        }
    }

    private func remove() {
        guard let editing else { return }
        run { try await model.removeAgent(editing.key) }
    }

    /// Runs `call`, closing the form once it succeeds, or showing why the core refused it.
    private func run(_ call: @escaping () async throws -> Void) {
        isSaving = true
        problem = nil
        Task {
            defer { isSaving = false }
            do {
                try await call()
                dismiss()
            } catch {
                problem = message(of: error)
            }
        }
    }
}

/// Arguments, one per row, which can be added, removed and moved up or down.
private struct ArgumentRows: View {
    @Binding var arguments: [AgentDraft.Argument]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach($arguments) { $argument in
                HStack(spacing: 6) {
                    TextField("--flag", text: $argument.value)
                        .textFieldStyle(.field)
                        .font(.system(size: 13, design: .monospaced))
                        .accessibilityLabel("Argument")
                    Button { arguments.move(argument.id, by: -1) } label: {
                        Label("Move up", systemImage: "chevron.up")
                    }
                    .buttonStyle(.close)
                    .disabled(arguments.first?.id == argument.id)
                    Button { arguments.move(argument.id, by: 1) } label: {
                        Label("Move down", systemImage: "chevron.down")
                    }
                    .buttonStyle(.close)
                    .disabled(arguments.last?.id == argument.id)
                    Button { arguments.removeAll { $0.id == argument.id } } label: {
                        Label("Remove argument", systemImage: "xmark")
                    }
                    .buttonStyle(.close)
                }
            }
            Button { arguments.append(AgentDraft.Argument(value: "")) } label: {
                Label("Add argument", systemImage: "plus")
                    .font(.system(size: 13))
            }
            .buttonStyle(.accentLink)
        }
    }
}

/// How the agent takes its first prompt: none, last, or after a flag.
private struct PromptField: View {
    @Binding var draft: AgentDraft

    var body: some View {
        Field(label: "Prompt argument", detail: "· how a session's first prompt reaches it", problem: nil) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 20) {
                    Radio("None", isOn: draft.prompt == .none) { draft.prompt = .none }
                    Radio("Positional", detail: "goes last", isOn: draft.prompt == .positional) {
                        draft.prompt = .positional
                    }
                    Radio("Flag", isOn: draft.prompt == .flag) { draft.prompt = .flag }
                }
                if draft.prompt == .flag {
                    TextField("--prompt", text: $draft.flag)
                        .textFieldStyle(.field)
                        .font(.system(size: 13, design: .monospaced))
                        .accessibilityLabel("Flag")
                }
            }
        }
    }
}

/// How the agent resumes its conversation (AG-7): it can't, by arguments that resume the
/// latest conversation in the checkout, or by the conversation id Dailies picks.
private struct ResumeField: View {
    @Binding var draft: AgentDraft

    var body: some View {
        Field(label: "Resume argument", detail: "· how starting it again resumes its conversation", problem: nil) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 20) {
                    Radio("None", detail: "starts fresh", isOn: draft.resume == .none) { draft.resume = .none }
                    Radio("Latest", detail: "in the checkout", isOn: draft.resume == .latest) {
                        draft.resume = .latest
                    }
                    Radio("By id", isOn: draft.resume == .exact) { draft.resume = .exact }
                }
                switch draft.resume {
                case .none:
                    EmptyView()
                case .latest:
                    ArgumentRows(arguments: $draft.resumeArguments)
                    Hint("The arguments that resume the latest conversation, such as --continue.")
                case .exact:
                    HStack(spacing: 8) {
                        TextField("--session-id", text: $draft.startFlag)
                            .textFieldStyle(.field)
                            .font(.system(size: 13, design: .monospaced))
                            .accessibilityLabel("Start flag")
                        TextField("--resume", text: $draft.resumeFlag)
                            .textFieldStyle(.field)
                            .font(.system(size: 13, design: .monospaced))
                            .accessibilityLabel("Resume flag")
                    }
                    Hint("Dailies picks the id: the first flag starts a conversation with it, the second resumes it.")
                }
            }
        }
    }
}

#Preview("Add custom agent") {
    AgentForm(model: PreviewData.model(), request: .add)
        .padding(24)
        .background(Color(.surfaceBackdrop))
}

#Preview("Edit a custom agent") {
    AgentForm(model: PreviewData.model(), request: .edit(PreviewData.aider))
        .padding(24)
        .background(Color(.surfaceBackdrop))
}

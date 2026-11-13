import AppKit
import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The Add project dialog (prototype screen 08): a git repository, its name, the stack
/// preset and default session mode of the `.dailies.toml` draft, and the main checkout URL.
/// Every change previews again through the core, which checks the folder and name and
/// builds the draft and the effective config; this view only shows what it returns.
struct AddProjectDialog: View {
    let model: HostModel
    @Environment(\.dismiss) private var dismiss

    @State private var path = ""
    @State private var name = ""
    /// The user typed a name, so a new folder doesn't refill it.
    @State private var isNameEdited = false
    /// `laravel`, or nil for none.
    @State private var stack: String?
    /// The user picked a preset, so the suggestion doesn't replace it.
    @State private var isStackPicked = false
    @State private var mode = "worktree"
    @State private var url = ""
    @State private var preview: ProjectPreviewView?
    /// The inputs `preview` is of; Add waits until it matches the form.
    @State private var previewed: Inputs?
    /// Why the core couldn't preview the form.
    @State private var previewProblem: String?
    /// Why adding failed; the dialog stays open with it.
    @State private var addProblem: String?
    @State private var isAdding = false

    /// What the preview depends on; a change previews again.
    private struct Inputs: Hashable {
        var path: String
        var name: String?
        var stack: String?
        var mode: String
    }

    private var inputs: Inputs {
        Inputs(path: path, name: isNameEdited ? name : nil, stack: stack, mode: mode)
    }

    /// How long typing pauses before the core previews again.
    private static let debounce: Duration = .milliseconds(250)

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    fields
                    panels
                }
                .padding(24)
            }
            Divider()
            footer
        }
        .frame(minWidth: 880, idealWidth: 1000, minHeight: 560, idealHeight: 680)
        .background(Color(.surfacePanel))
        .task(id: inputs) { await refreshPreview() }
    }

    private var header: some View {
        HStack(alignment: .top) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Add project").font(.title.weight(.bold))
                Text(
                    "Point Dailies at a git repository. Pick a stack preset, and Dailies drafts a short .dailies.toml with only what differs."
                )
                .foregroundStyle(Color(.textMuted))
            }
            Spacer()
            Button { dismiss() } label: { Image(systemName: "xmark") }
                .buttonStyle(.close)
                .accessibilityLabel("Close")
        }
        .padding(24)
    }

    private var fields: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 12) {
                Field(label: "Repository folder", problem: preview?.folderProblem) {
                    HStack {
                        TextField("~/Code/shop", text: $path)
                            .textFieldStyle(.field)
                            .font(.body.monospaced())
                            .onChange(of: path) { folderChanged() }
                        Button("Choose…", action: chooseFolder)
                            .buttonStyle(.secondary)
                    }
                }
                .frame(maxWidth: .infinity)
                Field(label: "Project name", problem: hasFolder ? preview?.nameProblem : nil) {
                    TextField("shop", text: nameBinding)
                        .textFieldStyle(.field)
                        .font(.body.monospaced())
                }
                .frame(width: 260)
            }
            HStack(alignment: .top, spacing: 24) {
                Field(label: "Stack preset", problem: nil) {
                    Picker("Stack preset", selection: stackBinding) {
                        Text("Laravel").tag(String?.some("laravel"))
                        Text("None").tag(String?.none)
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    .frame(width: 200)
                }
                .disabled(isExistingFile)
                Field(label: "Default session mode", problem: nil) {
                    Picker("Default session mode", selection: $mode) {
                        Text("Worktree").tag("worktree")
                        Text("Single").tag("single")
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    .frame(width: 200)
                }
                .disabled(isExistingFile)
                Field(label: "Main checkout URL (optional)", problem: nil) {
                    TextField("https://shop.test", text: $url)
                        .textFieldStyle(.field)
                        .font(.body.monospaced())
                }
                .frame(maxWidth: .infinity)
            }
            if isExistingFile {
                Text(
                    "This repository has its own .dailies.toml, so its values apply; the preset and mode aren't used."
                )
                .font(.callout)
                .foregroundStyle(Color(.textMuted))
            }
        }
    }

    @ViewBuilder
    private var panels: some View {
        if let preview, preview.folderProblem == nil {
            HStack(alignment: .top, spacing: 16) {
                VStack(alignment: .leading, spacing: 16) {
                    if !preview.findings.isEmpty {
                        FindingsCard(findings: preview.findings)
                    }
                    ConfigFilePanel(file: preview.configFile, stack: stack)
                }
                .frame(maxWidth: .infinity)
                EffectiveConfigPanel(text: preview.effectiveConfig, problem: preview.configProblem)
                    .frame(maxWidth: .infinity)
            }
        }
    }

    private var footer: some View {
        HStack {
            if let problem = addProblem ?? previewProblem {
                Text(problem).foregroundStyle(Color(.signalDanger)).textSelection(.enabled).lineLimit(3)
            }
            Spacer()
            Button("Cancel") { dismiss() }
                .keyboardShortcut(.cancelAction)
                .buttonStyle(.secondary)
                .controlSize(.large)
            Button("Add project", action: add)
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.primary)
                .controlSize(.large)
                .disabled(!canAdd)
        }
        .padding(16)
    }

    private var hasFolder: Bool { !path.isEmpty }

    private var isExistingFile: Bool { preview?.configFile?.isExisting == true }

    /// No folder, name or config problem, and the preview is of what the form shows now.
    private var canAdd: Bool {
        guard let preview, hasFolder, !isAdding, previewed == inputs else { return false }
        return preview.folderProblem == nil && preview.nameProblem == nil
            && preview.configProblem == nil
    }

    private var nameBinding: Binding<String> {
        Binding(
            get: { name },
            set: { newName in
                name = newName
                isNameEdited = true
            })
    }

    private var stackBinding: Binding<String?> {
        Binding(
            get: { stack },
            set: { newStack in
                stack = newStack
                isStackPicked = true
            })
    }

    /// A new folder gets the core's suggestions again, unless the user chose otherwise.
    private func folderChanged() {
        isStackPicked = false
        addProblem = nil
    }

    private func chooseFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.prompt = "Choose"
        panel.message = "Choose the top folder of a git repository."
        if panel.runModal() == .OK, let folder = panel.url {
            path = folder.path
        }
    }

    private var choices: ProjectChoices {
        ProjectChoices(
            name: isNameEdited ? name : nil,
            stack: stack,
            defaultMode: mode,
            url: url.trimmingCharacters(in: .whitespaces).isEmpty ? nil : url)
    }

    /// Previews the form once typing pauses. A newer change cancels this one.
    private func refreshPreview() async {
        guard hasFolder else {
            preview = nil
            previewed = nil
            return
        }
        let asked = inputs
        try? await Task.sleep(for: Self.debounce)
        if Task.isCancelled { return }
        let expanded = (path as NSString).expandingTildeInPath
        do {
            var request = choices
            request.url = nil
            let result = try await model.previewProject(path: expanded, choices: request)
            if Task.isCancelled { return }
            preview = result
            previewed = asked
            previewProblem = nil
            if !isNameEdited { name = result.suggestedName ?? "" }
            if !isStackPicked, result.folderProblem == nil, stack != result.suggestedStack {
                stack = result.suggestedStack
            }
        } catch {
            if Task.isCancelled { return }
            preview = nil
            previewed = nil
            previewProblem = String(describing: error)
        }
    }

    private func add() {
        isAdding = true
        addProblem = nil
        let expanded = (path as NSString).expandingTildeInPath
        let request = choices
        Task {
            defer { isAdding = false }
            do {
                try await model.addProject(path: expanded, choices: request)
                dismiss()
            } catch let CoreError.Api(_, message) {
                addProblem = message
            } catch {
                addProblem = String(describing: error)
            }
        }
    }
}

/// The project preview's findings, what the folder showed, as the prototype's card: a ✓
/// row per finding, with its evidence under it. Its heading keeps the prototype's word.
private struct FindingsCard: View {
    let findings: [FindingView]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Detected").font(.system(size: 13, weight: .semibold))
            VStack(alignment: .leading, spacing: 9) {
                ForEach(findings, id: \.label) { finding in
                    HStack(alignment: .firstTextBaseline, spacing: 10) {
                        Text("✓")
                            .foregroundStyle(Color(.signalSuccess))
                            .frame(width: 16, alignment: .leading)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(finding.label).font(.system(size: 13, weight: .medium))
                            Text(finding.evidence)
                                .font(.system(size: 11.5, design: .monospaced))
                                .foregroundStyle(Color(.textFaint))
                                .textSelection(.enabled)
                        }
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityLabel("Found \(finding.label), \(finding.evidence)")
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color(.surfaceApp), in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color(.lineDefault)))
    }
}

#Preview("Add project") {
    AddProjectDialog(model: PreviewData.model())
}

#Preview("Findings") {
    FindingsCard(findings: PreviewData.findings)
        .padding()
        .frame(width: 460)
}

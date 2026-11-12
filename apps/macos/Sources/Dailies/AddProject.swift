import AppKit
import DailiesBindings
import SwiftUI

/// The Add project dialog (prototype screen 08): a git repository, its name, the stack
/// preset and default session mode of the `.dailies.toml` draft, and the main checkout URL.
/// Every change previews again through the core, which checks the folder and name and
/// builds the draft and the effective config; this view only shows what it returns.
struct AddProjectDialog: View {
    @ObservedObject var model: HostModel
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
                ConfigFilePanel(file: preview.configFile, stack: stack)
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

/// A labelled form field with its problem, if any, under it.
struct Field<Content: View>: View {
    let label: String
    let problem: String?
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(.callout.weight(.medium))
            content
            if let problem {
                Text(problem)
                    .font(.callout)
                    .foregroundStyle(Color(.signalDanger))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

/// A dark, monospaced panel with a title bar and a footer, as the prototype's terminals.
private struct Panel<Accessory: View, Content: View>: View {
    let title: Text
    @ViewBuilder let accessory: Accessory
    @ViewBuilder let content: Content
    let footer: Text

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                title.font(.callout.weight(.medium))
                Spacer()
                accessory
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            Divider()
            ScrollView([.vertical, .horizontal]) {
                content
                    .font(.system(size: 12, design: .monospaced))
                    .textSelection(.enabled)
                    .padding(14)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 160, maxHeight: 420)
            Divider()
            footer
                .font(.caption)
                .foregroundStyle(Color(.textMuted))
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
        }
        .background(Color(.surfaceTerminal), in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Color(.lineDefault)))
    }
}

/// The repository's `.dailies.toml` as is, or the draft adding would write.
private struct ConfigFilePanel: View {
    let file: ConfigFileView?
    let stack: String?

    var body: some View {
        Panel(title: title, accessory: { EmptyView() }, content: { content }, footer: footer)
    }

    private var title: Text {
        let kind = file?.isExisting == true ? "existing · read-only" : "draft"
        return Text(".dailies.toml ").font(.callout.monospaced())
            + Text("· \(kind)").foregroundStyle(Color(.textFaint))
    }

    @ViewBuilder
    private var content: some View {
        if let file, !file.text.isEmpty {
            Text(file.text)
        } else {
            Text("Nothing differs from the defaults, so no file will be written.")
                .foregroundStyle(Color(.textMuted))
        }
    }

    private var footer: Text {
        if file?.isExisting == true {
            return Text("Dailies never changes this file. Edit it in your editor.")
        }
        let preset = stack.map { "The \($0) preset supplies the rest. " } ?? ""
        return Text(
            "\(preset)Commit it to share the setup; personal overrides go in .dailies.local.toml.")
    }
}

/// The effective config as `dailies config show` prints it, each value's source as a chip.
private struct EffectiveConfigPanel: View {
    let text: String?
    let problem: String?

    var body: some View {
        Panel(
            title: Text("Effective config ") + Text("· read-only").foregroundStyle(Color(.textFaint)),
            accessory: {
                HStack(spacing: 6) {
                    OriginChip(origin: "preset")
                    OriginChip(origin: ".dailies.toml")
                    OriginChip(origin: ".dailies.local.toml")
                }
            },
            content: { content },
            footer: Text(
                "Same as dailies config show. To change a value, set it in .dailies.toml."))
    }

    @ViewBuilder
    private var content: some View {
        if let problem {
            Text(problem).foregroundStyle(Color(.signalDanger))
        } else if let text {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(ConfigLine.Numbered.lines(of: text)) { line in
                    ConfigLine(line: line.text)
                }
            }
            // Lines are numbered within one text: new text gets new lines, so a number
            // never names another text's line.
            .id(text)
        }
    }
}

/// One line of the effective config, with its trailing `# <origin>` comment as a chip.
private struct ConfigLine: View {
    let line: String

    /// A line of the config text and its number in it; lines repeat, so the text alone
    /// can't name one.
    struct Numbered: Identifiable {
        let id: Int
        let text: String

        static func lines(of text: String) -> [Numbered] {
            text.split(separator: "\n", omittingEmptySubsequences: false).enumerated().map {
                Numbered(id: $0.offset, text: String($0.element))
            }
        }
    }

    var body: some View {
        let (text, origin) = Self.split(line)
        HStack(spacing: 8) {
            Text(text.isEmpty ? " " : text)
                .foregroundStyle(Color(text.hasPrefix("[") || text.hasPrefix("#") ? .textMuted : .textSoft))
                .lineLimit(1)
                .fixedSize()
            if let origin {
                Spacer(minLength: 8)
                OriginChip(origin: origin)
            }
        }
    }

    /// `line` without its origin comment, and the origin, when it ends in one the config
    /// show names.
    static func split(_ line: String) -> (String, String?) {
        guard let range = line.range(of: "  # ", options: .backwards) else { return (line, nil) }
        let origin = String(line[range.upperBound...])
        let isOrigin =
            origin == ".dailies.toml" || origin == ".dailies.local.toml" || origin.hasSuffix(" preset")
        guard isOrigin else { return (line, nil) }
        let text = line[..<range.lowerBound].replacingOccurrences(
            of: "\\s+$", with: "", options: .regularExpression)
        return (text, origin.hasSuffix(" preset") ? "preset" : origin)
    }
}

private struct OriginChip: View {
    let origin: String

    var body: some View {
        Text(origin)
            .font(.caption2.monospaced())
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .foregroundStyle(Color(tokens.text))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Color(tokens.border)))
    }

    /// The prototype's `.src` tag: amber for the committed file, blue for the local one.
    private var tokens: (text: ColorToken, border: ColorToken) {
        switch origin {
        case ".dailies.toml": (.textHighlight, .boxWarningBorder)
        case ".dailies.local.toml": (.signalInfoText, .boxInfoBorder)
        default: (.textMuted, .lineStrong)
        }
    }
}

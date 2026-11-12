import DailiesBindings
import DailiesDesign
import SwiftUI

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
struct ConfigFilePanel: View {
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
struct EffectiveConfigPanel: View {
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

#Preview("Config panels") {
    HStack(alignment: .top, spacing: 16) {
        ConfigFilePanel(
            file: ConfigFileView(text: "stack = \"laravel\"\n", isExisting: false, isWritten: true), stack: "laravel")
        EffectiveConfigPanel(
            text: "[app]\nurl = \"https://shop.test\"  # .dailies.toml\nport = 8000  # laravel preset\n",
            problem: nil)
    }
    .padding()
    .frame(width: 900)
}

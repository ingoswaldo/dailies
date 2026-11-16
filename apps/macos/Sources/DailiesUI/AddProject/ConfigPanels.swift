import DailiesBindings
import DailiesDesign
import SwiftUI

/// A deep, monospaced panel with a head and a footer, as the prototype's `.term`: 12pt muted
/// text in the head, `line.terminal` hairlines under the head and over the footer.
private struct Panel<Accessory: View, Content: View>: View {
    let title: Text
    /// Long lines scroll sideways rather than being cut.
    var scrollsSideways = false
    @ViewBuilder let accessory: Accessory
    @ViewBuilder let content: Content
    let footer: Text
    /// The scroll view's visible size.
    @State private var viewport: CGSize = .zero

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                title.lineLimit(1)
                Spacer(minLength: 8)
                accessory
            }
            .font(.system(size: 12))
            .foregroundStyle(Color(.textMuted))
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            Hairline(.lineTerminal)
            ScrollView(scrollsSideways ? [.vertical, .horizontal] : .vertical) {
                content
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(Color(.textSoft))
                    .textSelection(.enabled)
                    .padding(.vertical, 12)
                    .padding(.horizontal, 14)
                    // At least the visible size, so short text starts at the top left
                    // rather than in the middle when it scrolls both ways.
                    .frame(minWidth: viewport.width, minHeight: viewport.height, alignment: .topLeading)
            }
            // Measured behind the scroll view, so the panel still grows with its text.
            .background {
                GeometryReader { proxy in
                    Color.clear
                        .onAppear { viewport = proxy.size }
                        .onChange(of: proxy.size) { _, size in viewport = size }
                }
            }
            .frame(minHeight: 160, maxHeight: 420)
            Hairline(.lineTerminal)
            footer
                .font(.system(size: 12))
                .foregroundStyle(Color(.textMuted))
                .lineSpacing(3)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
        }
        .terminalCard()
    }
}

/// Whether a config line is a TOML section header, such as `[copy]` or `[[install]]`.
private func isSectionHeader(_ line: some StringProtocol) -> Bool {
    line.hasPrefix("[")
}

/// The repository's `.dailies.toml` as is, or the draft adding would write.
struct ConfigFilePanel: View {
    let file: ConfigFileView?
    let stack: String?

    var body: some View {
        Panel(title: title, scrollsSideways: true, accessory: { EmptyView() }, content: { content }, footer: footer)
    }

    private var title: Text {
        let kind = file?.isExisting == true ? "existing · read-only" : "draft"
        return Text(".dailies.toml").font(.system(size: 12.5, design: .monospaced))
            .foregroundStyle(Color(.textPrimary))
            + Text(" · \(kind)").foregroundStyle(Color(.textFaint))
    }

    @ViewBuilder
    private var content: some View {
        if let file, !file.text.isEmpty {
            Self.highlighted(file.text).lineSpacing(5)
        } else {
            Text("Nothing differs from the defaults, so no file will be written.")
                .foregroundStyle(Color(.textMuted))
        }
    }

    /// The file as one text, so it selects as one, with its section headers in
    /// `text.highlight`.
    static func highlighted(_ text: String) -> Text {
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false)
        return lines.enumerated().reduce(Text(verbatim: "")) { joined, numbered in
            let (index, line) = numbered
            let shown = Text(verbatim: String(line))
                .foregroundStyle(Color(isSectionHeader(line) ? .textHighlight : .textSoft))
            return index == 0 ? shown : joined + Text(verbatim: "\n") + shown
        }
    }

    private var footer: Text {
        if file?.isExisting == true {
            return Text("Dailies never changes this file. Edit it in your editor.")
        }
        let preset = stack.map { Text("The ") + mono($0) + Text(" preset supplies the rest. ") } ?? Text("")
        return preset + Text("Commit it to share the setup; personal overrides go in ")
            + mono(".dailies.local.toml") + Text(".")
    }
}

/// A file or command name in a panel's footer.
private func mono(_ text: String) -> Text {
    Text(verbatim: text).font(.system(size: 12, design: .monospaced))
}

/// The effective config as `dailies config show` prints it, each value's source as a chip.
struct EffectiveConfigPanel: View {
    let text: String?
    let problem: String?

    var body: some View {
        Panel(
            title: Text("Effective config").fontWeight(.medium).foregroundStyle(Color(.textPrimary))
                + Text(" · read-only").foregroundStyle(Color(.textFaint)),
            accessory: {
                HStack(spacing: 6) {
                    OriginChip(origin: "preset")
                    OriginChip(origin: ".dailies.toml")
                    OriginChip(origin: ".dailies.local.toml")
                }
            },
            content: { content },
            footer: Text("Same as ") + mono("dailies config show") + Text(". To change a value, set it in ")
                + mono(".dailies.toml") + Text("."))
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
            .font(.system(size: 11.5, design: .monospaced))
            // Lines are numbered within one text: new text gets new lines, so a number
            // never names another text's line.
            .id(text)
        }
    }
}

/// One line of the effective config, with its trailing `# <origin>` comment as a chip in a
/// right-aligned column. A long value is cut with an ellipsis, its whole line in the help.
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
        HStack(spacing: 10) {
            Text(verbatim: text.isEmpty ? " " : text)
                .foregroundStyle(Color(color(of: text, origin: origin)))
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
                .help(text)
            if let origin {
                OriginChip(origin: origin)
            }
        }
        .frame(minHeight: 20)
    }

    /// Section headers in `text.highlight`, as in the prototype; comments muted.
    private func color(of text: String, origin: String?) -> ColorToken {
        if origin == nil, isSectionHeader(text) { return .textHighlight }
        if text.hasPrefix("#") { return .textMuted }
        return .textSoft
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

/// Where a config value comes from, as the prototype's `.src` tag: 10.5pt text in a 4pt-corner
/// outline, amber for the committed file, blue for the local one.
private struct OriginChip: View {
    let origin: String

    var body: some View {
        Text(verbatim: origin)
            .font(.system(size: 10.5))
            .lineLimit(1)
            .padding(.horizontal, 6)
            .padding(.vertical, 1)
            .foregroundStyle(Color(tokens.text))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Color(tokens.border)))
            .fixedSize()
    }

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
            file: ConfigFileView(
                text: "stack = \"laravel\"\n\n[copy]\nlink = [\"storage/app/public\"]\n", isExisting: false,
                isWritten: true),
            stack: "laravel")
        EffectiveConfigPanel(
            text:
                "[app]\nurl = \"https://shop.test\"  # .dailies.toml\nport = 8000  # laravel preset\n\n[env]\nset.SANCTUM_STATEFUL_DOMAINS = \"{{domain}}:{{proxy_port}},{{domain}}\"  # laravel preset\n",
            problem: nil)
    }
    .padding()
    .frame(width: 900)
}

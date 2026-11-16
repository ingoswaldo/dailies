import AppKit
import DailiesBindings
import DailiesDesign
import DailiesModel
import Observation
import SwiftUI

/// One process's logs in a read-only text view that lines are appended to as the core sends
/// them, so a chatty process never makes SwiftUI lay the whole log out again. It follows new
/// lines while scrolled to the bottom and holds its place once scrolled up; its text can be
/// selected.
@MainActor
@Observable
final class LogConsole {
    /// Counts the times the stream ended, as when the environment stopped; the logs pane
    /// attaches again when that happens while the environment runs.
    private(set) var ends = 0
    @ObservationIgnored let scrollView: NSScrollView
    @ObservationIgnored private let textView: NSTextView
    @ObservationIgnored private var stream: LogStream?
    /// Counts attaches, so lines an earlier attach still had queued are dropped.
    @ObservationIgnored private var attaches = 0
    @ObservationIgnored private var lineCount = 0

    /// Lines shown at most; the core keeps 2,000 per process.
    private static let maxLines = 4_000

    init() {
        scrollView = NSTextView.scrollableTextView()
        textView = scrollView.documentView as! NSTextView
        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = true
        textView.drawsBackground = false
        textView.textContainerInset = NSSize(width: 10, height: 10)
        scrollView.drawsBackground = false
        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
    }

    /// Shows the logs of `process` of `session`: what the core kept, then each new line.
    func attach(model: HostModel, session: String, process: String) async {
        detach()
        attaches += 1
        let attach = attaches
        clear()
        let listener = LogForwarder { [weak self] lines in
            guard let self, self.attaches == attach else { return }
            self.append(lines)
        } ended: { [weak self] in
            guard let self, self.attaches == attach else { return }
            self.ends += 1
        }
        do {
            let attached = try await model.attachLogs(of: session, process: process, listener: listener)
            guard attaches == attach else {
                attached.detach()
                return
            }
            stream = attached
        } catch {
            NSLog("Dailies: no logs for %@: %@", session, message(of: error))
        }
    }

    func detach() {
        stream?.detach()
        stream = nil
    }

    private func clear() {
        textView.textStorage?.setAttributedString(NSAttributedString())
        lineCount = 0
    }

    #if DEBUG
    /// Shows `lines` as if the core had sent them: for previews.
    func show(_ lines: [LogLineView]) { append(lines) }
    #endif

    private func append(_ lines: [LogLineView]) {
        guard let storage = textView.textStorage, !lines.isEmpty else { return }
        let isAtBottom = isScrolledToBottom
        let text = NSMutableAttributedString()
        for line in lines {
            text.append(Self.attributed(line))
        }
        storage.beginEditing()
        storage.append(text)
        lineCount += lines.count
        if lineCount > Self.maxLines {
            dropFirst(lineCount - Self.maxLines, of: storage)
        }
        storage.endEditing()
        if isAtBottom {
            textView.scrollToEndOfDocument(nil)
        }
    }

    /// Removes the first `count` lines of `storage`.
    private func dropFirst(_ count: Int, of storage: NSTextStorage) {
        let text = storage.string as NSString
        var end = 0
        for _ in 0..<count {
            let newline = text.range(of: "\n", range: NSRange(location: end, length: text.length - end))
            guard newline.location != NSNotFound else { break }
            end = newline.location + 1
        }
        storage.deleteCharacters(in: NSRange(location: 0, length: end))
        lineCount -= count
    }

    private var isScrolledToBottom: Bool {
        let visible = scrollView.contentView.bounds
        return visible.maxY >= textView.frame.height - 8
    }

    /// A line as it shows: the process's own output in the log colour, Dailies' notes about
    /// it fainter and marked as Dailies'.
    private static func attributed(_ line: LogLineView) -> NSAttributedString {
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineHeightMultiple = 1.25
        let font = NSFont.monospacedSystemFont(ofSize: 12, weight: .regular)
        switch line.source {
        case .process:
            return NSAttributedString(
                string: line.text + "\n",
                attributes: [.font: font, .foregroundColor: ColorToken.textCode.nsColor, .paragraphStyle: paragraph])
        case .dailies:
            return NSAttributedString(
                string: "[dailies] " + line.text + "\n",
                attributes: [
                    .font: NSFont.monospacedSystemFont(ofSize: 12, weight: .medium),
                    .foregroundColor: ColorToken.textHighlight.nsColor, .paragraphStyle: paragraph,
                ])
        }
    }
}

/// Hands the core's log lines to `show`, and the end to `ended`, on the main thread in the
/// order they came.
final class LogForwarder: LogListener {
    private let show: @MainActor @Sendable ([LogLineView]) -> Void
    private let ended: @MainActor @Sendable () -> Void

    init(
        show: @escaping @MainActor @Sendable ([LogLineView]) -> Void,
        ended: @escaping @MainActor @Sendable () -> Void
    ) {
        self.show = show
        self.ended = ended
    }

    func onLines(lines: [LogLineView]) {
        DispatchQueue.main.async { [show] in
            MainActor.assumeIsolated { show(lines) }
        }
    }

    func onEnd() {
        DispatchQueue.main.async { [ended] in
            MainActor.assumeIsolated { ended() }
        }
    }
}

/// The console's text view, in SwiftUI.
struct LogConsoleView: NSViewRepresentable {
    let console: LogConsole

    func makeNSView(context: Context) -> NSScrollView { console.scrollView }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {}
}

#Preview("Log console") {
    let console = LogConsole()
    LogConsoleView(console: console)
        .frame(width: 520, height: 160)
        .background(Color(.surfaceTerminal))
        .task {
            console.show([
                LogLineView(number: 1, process: "server", source: .process, text: "GET /checkout ........ 200 · 41 ms"),
                LogLineView(number: 2, process: "server", source: .process, text: "POST /checkout ....... 302 · 188 ms"),
                LogLineView(number: 3, process: "server", source: .dailies, text: "crashed (exit status: 1); starting again in 1s"),
            ])
        }
}

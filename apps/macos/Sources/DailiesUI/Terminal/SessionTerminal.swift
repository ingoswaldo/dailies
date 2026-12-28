import AppKit
import DailiesBindings
import DailiesModel
import Foundation
import SwiftTerm

/// One of a session's terminals, its agent's or its shell's, in a SwiftTerm view, kept for as
/// long as the app runs so switching sessions is instant. What it shows comes from the core,
/// which keeps the program's output: attaching sends what was kept, then the live output.
@MainActor
final class SessionTerminal {
    let session: String
    let kind: TerminalKind
    let view: TerminalView
    private let model: HostModel
    private let delegate: TerminalDelegate
    private var stream: TerminalStream?
    /// Counts attaches, so output an earlier attach still had queued is dropped.
    private var attaches = 0
    private let typed: AsyncStream<Data>.Continuation

    init(session: String, kind: TerminalKind, model: HostModel) {
        self.session = session
        self.kind = kind
        self.model = model
        view = SessionTerminalView()
        let (typed, continuation) = AsyncStream<Data>.makeStream()
        self.typed = continuation
        delegate = TerminalDelegate(typed: continuation)
        view.terminalDelegate = delegate
        delegate.resized = { [weak self] cols, rows in
            Task { @MainActor in self?.resize(cols: cols, rows: rows) }
        }
        // One writer, so keystrokes reach the program in the order they were typed.
        Task { @MainActor [weak self] in
            for await bytes in typed {
                guard let stream = self?.stream else { continue }
                do {
                    try await stream.write(bytes: bytes)
                } catch {
                    NSLog("Dailies: could not type into a terminal: %@", String(describing: error))
                }
            }
        }
    }

    /// Attaches to the terminal again, as when its program (re)starts: the view is reset,
    /// then shows what the core kept and what comes next. Fails quietly when the program
    /// hasn't started; the Agent tab says so.
    func attach() async {
        stream?.detach()
        stream = nil
        attaches += 1
        let attach = attaches
        // RIS: clears what an earlier attach showed, before the core sends it all again.
        view.feed(byteArray: [0x1b, 0x63][...])
        do {
            let listener = TerminalForwarder { [weak self] bytes in
                guard let self, self.attaches == attach else { return }
                self.view.feed(byteArray: bytes[...])
            }
            let attached = try await model.attachTerminal(of: session, kind: kind, listener: listener)
            guard attaches == attach else {
                attached.detach()
                return
            }
            stream = attached
            let terminal = view.getTerminal()
            resize(cols: terminal.cols, rows: terminal.rows)
        } catch {
            NSLog("Dailies: no %@ terminal for %@: %@", kind.name, session, String(describing: error))
        }
    }

    func detach() {
        stream?.detach()
        stream = nil
        typed.finish()
    }

    private func resize(cols: Int, rows: Int) {
        guard let stream, let cols = UInt16(exactly: cols), let rows = UInt16(exactly: rows),
              cols > 0, rows > 0
        else { return }
        do {
            try stream.resize(cols: cols, rows: rows)
        } catch {
            NSLog("Dailies: could not resize a terminal: %@", String(describing: error))
        }
    }
}

/// Hands a terminal's output to `show`, on the main thread in the order it came.
final class TerminalForwarder: TerminalListener {
    private let show: @MainActor @Sendable ([UInt8]) -> Void

    init(show: @escaping @MainActor @Sendable ([UInt8]) -> Void) {
        self.show = show
    }

    func onOutput(bytes: Data) {
        let bytes = [UInt8](bytes)
        DispatchQueue.main.async { [show] in
            MainActor.assumeIsolated { show(bytes) }
        }
    }

    /// The Agent tab shows the exit, from the session's view.
    func onExit(code: Int32?) {}
}

/// What the terminal view reports: typed input goes to the program, a new size to the
/// terminal. Called on the main thread.
final class TerminalDelegate: TerminalViewDelegate {
    private let typed: AsyncStream<Data>.Continuation
    var resized: ((Int, Int) -> Void)?

    init(typed: AsyncStream<Data>.Continuation) {
        self.typed = typed
    }

    func send(source: TerminalView, data: ArraySlice<UInt8>) {
        typed.yield(Data(data))
    }

    func sizeChanged(source: TerminalView, newCols: Int, newRows: Int) {
        resized?(newCols, newRows)
    }

    /// Opens a web link the user clicked, and nothing else. SwiftTerm's own default opens
    /// any URL or file path, and a program can put any target behind a link's text, such as
    /// a script in the worktree.
    func requestOpenLink(source: TerminalView, link: String, params: [String: String]) {
        guard let url = Self.webURL(link) else { return }
        NSWorkspace.shared.open(url)
    }

    /// `link` as a URL when it is an `http` or `https` one with a host.
    static func webURL(_ link: String) -> URL? {
        guard let url = URL(string: link), let scheme = url.scheme?.lowercased(),
              ["http", "https"].contains(scheme), url.host()?.isEmpty == false
        else { return nil }
        return url
    }

    func setTerminalTitle(source: TerminalView, title: String) {}
    func hostCurrentDirectoryUpdate(source: TerminalView, directory: String?) {}
    func scrolled(source: TerminalView, position: Double) {}
    func rangeChanged(source: TerminalView, startY: Int, endY: Int) {}
}

extension TerminalKind {
    /// `agent` or `shell`, for the logs.
    fileprivate var name: String {
        switch self {
        case .agent: "agent"
        case .shell: "shell"
        }
    }
}

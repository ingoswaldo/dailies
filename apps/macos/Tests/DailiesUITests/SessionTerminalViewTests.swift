import AppKit
import XCTest

@testable import DailiesUI

/// ⌘1–⌘3 show a session's tabs from the Session menu, which gets them before the terminal.
/// One that is disabled (Home, or Environment for a single session) comes on to the
/// terminal, which must not type it.
@MainActor
final class SessionTerminalViewTests: XCTestCase {
    /// The tab shortcuts' keys and their key codes on a US keyboard.
    private let tabKeys: [(String, UInt16)] = [("1", 18), ("2", 19), ("3", 20)]

    func testATabShortcutTypesNothing() async {
        for (character, keyCode) in tabKeys {
            let event = key(character, keyCode: keyCode, modifiers: .command)
            let sent = await bytesSent(for: event, in: SessionTerminalView())
            XCTAssertEqual(sent, [], "⌘\(character)")
        }
    }

    func testATabShortcutTypesNothingWhenTheProgramAsksForTheKittyKeyboard() async {
        let view = SessionTerminalView()
        // CSI > 1 u: the kitty keyboard protocol, which agents such as Claude Code ask for.
        view.feed(text: "\u{1b}[>1u")
        XCTAssertFalse(view.getTerminal().keyboardEnhancementFlags.isEmpty)

        for (character, keyCode) in tabKeys {
            let sent = await bytesSent(for: key(character, keyCode: keyCode, modifiers: .command), in: view)
            XCTAssertEqual(sent, [], "⌘\(character)")
        }
    }

    func testOtherKeysAreTyped() async {
        let sent = await bytesSent(for: key("a", keyCode: 0, modifiers: []), in: SessionTerminalView())
        XCTAssertEqual(sent, [Data("a".utf8)])
    }

    func testOnlyWebLinksOpen() {
        for link in ["https://example.com/a?b=c", "http://localhost:5173", "HTTPS://example.com"] {
            XCTAssertNotNil(TerminalDelegate.webURL(link), link)
        }
        for link in [
            "file:///tmp/run.command", "/tmp/run.command", "run.command", "ssh://host", "vscode://file/a",
            "https:", "",
        ] {
            XCTAssertNil(TerminalDelegate.webURL(link), link)
        }
    }

    /// What `view`, focused in a window, sends its program for `event`.
    private func bytesSent(for event: NSEvent, in view: SessionTerminalView) async -> [Data] {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 400, height: 200), styleMask: [.titled], backing: .buffered,
            defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = view
        window.makeFirstResponder(view)
        let (stream, continuation) = AsyncStream<Data>.makeStream()
        let delegate = TerminalDelegate(typed: continuation)
        view.terminalDelegate = delegate
        view.keyDown(with: event)
        continuation.finish()
        window.contentView = nil
        window.close()
        var sent: [Data] = []
        for await bytes in stream { sent.append(bytes) }
        return sent
    }

    private func key(_ character: String, keyCode: UInt16, modifiers: NSEvent.ModifierFlags) -> NSEvent {
        NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: modifiers, timestamp: 0, windowNumber: 0, context: nil,
            characters: character, charactersIgnoringModifiers: character, isARepeat: false, keyCode: keyCode)!
    }
}

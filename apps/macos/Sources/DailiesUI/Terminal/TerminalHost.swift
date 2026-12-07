import AppKit
import SwiftUI

/// Shows a session terminal's SwiftTerm view, which outlives this view. With `takesFocus`,
/// the terminal gets the keyboard once it is placed: the agent's does, so the shell's under
/// it doesn't take the keyboard from it.
struct TerminalHost: NSViewRepresentable {
    let terminal: SessionTerminal
    var takesFocus = true

    func makeNSView(context: Context) -> NSView {
        let container = NSView()
        place(in: container)
        return container
    }

    func updateNSView(_ container: NSView, context: Context) {
        if terminal.view.superview !== container { place(in: container) }
    }

    /// Takes the size it is offered: the terminal's own size never feeds back into the
    /// layout around it.
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSView, context: Context) -> CGSize? {
        proposal.replacingUnspecifiedDimensions()
    }

    /// Fills `container` by its autoresizing mask: its size comes from SwiftUI's layout
    /// alone, never from constraints of its own.
    private func place(in container: NSView) {
        let view = terminal.view
        view.removeFromSuperview()
        view.translatesAutoresizingMaskIntoConstraints = true
        view.autoresizingMask = [.width, .height]
        view.frame = container.bounds
        container.addSubview(view)
        if takesFocus {
            DispatchQueue.main.async { view.window?.makeFirstResponder(view) }
        }
    }
}

#Preview("Terminal") {
    TerminalHost(terminal: TerminalStore(model: PreviewData.model()).terminal(for: "shop/checkout-v2", kind: .agent))
        .frame(width: 600, height: 300)
}

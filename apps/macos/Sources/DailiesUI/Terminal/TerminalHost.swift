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

    private func place(in container: NSView) {
        let view = terminal.view
        view.removeFromSuperview()
        view.translatesAutoresizingMaskIntoConstraints = false
        container.addSubview(view)
        NSLayoutConstraint.activate([
            view.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            view.topAnchor.constraint(equalTo: container.topAnchor),
            view.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        if takesFocus {
            DispatchQueue.main.async { view.window?.makeFirstResponder(view) }
        }
    }
}

#Preview("Terminal") {
    TerminalHost(terminal: TerminalStore(model: PreviewData.model()).terminal(for: "shop/checkout-v2", kind: .agent))
        .frame(width: 600, height: 300)
}

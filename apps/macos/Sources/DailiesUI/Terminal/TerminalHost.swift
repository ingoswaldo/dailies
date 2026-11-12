import AppKit
import SwiftUI

/// Shows an agent terminal's SwiftTerm view, which outlives this view.
struct TerminalHost: NSViewRepresentable {
    let terminal: AgentTerminal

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
        DispatchQueue.main.async { view.window?.makeFirstResponder(view) }
    }
}

#Preview("Terminal") {
    TerminalHost(terminal: TerminalStore(model: PreviewData.model()).terminal(for: "shop/checkout-v2"))
        .frame(width: 600, height: 300)
}

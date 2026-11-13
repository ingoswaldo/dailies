import AppKit
import DailiesDesign
import SwiftTerm

/// The SwiftTerm view of an agent terminal in the palette (the prototype's `.tui`): SF Mono at
/// 12.5pt in `text.soft` on `surface.terminal`.
///
/// SwiftTerm turns its colours into fixed ones when they are set, so the view sets them
/// again whenever the appearance changes between light and dark.
final class AgentTerminalView: TerminalView {
    init() {
        super.init(frame: .zero, font: NSFont.monospacedSystemFont(ofSize: 12.5, weight: .regular))
        applyPalette()
    }

    required init?(coder: NSCoder) {
        nil
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyPalette()
    }

    /// The palette's colours in the view's appearance.
    private func applyPalette() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            nativeBackgroundColor = resolved(.surfaceTerminal)
            nativeForegroundColor = resolved(.textSoft)
            caretColor = resolved(.textSoft)
            selectedTextBackgroundColor = resolved(.surfaceSelected)
            selectedTextForegroundColor = resolved(.textSelected)
        }
    }

    /// `token`'s colour in the current drawing appearance, fixed.
    private func resolved(_ token: ColorToken) -> NSColor {
        token.nsColor.usingColorSpace(.sRGB) ?? token.nsColor
    }
}

#Preview("Agent terminal view") {
    let view = AgentTerminalView()
    view.feed(text: "> Fix the N+1 query on the invoices index page.\r\n⏺ Read(app/controllers/invoices_controller.rb)\r\n")
    return view
}

import DailiesBindings
import DailiesModel
import SwiftUI

/// The Session menu: every session outcome, each enabled as the selected session's header
/// button is, and all disabled on Home. An item does what its button does: Stop…, Cut… and
/// End… open their confirmation, and so do their shortcuts. Then Start new conversation
/// (AG-7), once the selected session's agent has launched and while it isn't running. Then
/// the selected session's tabs, ⌘1–⌘3 in their order, each enabled when its screen has it.
public struct SessionMenu: View {
    let model: HostModel

    public init(model: HostModel) {
        self.model = model
    }

    public var body: some View {
        let session = model.selectedSession
        ForEach(SessionOutcome.all, id: \.self) { outcome in
            Button(outcome.title) {
                if let session { model.choose(outcome, for: session) }
            }
            .keyboardShortcut(outcome.shortcut)
            .disabled(!(session.map { model.canChoose(outcome, for: $0) } ?? false))
        }
        Divider()
        Button("Start new conversation") {
            if let session { Task { await model.startNewConversation(session) } }
        }
        .disabled(!(session.map { model.canStartNewConversation(for: $0) } ?? false))
        Divider()
        ForEach(SessionTab.allCases, id: \.self) { tab in
            Button(tab.title) { model.show(tab) }
                .keyboardShortcut(tab.shortcut)
                .disabled(!model.canShow(tab))
        }
    }
}

extension SessionOutcome {
    /// ⌥⌘ and a letter, or ⌥⌘⌫ for Cut: none the system or a standard menu uses.
    fileprivate var shortcut: KeyboardShortcut {
        switch self {
        case .keep: KeyboardShortcut("k", modifiers: [.command, .option])
        case .stop: KeyboardShortcut("s", modifiers: [.command, .option])
        case .start: KeyboardShortcut("r", modifiers: [.command, .option])
        case .cut: KeyboardShortcut(.delete, modifiers: [.command, .option])
        case .end: KeyboardShortcut("e", modifiers: [.command, .option])
        }
    }
}

#Preview("Session menu") {
    let model = PreviewData.model()
    model.selection = .session(PreviewData.session.reference)
    return VStack(alignment: .leading) {
        SessionMenu(model: model)
    }
    .padding()
}

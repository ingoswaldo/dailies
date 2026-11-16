import SwiftUI

/// Whether a checkbox is checked, or partly, as a file with some of its changes staged.
public enum CheckState: Sendable {
    case on
    case off
    case mixed
}

/// The prototype's amber checkbox (`accent-color: amber`), with a mixed state: 15pt,
/// outlined while off, filled amber with a check or a dash.
public struct Checkbox: View {
    let state: CheckState
    let label: String
    let action: () -> Void

    /// `label` says what checking it does, for accessibility.
    public init(_ label: String, state: CheckState, action: @escaping () -> Void) {
        self.label = label
        self.state = state
        self.action = action
    }

    public var body: some View {
        let shape = RoundedRectangle(cornerRadius: 4)
        Button(action: action) {
            ZStack {
                if state == .off {
                    shape.fill(Color(.surfaceApp))
                    shape.strokeBorder(Color(.lineStronger))
                } else {
                    shape.fill(Color(.accentFill))
                    Image(systemName: state == .on ? "checkmark" : "minus")
                        .font(.system(size: 9, weight: .heavy))
                        .foregroundStyle(Color(.accentOnFill))
                }
            }
            .frame(width: 15, height: 15)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityValue(spokenState)
        .accessibilityAddTraits(.isToggle)
    }

    private var spokenState: String {
        switch state {
        case .on: "checked"
        case .off: "unchecked"
        case .mixed: "partly checked"
        }
    }
}

#Preview("Checkbox") {
    HStack(spacing: 16) {
        Checkbox("Off", state: .off) {}
        Checkbox("On", state: .on) {}
        Checkbox("Mixed", state: .mixed) {}
    }
    .padding(24)
    .background(Color(.surfacePanel))
}

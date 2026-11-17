import SwiftUI

/// The prototype's amber radio button with its label: 16pt, outlined while off, an amber
/// ring around an amber dot once picked. `detail` follows the label in faint text, as
/// "· default".
public struct Radio: View {
    let label: String
    let detail: String?
    let isOn: Bool
    let pick: () -> Void

    public init(_ label: String, detail: String? = nil, isOn: Bool, pick: @escaping () -> Void) {
        self.label = label
        self.detail = detail
        self.isOn = isOn
        self.pick = pick
    }

    public var body: some View {
        Button(action: pick) {
            HStack(spacing: 10) {
                ZStack {
                    if isOn {
                        Circle().strokeBorder(Color(.accentFill), lineWidth: 1.5)
                        Circle().fill(Color(.accentFill)).frame(width: 8, height: 8)
                    } else {
                        Circle().fill(Color(.surfaceApp))
                        Circle().strokeBorder(Color(.lineStronger))
                    }
                }
                .frame(width: 16, height: 16)
                labelText
                    .font(.system(size: 13))
                    .foregroundStyle(Color(.textPrimary))
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isOn ? [.isSelected] : [])
    }

    private var labelText: Text {
        guard let detail else { return Text(label) }
        return Text(label) + Text(" · \(detail)").foregroundColor(Color(.textFaint))
    }
}

#Preview("Radio") {
    HStack(spacing: 24) {
        Radio("Squash", detail: "default", isOn: true) {}
        Radio("Merge commit", detail: "keeps the 3 commits", isOn: false) {}
        Radio("Rebase", isOn: false) {}
    }
    .padding(24)
    .background(Color(.surfacePanel))
}

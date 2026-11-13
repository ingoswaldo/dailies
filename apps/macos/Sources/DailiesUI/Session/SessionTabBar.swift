import DailiesDesign
import DailiesModel
import SwiftUI

/// The tabs of a session's screen (the prototype's `.tabs`): the selected one in bold over
/// an amber underline.
struct SessionTabBar: View {
    @Binding var selection: SessionTab
    let tabs: [Item]

    /// One tab, with a count beside its title when it has one (Changes).
    struct Item: Identifiable {
        let tab: SessionTab
        let title: String
        var count: Int?

        var id: SessionTab { tab }
    }

    var body: some View {
        HStack(spacing: 4) {
            ForEach(tabs) { item in
                TabButton(item: item, isSelected: selection == item.tab) { selection = item.tab }
            }
        }
        .padding(.horizontal, 24)
        .frame(maxWidth: .infinity, alignment: .leading)
        .bottomBorder()
    }
}

private struct TabButton: View {
    let item: SessionTabBar.Item
    let isSelected: Bool
    let select: () -> Void

    var body: some View {
        Button(action: select) {
            HStack(spacing: 6) {
                Text(item.title)
                if let count = item.count {
                    Text(count, format: .number)
                        .font(.system(size: 11))
                        .foregroundStyle(Color(.textSoft))
                        .padding(.vertical, 1)
                        .padding(.horizontal, 6)
                        .background(Color(.surfaceCount), in: .capsule)
                }
            }
            .font(.system(size: 13, weight: isSelected ? .semibold : .medium))
            .foregroundStyle(Color(isSelected ? .textPrimary : .textMuted))
            .padding(.horizontal, 12)
            .frame(minHeight: 44)
            .overlay(alignment: .bottom) {
                if isSelected {
                    Rectangle().fill(Color(.accentFill)).frame(height: 2)
                }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
}

#Preview("Tab bar") {
    @Previewable @State var selection = SessionTab.agent
    SessionTabBar(selection: $selection, tabs: [.init(tab: .agent, title: "Agent", count: 12)])
        .frame(width: 600)
        .background(Color(.surfaceApp))
}

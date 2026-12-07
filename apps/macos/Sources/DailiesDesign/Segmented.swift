import SwiftUI

/// The prototype's `.seg`: a row of buttons on a panel, the selected one raised, such as
/// Unified / Split.
public struct SegmentedControl<Value: Hashable>: View {
    @Binding var selection: Value
    let segments: [Segment]
    let label: String

    /// One button: its value and its title.
    public struct Segment: Identifiable {
        public let value: Value
        public let title: String

        public init(_ value: Value, _ title: String) {
            self.value = value
            self.title = title
        }

        public var id: Value { value }
    }

    /// `label` names the control for accessibility.
    public init(_ label: String, selection: Binding<Value>, segments: [Segment]) {
        self.label = label
        _selection = selection
        self.segments = segments
    }

    public var body: some View {
        HStack(spacing: 0) {
            ForEach(segments) { segment in
                SegmentButton(title: segment.title, isSelected: segment.value == selection) {
                    selection = segment.value
                }
            }
        }
        .padding(3)
        .background(Color(.surfacePanel), in: RoundedRectangle(cornerRadius: 9))
        .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(Color(.lineControl)))
        .fixedSize()
        .accessibilityElement(children: .contain)
        .accessibilityLabel(label)
    }
}

private struct SegmentButton: View {
    let title: String
    let isSelected: Bool
    let select: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 7)
        Button(action: select) {
            Text(title)
                .font(.system(size: 13, weight: .medium))
                .lineLimit(1)
                .foregroundStyle(Color(isSelected ? .textSelected : .textMuted))
                .padding(.horizontal, 12)
                .frame(minHeight: 34)
                .background {
                    if isSelected {
                        shape.fill(Color(.surfaceSegmentSelected))
                            .shadow(color: Color(.shadowSegmentSelected), radius: 1, y: 1)
                    }
                }
                .contentShape(shape)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
}

#Preview("Segmented control") {
    @Previewable @State var layout = "unified"
    VStack(alignment: .leading, spacing: 16) {
        SegmentedControl(
            "Diff layout", selection: $layout,
            segments: [.init("unified", "Unified"), .init("split", "Split")])
        SegmentedControl(
            "Changes", selection: .constant(1),
            segments: [.init(0, "Uncommitted · 4"), .init(1, "Branch vs main · 12")])
    }
    .padding(24)
    .background(Color(.surfaceApp))
}

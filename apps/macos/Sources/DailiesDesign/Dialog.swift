import SwiftUI

/// A dialog's header (the prototype's `.dhead`): its 18pt title, an optional line under it,
/// and the close button, with no divider below.
public struct DialogHeader: View {
    let title: String
    let subtitle: Text?
    let close: () -> Void

    public init(_ title: String, subtitle: Text? = nil, close: @escaping () -> Void) {
        self.title = title
        self.subtitle = subtitle
        self.close = close
    }

    public var body: some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .font(.system(size: 18, weight: .semibold))
                    .accessibilityAddTraits(.isHeader)
                if let subtitle {
                    subtitle
                        .font(.system(size: 13))
                        .foregroundStyle(Color(.textMuted))
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            Spacer(minLength: 0)
            Button(action: close) { Image(systemName: "xmark") }
                .buttonStyle(.close)
                .accessibilityLabel("Close")
        }
        .padding(.top, 20)
        .padding(.horizontal, 24)
        .padding(.bottom, 8)
    }
}

extension View {
    /// A sheet as the prototype's `.dialog`: the panel colour with 14pt corners and a
    /// `line.strong` edge, in place of the system's sheet background.
    public func dialogSheet() -> some View {
        let shape = RoundedRectangle(cornerRadius: 14)
        return background {
            shape.fill(Color(.surfacePanel))
                .overlay(shape.strokeBorder(Color(.lineStrong)))
        }
        .clipShape(shape)
        // The system's sheet background would show past the rounded corners.
        .presentationBackground(.clear)
    }

    /// A dialog's body (the prototype's `.dbody`): 12pt above, 24pt at the sides, 20pt below.
    public func dialogBody() -> some View {
        padding(.top, 12)
            .padding(.horizontal, 24)
            .padding(.bottom, 20)
    }

    /// Runs `action` on Escape, while `isEnabled`, for a dialog whose Cancel is the default
    /// button: a button has one keyboard shortcut, so Escape gets one of its own, unseen.
    public func cancelsOnEscape(isEnabled: Bool = true, _ action: @escaping () -> Void) -> some View {
        background {
            Button("Cancel", action: action)
                .keyboardShortcut(.cancelAction)
                .disabled(!isEnabled)
                .opacity(0)
                .frame(width: 0, height: 0)
                .accessibilityHidden(true)
        }
    }

    /// A dialog's footer (the prototype's `.dfoot`): its buttons and anything before them,
    /// 16pt above and below and 24pt at the sides, under a `line.default` hairline.
    public func dialogFooter() -> some View {
        padding(.vertical, 16)
            .padding(.horizontal, 24)
            .frame(maxWidth: .infinity)
            .edgeBorder(.top)
    }
}

#Preview("Dialog") {
    VStack(alignment: .leading, spacing: 0) {
        DialogHeader("New session", subtitle: Text("A line under the title.")) {}
        Text("The body").frame(maxWidth: .infinity, alignment: .leading).dialogBody()
        HStack(spacing: 10) {
            Spacer()
            Button("Cancel") {}.buttonStyle(.secondary)
            Button("Create session") {}.buttonStyle(.primary)
        }
        .controlSize(.large)
        .dialogFooter()
    }
    .frame(width: 520)
    .dialogSheet()
    .padding(24)
    .background(Color(.surfaceBackdrop))
}

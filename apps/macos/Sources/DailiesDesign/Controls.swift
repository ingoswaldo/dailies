import SwiftUI

/// The prototype's buttons (`.btn`): primary, secondary and danger. `.controlSize` picks the
/// size: `.small` is the prototype's `sm`, `.large` its `lg`; `height(_:)` sets another
/// height, as the prototype's 36pt buttons inside banners and chips.
public struct DailiesButtonStyle: ButtonStyle {
    public enum Kind: Sendable {
        /// Amber fill: the screen's main action.
        case primary
        /// Outlined.
        case secondary
        /// Outlined in red: stops or removes something.
        case danger
    }

    let kind: Kind
    /// Replaces the control size's height.
    private var height: CGFloat?

    init(kind: Kind) {
        self.kind = kind
    }

    /// The same button, `height` points tall whatever the control size.
    public func height(_ height: CGFloat) -> Self {
        var style = self
        style.height = height
        return style
    }

    public func makeBody(configuration: Configuration) -> some View {
        DailiesButton(kind: kind, height: height, configuration: configuration)
    }
}

extension ButtonStyle where Self == DailiesButtonStyle {
    public static var primary: Self { DailiesButtonStyle(kind: .primary) }
    public static var secondary: Self { DailiesButtonStyle(kind: .secondary) }
    public static var danger: Self { DailiesButtonStyle(kind: .danger) }
}

private struct DailiesButton: View {
    let kind: DailiesButtonStyle.Kind
    let height: CGFloat?
    let configuration: ButtonStyleConfiguration
    @Environment(\.controlSize) private var controlSize
    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovered = false

    /// Height, text size, side padding and corner radius.
    private var metrics: (height: CGFloat, text: CGFloat, padding: CGFloat, radius: CGFloat) {
        switch controlSize {
        case .mini, .small: (32, 12, 10, 6)
        case .large, .extraLarge: (44, 14, 18, 8)
        default: (40, 13, 14, 8)
        }
    }

    /// Hovered or pressed, while it can be.
    private var isHighlighted: Bool { isEnabled && (isHovered || configuration.isPressed) }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: metrics.radius)
        configuration.label
            .font(.system(size: metrics.text, weight: kind == .primary ? .semibold : .medium))
            .lineLimit(1)
            .padding(.horizontal, metrics.padding)
            .frame(minHeight: height ?? metrics.height)
            .foregroundStyle(Color(foreground))
            .background(fill.map { Color($0) } ?? .clear, in: shape)
            .overlay(shape.strokeBorder(Color(border)))
            .contentShape(shape)
            .opacity(isEnabled ? 1 : 0.45)
            .onHover { isHovered = $0 }
    }

    private var foreground: ColorToken {
        switch kind {
        case .primary: .accentOnFill
        case .secondary: .textPrimary
        case .danger: .signalDangerText
        }
    }

    private var fill: ColorToken? {
        switch kind {
        case .primary: isHighlighted ? .accentFillHover : .accentFill
        case .secondary, .danger: isHighlighted ? .surfaceHover : nil
        }
    }

    private var border: ColorToken {
        switch kind {
        case .primary: isHighlighted ? .accentFillHover : .accentFill
        case .secondary: .lineStronger
        case .danger: .boxErrorButtonBorder
        }
    }
}

/// A square button holding an icon: the prototype's `.iconbtn`, filled and outlined, or its
/// dialog `.close`, which shows only on hover.
public struct IconButtonStyle: ButtonStyle {
    let isFilled: Bool

    public func makeBody(configuration: Configuration) -> some View {
        IconButton(isFilled: isFilled, configuration: configuration)
    }
}

extension ButtonStyle where Self == IconButtonStyle {
    public static var icon: Self { IconButtonStyle(isFilled: true) }
    public static var close: Self { IconButtonStyle(isFilled: false) }
}

private struct IconButton: View {
    let isFilled: Bool
    let configuration: ButtonStyleConfiguration
    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovered = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 8)
        let isHighlighted = isEnabled && (isHovered || configuration.isPressed)
        configuration.label
            .labelStyle(.iconOnly)
            .frame(width: 36, height: 36)
            .foregroundStyle(Color(isFilled ? .textSoft : isHighlighted ? .textPrimary : .textMuted))
            .background(
                isFilled ? Color(.surfacePanelAlt) : isHighlighted ? Color(.surfaceRaised) : .clear,
                in: shape
            )
            .overlay(shape.strokeBorder(isFilled ? Color(.lineStrong) : .clear))
            .contentShape(shape)
            .opacity(isEnabled ? 1 : 0.45)
            .onHover { isHovered = $0 }
    }
}

/// A link that runs an action: the prototype's `a`, amber text, lighter on hover.
public struct AccentLinkButtonStyle: ButtonStyle {
    public func makeBody(configuration: Configuration) -> some View {
        AccentLink(configuration: configuration)
    }
}

extension ButtonStyle where Self == AccentLinkButtonStyle {
    public static var accentLink: Self { AccentLinkButtonStyle() }
}

private struct AccentLink: View {
    let configuration: ButtonStyleConfiguration
    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovered = false

    var body: some View {
        let isHighlighted = isEnabled && (isHovered || configuration.isPressed)
        configuration.label
            .foregroundStyle(Color(isHighlighted ? .accentTextHover : .accentText))
            .contentShape(Rectangle())
            .opacity(isEnabled ? 1 : 0.45)
            .onHover { isHovered = $0 }
    }
}

/// A row of the sidebar (the prototype's `.sess`): 13pt `text.soft` on a 6pt-corner row,
/// `surface.hover` under the pointer, and `surface.selected` with `text.selected` once
/// selected. The label sets its own padding and height.
public struct SidebarRowButtonStyle: ButtonStyle {
    let isSelected: Bool

    public func makeBody(configuration: Configuration) -> some View {
        SidebarRow(isSelected: isSelected, configuration: configuration)
    }
}

extension ButtonStyle where Self == SidebarRowButtonStyle {
    public static func sidebarRow(isSelected: Bool = false) -> Self { SidebarRowButtonStyle(isSelected: isSelected) }
}

private struct SidebarRow: View {
    let isSelected: Bool
    let configuration: ButtonStyleConfiguration
    @State private var isHovered = false

    var body: some View {
        let isHighlighted = isHovered || configuration.isPressed
        configuration.label
            .font(.system(size: 13))
            .frame(maxWidth: .infinity, alignment: .leading)
            .foregroundStyle(Color(isSelected ? .textSelected : isHighlighted ? .textPrimary : .textSoft))
            .sidebarRowBackground(isSelected: isSelected, isHighlighted: isHighlighted)
            .onHover { isHovered = $0 }
    }
}

extension View {
    /// A sidebar row's background: the selected one, the hovered one while `isHighlighted`, or
    /// none. Its rounded shape also takes the clicks. `.sidebarRow` buttons have it; a row
    /// that needs its own hover state, such as one that shows more on hover, uses it directly.
    public func sidebarRowBackground(isSelected: Bool, isHighlighted: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: 6)
        return background(
            isSelected ? Color(.surfaceSelected) : isHighlighted ? Color(.surfaceHover) : .clear, in: shape
        )
        .contentShape(shape)
    }
}

/// The prototype's `.input`: 42pt tall, on the window background, outlined, amber while it
/// has focus.
public struct FieldTextFieldStyle: TextFieldStyle {
    public func _body(configuration: TextField<Self._Label>) -> some View {
        configuration.textFieldStyle(.plain).modifier(FocusableField())
    }
}

extension TextFieldStyle where Self == FieldTextFieldStyle {
    public static var field: Self { FieldTextFieldStyle() }
}

/// A text field or editor in the field look, tracking its focus.
private struct FocusableField: ViewModifier {
    @FocusState private var isFocused: Bool

    /// Nonisolated, as `TextFieldStyle._body` is.
    nonisolated init() {}

    func body(content: Content) -> some View {
        content
            .focused($isFocused)
            .fieldBox(isFocused: isFocused)
    }
}

extension View {
    /// The box of the prototype's `.input` around a control.
    fileprivate func fieldBox(isFocused: Bool = false) -> some View {
        let shape = RoundedRectangle(cornerRadius: 8)
        return padding(.horizontal, 12)
            .frame(minHeight: 42)
            .background(Color(.surfaceApp), in: shape)
            .overlay(shape.strokeBorder(Color(isFocused ? .accentFill : .lineStrong)))
    }

    /// A menu `Picker` as the prototype's `select.input`: the field box, full width, with
    /// the menu's chevrons at its end.
    public func fieldPicker() -> some View {
        pickerStyle(.menu)
            .labelsHidden()
            // A plain menu picker drops its bezel and keeps only its title, which it draws
            // in the tint, as a link.
            .buttonStyle(.plain)
            .tint(Color(.textPrimary))
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.trailing, 18)
            .overlay(alignment: .trailing) {
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(Color(.textMuted))
                    .allowsHitTesting(false)
            }
            .fieldBox()
    }

    /// A multi-line `TextEditor` in the field look, as the prototype's `textarea.input`:
    /// 10pt above and below the text, `minHeight` tall at least (80pt unless set).
    public func fieldEditor(minHeight: CGFloat = 80) -> some View {
        scrollContentBackground(.hidden)
            .padding(.vertical, 10)
            .frame(minHeight: minHeight)
            .modifier(FocusableField())
    }

    /// The prototype's callout boxes, `.warn`, the error box and the success box: their
    /// text, fill and border, with 10pt corners.
    public func box(_ kind: BoxKind) -> some View {
        let shape = RoundedRectangle(cornerRadius: 10)
        let tokens: (text: ColorToken, fill: ColorToken, border: ColorToken) =
            switch kind {
            case .warning: (.boxWarningText, .boxWarningBackground, .boxWarningBorder)
            case .error: (.boxErrorText, .boxErrorBackground, .boxErrorBorder)
            case .success: (.boxSuccessText, .boxSuccessBackground, .boxSuccessBorder)
            }
        return foregroundStyle(Color(tokens.text))
            .background(Color(tokens.fill), in: shape)
            .overlay(shape.strokeBorder(Color(tokens.border)))
    }

    /// The prototype's `.check`: a dialog's row on the window background with a
    /// `line.strong` edge, or on `box.error.row` with a red edge once it failed.
    public func checkRow(isFailed: Bool = false) -> some View {
        let shape = RoundedRectangle(cornerRadius: 10)
        return background(Color(isFailed ? .boxErrorRow : .surfaceApp), in: shape)
            .overlay(shape.strokeBorder(Color(isFailed ? .boxErrorBorder : .lineStrong)))
    }

    /// A `line.default` hairline along the bottom edge: the prototype's headers, tab bars
    /// and info bars.
    public func bottomBorder() -> some View {
        edgeBorder(.bottom)
    }

    /// A 1pt `token` hairline along one edge: the sidebar's right edge and its footer's top.
    public func edgeBorder(_ edge: Edge, _ token: ColorToken = .lineDefault) -> some View {
        let isVertical = edge == .leading || edge == .trailing
        let alignment: Alignment =
            switch edge {
            case .top: .top
            case .bottom: .bottom
            case .leading: .leading
            case .trailing: .trailing
            }
        return overlay(alignment: alignment) {
            Rectangle().fill(Color(token))
                .frame(width: isVertical ? 1 : nil, height: isVertical ? nil : 1)
        }
    }

    /// The prototype's `.badge`: 11pt text in a capsule, outlined, in `text.soft` unless
    /// the content sets its own colour.
    public func badge(fill: ColorToken = .surfaceRaised, border: ColorToken = .lineStrong) -> some View {
        font(.system(size: 11))
            .lineLimit(1)
            .padding(.vertical, 3)
            .padding(.horizontal, 8)
            .foregroundStyle(Color(.textSoft))
            .background(Color(fill), in: .capsule)
            .overlay(Capsule().strokeBorder(Color(border)))
            .fixedSize()
    }

    /// The prototype's `.card`: a panel with a hairline border and 12pt corners.
    public func card() -> some View {
        let shape = RoundedRectangle(cornerRadius: 12)
        return background(Color(.surfacePanel), in: shape)
            .overlay(shape.strokeBorder(Color(.lineDefault)))
    }

    /// The prototype's `.term`: a card on `surface.terminal`, clipped to its 12pt corners.
    public func terminalCard() -> some View {
        let shape = RoundedRectangle(cornerRadius: 12)
        return background(Color(.surfaceTerminal))
            .clipShape(shape)
            .overlay(shape.strokeBorder(Color(.lineDefault)))
    }

    /// The prototype's `.infobar`: a full-width strip of 12.5pt muted text under a session's
    /// tab bar, with a hairline under it.
    public func infoBar() -> some View {
        font(.system(size: 12.5))
            .foregroundStyle(Color(.textMuted))
            .lineSpacing(3)
            .padding(.vertical, 10)
            .padding(.horizontal, 24)
            .frame(maxWidth: .infinity, alignment: .leading)
            .bottomBorder()
    }
}

/// A 1pt hairline across a card: under its header (`line.default`) or between its rows
/// (`line.row`).
public struct Hairline: View {
    let token: ColorToken

    public init(_ token: ColorToken = .lineDefault) {
        self.token = token
    }

    public var body: some View {
        Rectangle().fill(Color(token)).frame(height: 1)
    }
}

/// The prototype's `.later`: a small uppercase tag in a dashed outline, marking what comes
/// after the macOS MVP.
public struct LaterTag: View {
    public init() {}

    public var body: some View {
        Text("Later")
            .textCase(.uppercase)
            .font(.system(size: 10.5, weight: .semibold))
            .tracking(0.5)
            .foregroundStyle(Color(.textMuted))
            .padding(.vertical, 2)
            .padding(.horizontal, 6)
            .overlay(
                RoundedRectangle(cornerRadius: 5)
                    .strokeBorder(Color(.lineDashed), style: StrokeStyle(lineWidth: 1, dash: [3, 2]))
            )
            .fixedSize()
            .help("After the macOS MVP")
    }
}

/// Which callout box.
public enum BoxKind: Sendable {
    case warning
    case error
    case success
}

#Preview("Controls") {
    VStack(alignment: .leading, spacing: 16) {
        HStack {
            Button("Primary") {}.buttonStyle(.primary)
            Button("Secondary") {}.buttonStyle(.secondary)
            Button("Danger") {}.buttonStyle(.danger)
            Button("Disabled") {}.buttonStyle(.primary).disabled(true)
        }
        HStack {
            Button("Small") {}.buttonStyle(.secondary).controlSize(.small)
            Button("Large") {}.buttonStyle(.primary).controlSize(.large)
            Button { } label: { Label("Add", systemImage: "plus") }.buttonStyle(.icon)
            Button { } label: { Image(systemName: "xmark") }.buttonStyle(.close)
            Button("36pt") {}.buttonStyle(.primary.height(36))
            Button("+ A link") {}.buttonStyle(.accentLink)
        }
        VStack(spacing: 2) {
            Button {} label: { Text("A sidebar row").padding(.horizontal, 14).frame(minHeight: 34) }
                .buttonStyle(.sidebarRow())
            Button {} label: { Text("Selected").padding(.horizontal, 14).frame(minHeight: 34) }
                .buttonStyle(.sidebarRow(isSelected: true))
        }
        .frame(width: 240)
        TextField("feat-checkout-v2", text: .constant("")).textFieldStyle(.field)
        Picker("Project", selection: .constant("shop")) {
            Text("shop").tag("shop")
        }
        .fieldPicker()
        Text("A warning box").padding(12).box(.warning)
        Text("An error box").padding(12).box(.error)
        Text("A success box").padding(12).box(.success)
        Text("A card").padding(16).frame(maxWidth: .infinity, alignment: .leading).card()
        Text("A terminal card").padding(16).frame(maxWidth: .infinity, alignment: .leading).terminalCard()
        Text("An info bar").infoBar()
        LaterTag()
        Hairline()
    }
    .padding(24)
    .frame(width: 520)
    .background(Color(.surfaceApp))
}

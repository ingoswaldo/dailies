import AppKit
import SwiftUI

/// A colour of the palette. `design/color.tokens.json` is the source of truth (ADR-0011):
/// this mirrors it by hand, with its token names and aliases, and `ThemeTests` fails when the
/// two differ. Change a colour there first.
public enum ColorToken: String, CaseIterable, Sendable {
    /// Window background; also text fields, choices, pills and check rows.
    case surfaceApp = "surface.app"
    /// Sidebar; also the diff header and the empty side of a split diff.
    case surfaceSidebar = "surface.sidebar"
    /// Cards, dialogs, the URL chip and segmented controls.
    case surfacePanel = "surface.panel"
    /// Icon buttons.
    case surfacePanelAlt = "surface.panel-alt"
    /// Agent terminal and process logs.
    case surfaceTerminal = "surface.terminal"
    /// The main checkout's row, pinned above a project's session rows.
    case surfaceRowPinned = "surface.row-pinned"
    /// Hovered sidebar rows and secondary buttons.
    case surfaceHover = "surface.hover"
    /// Badges, chips, the dialog close button on hover, the selected process row.
    case surfaceRaised = "surface.raised"
    /// The selected sidebar row.
    case surfaceSelected = "surface.selected"
    /// The selected button of a segmented control.
    case surfaceSegmentSelected = "surface.segment-selected"
    /// The selected file in the Changes list.
    case surfaceSelectedAccent = "surface.selected-accent"
    /// Count capsules in tabs.
    case surfaceCount = "surface.count"
    /// Behind a modal dialog.
    case surfaceBackdrop = "surface.backdrop"
    /// Cards, headers, tab bars, sidebar edge.
    case lineDefault = "line.default"
    /// Text fields, dialogs, icon buttons, choices, badges.
    case lineStrong = "line.strong"
    /// Secondary buttons.
    case lineStronger = "line.stronger"
    /// The URL chip and segmented controls.
    case lineControl = "line.control"
    /// Between table and list rows.
    case lineRow = "line.row"
    /// Inside the terminal and diff panes.
    case lineTerminal = "line.terminal"
    /// Dashed outlines: 'later' tags and empty slots.
    case lineDashed = "line.dashed"
    /// Body text and headings.
    case textPrimary = "text.primary"
    /// Sidebar rows, badges, terminal text.
    case textSoft = "text.soft"
    /// Labels, breadcrumbs, inactive tabs.
    case textMuted = "text.muted"
    /// Captions, counts, tool output in the terminal.
    case textFaint = "text.faint"
    /// Text on the selected sidebar row and segment.
    case textSelected = "text.selected"
    /// Unchanged diff lines and process logs.
    case textCode = "text.code"
    /// Diff line numbers.
    case textLineNumber = "text.line-number"
    /// Mono highlights: commit hashes, env keys, file-sourced config, the user's prompt in the terminal.
    case textHighlight = "text.highlight"
    /// Primary buttons, selected pills, the active tab underline, checkboxes.
    case accentFill = "accent.fill"
    /// Primary buttons on hover.
    case accentFillHover = "accent.fill-hover"
    /// Text on an amber fill.
    case accentOnFill = "accent.on-fill"
    /// Links.
    case accentText = "accent.text"
    /// Links on hover.
    case accentTextHover = "accent.text-hover"
    /// Amber icons at 2pt stroke.
    case accentIcon = "accent.icon"
    /// The brand mark.
    case accentLogo = "accent.logo"
    /// The app icon's tile at the top of its gradient (design/logo/app-icon.svg).
    case accentLogoTileTop = "accent.logo-tile-top"
    /// The app icon's tile at the bottom of its gradient (design/logo/app-icon.svg).
    case accentLogoTileBottom = "accent.logo-tile-bottom"
    /// The brand mark on the app icon's amber tile (design/logo/app-icon.svg).
    case accentLogoInk = "accent.logo-ink"
    /// Translucent amber behind amber text: the sidebar's Home pill.
    case accentWash = "accent.wash"
    /// The selected choice in a dialog.
    case accentTint = "accent.tint"
    /// The column of a session that needs attention in Compare.
    case accentBorderSoft = "accent.border-soft"
    /// Info dots and icons.
    case signalInfo = "signal.info"
    /// Info text: the Working badge, modified files, diff hunk headers.
    case signalInfoText = "signal.info-text"
    /// Success dots, added lines and files, check marks.
    case signalSuccess = "signal.success"
    /// Danger dots, removed lines and files.
    case signalDanger = "signal.danger"
    /// Danger button text.
    case signalDangerText = "signal.danger-text"
    /// Text on a danger fill: dark on the dark mode's light red, white on the light mode's deep red.
    case signalOnFill = "signal.on-fill"
    /// Blue state dot, e.g. an agent working.
    case stateBlueDot = "state.blue.dot"
    /// Blue state label.
    case stateBlueText = "state.blue.text"
    /// Amber state dot, e.g. an agent that needs input.
    case stateAmberDot = "state.amber.dot"
    /// Amber state label.
    case stateAmberText = "state.amber.text"
    /// Green state dot, e.g. running or done.
    case stateGreenDot = "state.green.dot"
    /// Green state label.
    case stateGreenText = "state.green.text"
    /// Red state dot, e.g. failed or crashing.
    case stateRedDot = "state.red.dot"
    /// Red state label.
    case stateRedText = "state.red.text"
    /// Grey state dot, e.g. stopped.
    case stateGreyDot = "state.grey.dot"
    /// Grey state label.
    case stateGreyText = "state.grey.text"
    /// Warning box.
    case boxWarningBackground = "box.warning.background"
    /// Warning box border; also the 'file' source tag.
    case boxWarningBorder = "box.warning.border"
    /// Warning box text.
    case boxWarningText = "box.warning.text"
    /// Error box.
    case boxErrorBackground = "box.error.background"
    /// Error box and failed check row border.
    case boxErrorBorder = "box.error.border"
    /// Error box text.
    case boxErrorText = "box.error.text"
    /// A failed check row.
    case boxErrorRow = "box.error.row"
    /// Danger button border.
    case boxErrorButtonBorder = "box.error.button-border"
    /// Success box and success badge.
    case boxSuccessBackground = "box.success.background"
    /// Success box and success badge border.
    case boxSuccessBorder = "box.success.border"
    /// Success badge text.
    case boxSuccessText = "box.success.text"
    /// A button inside a success box.
    case boxSuccessButtonBorder = "box.success.button-border"
    /// A button's text inside a success box.
    case boxSuccessButtonText = "box.success.button-text"
    /// Info badge, e.g. Working.
    case boxInfoBackground = "box.info.background"
    /// Info badge border.
    case boxInfoBorder = "box.info.border"
    /// Info badge text.
    case boxInfoText = "box.info.text"
    /// An added line.
    case diffAddedBackground = "diff.added-background"
    /// An added line's text.
    case diffAddedText = "diff.added-text"
    /// A removed line.
    case diffRemovedBackground = "diff.removed-background"
    /// A removed line's text.
    case diffRemovedText = "diff.removed-text"
    /// A hunk header; its text is signal.info-text.
    case diffHunkBackground = "diff.hunk-background"
    /// A boxed message in the agent's interface.
    case terminalBoxBorder = "terminal.box-border"
    /// The agent's input box.
    case terminalInputBorder = "terminal.input-border"
    /// The agent's busy spinner.
    case terminalSpinner = "terminal.spinner"
    /// A dialog's drop shadow (0 24 64).
    case shadowDialog = "shadow.dialog"
    /// The selected segment's lift (0 1 2); none in dark mode.
    case shadowSegmentSelected = "shadow.segment-selected"

    /// The dark-mode colour.
    var dark: Swatch { modes.dark }
    /// The light-mode colour.
    var light: Swatch { modes.light }

    private var modes: Modes {
        switch self {
        case .surfaceApp: Modes(0x111214, 0xF5F5F7)
        case .surfaceSidebar: Modes(0x141518, 0xEDEEF1)
        case .surfacePanel: Modes(0x18191C, 0xFFFFFF)
        case .surfacePanelAlt: Modes(0x1F2024, 0xEEEFF2)
        case .surfaceTerminal: Modes(0x0D0E10, 0xFBFBFC)
        case .surfaceRowPinned: Modes(0x16171A, 0xFAFAFB)
        case .surfaceHover: Modes(0x1D1E22, 0xE8E9EC)
        case .surfaceRaised: Modes(0x222328, 0xEEEFF2)
        case .surfaceSelected: Modes(0x25262B, 0xE1E3E8)
        case .surfaceSegmentSelected: Modes(0x2B2C32, 0xFFFFFF)
        case .surfaceSelectedAccent: Modes(0x232429, 0xFFF5E3)
        case .surfaceCount: Modes(0x26272C, 0xE3E4E8)
        case .surfaceBackdrop: Modes(0x0A0A0C, 0xD3D5DA)
        case .lineDefault: Modes(0x26272C, 0xE3E4E8)
        case .lineStrong: Modes(0x2E2F35, 0xD9DADF)
        case .lineStronger: Modes(0x34353B, 0xCBCDD3)
        case .lineControl: Modes(0x2A2B30, 0xDCDDE2)
        case .lineRow: Modes(0x212227, 0xECEDF0)
        case .lineTerminal: Modes(0x1F2024, 0xEEEFF2)
        case .lineDashed: Modes(0x5A5C64, 0xA9ACB4)
        case .textPrimary: Modes(0xECECEE, 0x1C1D21)
        case .textSoft: Modes(0xC9CBD1, 0x3B3E46)
        case .textMuted: Modes(0xA0A3AB, 0x5F636C)
        case .textFaint: Modes(0x8A8E97, 0x73777F)
        case .textSelected: Modes(dark: Swatch(0xFFFFFF), light: ColorToken.textPrimary.light)
        case .textCode: Modes(0xB5B8BF, 0x3B3E46)
        case .textLineNumber: Modes(0x6B6F78, 0x9A9EA6)
        case .textHighlight: Modes(0xF2C77E, 0x9A5F00)
        case .accentFill: Modes(0xF2A93B, 0xF2A93B)
        case .accentFillHover: Modes(0xFFB955, 0xE89A25)
        case .accentOnFill: Modes(0x1A1204, 0x1A1204)
        case .accentText: Modes(0xF2A93B, 0x9A5F00)
        case .accentTextHover: Modes(0xFFC56B, 0x7A4A00)
        case .accentIcon: Modes(0xF2A93B, 0xC27C0E)
        case .accentLogo: Modes(0xF2A93B, 0xD18A16)
        case .accentLogoTileTop: Modes(0xF6B34D, 0xF6B34D)
        case .accentLogoTileBottom: Modes(0xE89A22, 0xE89A22)
        case .accentLogoInk: Modes(0x1A1204, 0x1A1204)
        case .accentWash: Modes(dark: Swatch(0xF2A93B, alpha: 0.16), light: Swatch(0xF2A93B, alpha: 0.16))
        case .accentTint: Modes(0x261D0E, 0xFFF5E3)
        case .accentBorderSoft: Modes(0x3A2C12, 0xEBCB8B)
        case .signalInfo: Modes(0x6AA5FF, 0x2F6FDB)
        case .signalInfoText: Modes(0x8DBBFF, 0x1F5FC4)
        case .signalSuccess: Modes(0x46D39A, 0x178A5C)
        case .signalDanger: Modes(0xFF8A8A, 0xC93338)
        case .signalDangerText: Modes(0xFF9A9A, 0xC4363B)
        case .signalOnFill: Modes(0x1A1204, 0xFFFFFF)
        case .stateBlueDot: ColorToken.signalInfo.modes
        case .stateBlueText: ColorToken.signalInfoText.modes
        case .stateAmberDot: Modes(0xF2A93B, 0xE39A22)
        case .stateAmberText: Modes(0xF2A93B, 0x9A5F00)
        case .stateGreenDot: ColorToken.signalSuccess.modes
        case .stateGreenText: ColorToken.signalSuccess.modes
        case .stateRedDot: ColorToken.signalDanger.modes
        case .stateRedText: ColorToken.signalDanger.modes
        case .stateGreyDot: Modes(0x6B6F78, 0x9A9EA6)
        case .stateGreyText: Modes(0x9DA1AA, 0x6F737C)
        case .boxWarningBackground: Modes(0x261D0E, 0xFFF5E3)
        case .boxWarningBorder: Modes(0x5A4419, 0xEDCF94)
        case .boxWarningText: Modes(0xF2D9A6, 0x6B4A0F)
        case .boxErrorBackground: Modes(0x221214, 0xFDEDED)
        case .boxErrorBorder: Modes(0x5A2A2C, 0xEFB9BB)
        case .boxErrorText: Modes(0xF5C6C6, 0x8E2A2E)
        case .boxErrorRow: Modes(0x1E1314, 0xFDF2F2)
        case .boxErrorButtonBorder: Modes(0x4A2A2C, 0xEDC4C5)
        case .boxSuccessBackground: Modes(0x13281E, 0xE7F6EE)
        case .boxSuccessBorder: Modes(0x22513A, 0xA9DCC2)
        case .boxSuccessText: Modes(0x7BE3B5, 0x157A50)
        case .boxSuccessButtonBorder: Modes(0x2F6A4D, 0x8FCDB0)
        case .boxSuccessButtonText: Modes(0xB9E8D2, 0x146B46)
        case .boxInfoBackground: Modes(0x15233A, 0xE6EFFF)
        case .boxInfoBorder: Modes(0x27406A, 0xB9D0F5)
        case .boxInfoText: ColorToken.signalInfoText.modes
        case .diffAddedBackground: Modes(0x12291C, 0xE6F6EC)
        case .diffAddedText: Modes(0xCDEFD9, 0x1E5A3A)
        case .diffRemovedBackground: Modes(0x2E1517, 0xFCEAEA)
        case .diffRemovedText: ColorToken.boxErrorText.modes
        case .diffHunkBackground: Modes(0x111A28, 0xEEF4FF)
        case .terminalBoxBorder: Modes(0x4A3A22, 0xEBD3A8)
        case .terminalInputBorder: Modes(0x3A3B42, 0xCBCDD3)
        case .terminalSpinner: Modes(0xE39A5B, 0xB85A16)
        case .shadowDialog: Modes(dark: Swatch(0x000000, alpha: 0.5), light: Swatch(0x000000, alpha: 0.18))
        case .shadowSegmentSelected: Modes(dark: Swatch(0x000000, alpha: 0.0), light: Swatch(0x000000, alpha: 0.12))

        }
    }

    /// The colour of the current appearance: it switches between light and dark by itself.
    public var nsColor: NSColor { Self.nsColors[self]! }

    /// Made once, as views ask for them on every update.
    private static let nsColors = Dictionary(uniqueKeysWithValues: allCases.map { token in
        (token, NSColor(name: NSColor.Name(token.rawValue)) { appearance in
            let isDark = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            return (isDark ? token.dark : token.light).nsColor
        })
    })
}

extension Color {
    /// A palette colour, switching with the appearance.
    public init(_ token: ColorToken) {
        self.init(nsColor: token.nsColor)
    }
}

/// One mode's colour: `0xRRGGBB` in sRGB, and its opacity.
struct Swatch: Equatable, CustomStringConvertible {
    let rgb: UInt32
    let alpha: Double

    init(_ rgb: UInt32, alpha: Double = 1) {
        self.rgb = rgb
        self.alpha = alpha
    }

    /// `#RRGGBB`, with `@<alpha>` when it isn't opaque.
    var description: String {
        let hex = "#" + String(format: "%06X", rgb)
        return alpha == 1 ? hex : "\(hex)@\(alpha)"
    }

    var nsColor: NSColor {
        NSColor(
            srgbRed: CGFloat(rgb >> 16 & 0xFF) / 255, green: CGFloat(rgb >> 8 & 0xFF) / 255,
            blue: CGFloat(rgb & 0xFF) / 255, alpha: alpha)
    }
}

/// A token's dark and light colours.
private struct Modes {
    let dark: Swatch
    let light: Swatch

    init(_ dark: UInt32, _ light: UInt32) {
        self.init(dark: Swatch(dark), light: Swatch(light))
    }

    init(dark: Swatch, light: Swatch) {
        self.dark = dark
        self.light = light
    }
}

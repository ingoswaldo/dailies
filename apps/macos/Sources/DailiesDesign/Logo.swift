import AppKit
import SwiftUI

/// Dailies' logo, the Branch D: a capital D drawn as a git graph, whose straight side is the
/// base branch, whose bowl is a session branch leaving it and merging back, and whose large
/// dot is the merge, Keep. Its masters are in `design/logo/`; `scripts/make-logo` makes the
/// files this reads from them.
@MainActor
public enum Logo {
    /// The app icon: the mark in dark ink on an amber tile, at every size macOS asks for.
    /// The app sets it at startup, for the Dock when it runs unbundled (`swift run`).
    public static let appIcon = resource(named: "AppIcon", extension: "icns")

    /// The mark alone, as a template: its colour is the view's, and its ringed dots are holes
    /// that show what is behind it.
    static let mark: NSImage = {
        let mark = resource(named: "mark", extension: "svg")
        mark.isTemplate = true
        return mark
    }()

    /// The mark for the menu bar: a template at menu-bar size, so macOS colours it for the
    /// bar's appearance like any other menu-bar item.
    public static let menuBarIcon: NSImage = {
        let icon = mark.copy() as! NSImage
        icon.size = NSSize(width: 18, height: 18)
        icon.isTemplate = true
        return icon
    }()

    /// The bundle with DailiesDesign's resources. In Dailies.app, scripts/release puts it in
    /// `Contents/Resources`, where codesign allows it; `Bundle.module` looks only in the
    /// bundle's root and the build folder, and stops the app when neither has it.
    private static let resources: Bundle = {
        if let url = Bundle.main.resourceURL?.appendingPathComponent("Dailies_DailiesDesign.bundle"),
           let bundle = Bundle(url: url) {
            return bundle
        }
        return Bundle.module
    }()

    private static func resource(named name: String, extension type: String) -> NSImage {
        guard let url = resources.url(forResource: name, withExtension: type),
              let image = NSImage(contentsOf: url)
        else { fatalError("DailiesDesign has no \(name).\(type): run scripts/make-logo") }
        return image
    }
}

/// The Branch D mark in `accent.logo`, filling the square it is given. Decorative: whatever
/// shows it names it.
public struct LogoMark: View {
    public init() {}

    public var body: some View {
        Image(nsImage: Logo.mark)
            .renderingMode(.template)
            .resizable()
            .interpolation(.high)
            .aspectRatio(1, contentMode: .fit)
            .foregroundStyle(Color(.accentLogo))
            .accessibilityHidden(true)
    }
}

#Preview("Logo") {
    HStack(spacing: 24) {
        LogoMark().frame(width: 22, height: 22)
        LogoMark().frame(width: 64, height: 64)
        Image(nsImage: Logo.appIcon).resizable().frame(width: 128, height: 128)
    }
    .padding(24)
    .background(Color(.surfaceSidebar))
}

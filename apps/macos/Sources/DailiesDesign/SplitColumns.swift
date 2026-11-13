import SwiftUI

/// A main column and a side column beside it, the side one wrapping under the main one when
/// the two don't fit: the prototype's agent and summary columns (`flex-wrap: wrap`). Its first
/// view is the main column, its second the side column.
///
/// Side by side, the main column takes the whole height and the width the side column
/// leaves; the side column sits at the top at its own height. Stacked, the side column takes
/// its own height at the full width and the main column the height left above it, at least
/// `mainMinHeight`. Either way it is as tall as offered, or as tall as its columns need when
/// that is taller: put it in a vertical `ScrollView` to reach all of it then.
public struct SplitColumns: Layout {
    let spacing: CGFloat
    let mainMinWidth: CGFloat
    let sideWidth: CGFloat
    let sideMinWidth: CGFloat
    let mainMinHeight: CGFloat

    public init(
        spacing: CGFloat, mainMinWidth: CGFloat, sideWidth: CGFloat, sideMinWidth: CGFloat, mainMinHeight: CGFloat
    ) {
        self.spacing = spacing
        self.mainMinWidth = mainMinWidth
        self.sideWidth = sideWidth
        self.sideMinWidth = sideMinWidth
        self.mainMinHeight = mainMinHeight
    }

    /// The side column's width beside the main column in `width`: its own width, narrowed
    /// down to its minimum to keep the main column at its minimum, or `nil` when it would
    /// have to be narrower than that and goes under the main column instead.
    func fittedSideWidth(in width: CGFloat) -> CGFloat? {
        let left = width - spacing - mainMinWidth
        return left >= sideMinWidth ? min(sideWidth, left) : nil
    }

    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? mainMinWidth + spacing + sideWidth
        let offered = proposal.height ?? 0
        guard subviews.count > 1 else { return CGSize(width: width, height: max(offered, mainMinHeight)) }
        let side = subviews[1]
        let needed =
            if let fitted = fittedSideWidth(in: width) {
                max(mainMinHeight, side.sizeThatFits(ProposedViewSize(width: fitted, height: nil)).height)
            } else {
                mainMinHeight + spacing + side.sizeThatFits(ProposedViewSize(width: width, height: nil)).height
            }
        return CGSize(width: width, height: max(offered, needed))
    }

    public func placeSubviews(
        in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
    ) {
        guard let main = subviews.first else { return }
        guard subviews.count > 1 else {
            main.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
            return
        }
        let side = subviews[1]
        if let fitted = fittedSideWidth(in: bounds.width) {
            let mainWidth = bounds.width - spacing - fitted
            main.place(at: bounds.origin, proposal: ProposedViewSize(width: mainWidth, height: bounds.height))
            side.place(
                at: CGPoint(x: bounds.minX + mainWidth + spacing, y: bounds.minY),
                proposal: ProposedViewSize(width: fitted, height: nil))
        } else {
            let sideHeight = side.sizeThatFits(ProposedViewSize(width: bounds.width, height: nil)).height
            let mainHeight = max(mainMinHeight, bounds.height - spacing - sideHeight)
            main.place(at: bounds.origin, proposal: ProposedViewSize(width: bounds.width, height: mainHeight))
            side.place(
                at: CGPoint(x: bounds.minX, y: bounds.minY + mainHeight + spacing),
                proposal: ProposedViewSize(width: bounds.width, height: nil))
        }
    }
}

#Preview("Split columns") {
    SplitColumns(spacing: 20, mainMinWidth: 480, sideWidth: 280, sideMinWidth: 260, mainMinHeight: 240) {
        Color(.surfaceTerminal).overlay(Text("Main"))
        Text("Side").padding(16).frame(maxWidth: .infinity, alignment: .leading).card()
    }
    .padding(24)
    .frame(width: 900, height: 400)
    .background(Color(.surfaceApp))
}

import Foundation
import XCTest

@testable import DailiesDesign

/// The logo's masters in `design/logo/` repeat what is kept elsewhere: their colours are
/// tokens of `color.tokens.json` (through `Theme.swift`, which `ThemeTests` holds to it), and
/// the app icon draws `mark.svg`'s mark again, scaled onto its tile. These tests catch either
/// drifting apart.
final class LogoTests: XCTestCase {
    func testTheMarkIsDrawnInTheLogoColour() throws {
        let mark = try Master(named: "mark.svg")

        XCTAssertEqual(try mark.colours(in: Master.markDrawing), [ColorToken.accentLogo.dark.description])
    }

    func testTheAppIconIsTheInkMarkOnTheAmberTile() throws {
        let icon = try Master(named: "app-icon.svg")

        XCTAssertEqual(
            try icon.strings("//*[local-name()='stop']/@stop-color"),
            [ColorToken.accentLogoTileTop.dark.description, ColorToken.accentLogoTileBottom.dark.description])
        XCTAssertEqual(try icon.colours(in: Master.iconDrawing), [ColorToken.accentLogoInk.dark.description])
    }

    func testTheAppIconDrawsTheMarksShapes() throws {
        let mark = try Master(named: "mark.svg")
        let icon = try Master(named: "app-icon.svg")

        XCTAssertEqual(try icon.shapes(in: Master.iconDrawing), try mark.shapes(in: Master.markDrawing))
    }

    func testTheAppIconCutsTheMarksHolesWhereItDrawsTheMark() throws {
        let mark = try Master(named: "mark.svg")
        let icon = try Master(named: "app-icon.svg")
        // "translate(232 232) scale(8.75)": the mark's place on the tile.
        let placement = try icon.strings("\(Master.iconDrawing)/@transform").first ?? ""
        let numbers = placement.split(whereSeparator: { !"0123456789.".contains($0) }).compactMap { Double($0) }
        XCTAssertEqual(numbers.count, 3, placement)
        let (dx, dy, scale) = (numbers[0], numbers[1], numbers[2])

        let placed = try mark.holes().map { Hole(x: dx + $0.x * scale, y: dy + $0.y * scale, r: $0.r * scale) }
        XCTAssertEqual(try icon.holes(), placed)
    }
}

/// A hole the mask cuts in the mark: a circle, to a thousandth of a unit.
private struct Hole: Equatable {
    let x: Double, y: Double, r: Double

    init(x: Double, y: Double, r: Double) {
        func rounded(_ value: Double) -> Double { (value * 1000).rounded() / 1000 }
        (self.x, self.y, self.r) = (rounded(x), rounded(y), rounded(r))
    }
}

/// A master of `design/logo/`.
private struct Master {
    /// The mark's shapes in `mark.svg`: the group its mask cuts.
    static let markDrawing = "//*[local-name()='g'][@mask]"
    /// The mark's shapes in `app-icon.svg`: the group that places them on the tile.
    static let iconDrawing = "//*[local-name()='g'][@transform]"

    let document: XMLDocument

    init(named name: String) throws {
        // Tests/DailiesDesignTests/LogoTests.swift, in apps/macos, in the repository.
        var root = URL(fileURLWithPath: #filePath)
        for _ in 0..<5 { root.deleteLastPathComponent() }
        document = try XMLDocument(contentsOf: root.appendingPathComponent("design/logo/\(name)"))
    }

    func strings(_ xpath: String) throws -> [String] {
        try document.nodes(forXPath: xpath).compactMap(\.stringValue)
    }

    /// The colours the group draws in, each once.
    func colours(in group: String) throws -> Set<String> {
        let painted = try strings("\(group)/descendant-or-self::*/@fill | \(group)/descendant-or-self::*/@stroke")
        return Set(painted.filter { $0 != "none" })
    }

    /// Each element inside the group, in order, with its attributes but not its colours:
    /// the paths, the circles and the stroke they share.
    func shapes(in group: String) throws -> [String] {
        try document.nodes(forXPath: "\(group)//*").map { node in
            let element = node as! XMLElement
            let attributes = (element.attributes ?? []).compactMap { attribute -> String? in
                guard let name = attribute.name, let value = attribute.stringValue,
                      !value.hasPrefix("#")
                else { return nil }
                return "\(name)=\(value)"
            }
            return ([element.name ?? ""] + attributes.sorted()).joined(separator: " ")
        }
    }

    /// The circles the mask cuts out.
    func holes() throws -> [Hole] {
        try document.nodes(forXPath: "//*[local-name()='mask']/*[local-name()='circle']").map { node in
            let element = node as! XMLElement
            func number(_ name: String) -> Double { Double(element.attribute(forName: name)?.stringValue ?? "") ?? .nan }
            return Hole(x: number("cx"), y: number("cy"), r: number("r"))
        }
    }
}

import XCTest

@testable import DailiesDesign

/// The Agent tab's columns (prototype screen 02): an agent column at least 480pt wide and a
/// 280pt summary column that may narrow to 260pt, 20pt apart, wrapping below that.
final class SplitColumnsTests: XCTestCase {
    private let columns = SplitColumns(spacing: 20, mainMinWidth: 480, sideWidth: 280, sideMinWidth: 260, mainMinHeight: 240)

    func testAWideWindowGivesTheSideColumnItsWidth() {
        XCTAssertEqual(columns.fittedSideWidth(in: 1200), 280)
        XCTAssertEqual(columns.fittedSideWidth(in: 780), 280)
    }

    func testTheSideColumnNarrowsToKeepTheMainColumnAtItsMinimum() {
        XCTAssertEqual(columns.fittedSideWidth(in: 770), 270)
        XCTAssertEqual(columns.fittedSideWidth(in: 760), 260)
    }

    func testTheColumnsStackOnceTheSideColumnWouldBeNarrowerThanItsMinimum() {
        XCTAssertNil(columns.fittedSideWidth(in: 759))
        XCTAssertNil(columns.fittedSideWidth(in: 400))
    }
}

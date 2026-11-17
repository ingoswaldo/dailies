import DailiesBindings
import XCTest

@testable import DailiesModel

/// The Keep dialog's clean-up checkboxes follow the ticking rules the core gives each item.
final class KeepSelectionTests: XCTestCase {
    private let items = [
        item("processes", required: true),
        item("database"),
        item("worktree", requires: ["database"]),
        item("branch", requires: ["worktree"]),
    ]

    func testEveryItemStartsTickedAndNothingIsLeft() {
        let selection = KeepSelection(items: items)

        XCTAssertEqual(selection.ticked, ["processes", "database", "worktree", "branch"])
        XCTAssertEqual(selection.leave, [])
    }

    func testUntickingAnItemUnticksWhatNeedsItAndTickingItTicksWhatItNeeds() {
        var selection = KeepSelection(items: items)

        selection.toggle("database")
        XCTAssertEqual(selection.leave, ["database", "worktree", "branch"])

        selection.toggle("branch")
        XCTAssertEqual(selection.leave, [])
    }

    func testTheProcessesStayTicked() {
        var selection = KeepSelection(items: items)

        selection.toggle("processes")

        XCTAssertTrue(selection.isTicked("processes"))
        XCTAssertEqual(selection.leave, [])
    }
}

private func item(_ kind: String, required: Bool = false, requires: [String] = []) -> CleanupItemView {
    CleanupItemView(kind: kind, name: kind, isTicked: true, isRequired: required, requires: requires)
}

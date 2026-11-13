import DailiesBindings
import DailiesModel
import XCTest

/// What a session's screen reads from the overview, beside its `SessionView`.
final class SnapshotTests: XCTestCase {
    func testRowIsTheSessionsRowInItsProject() {
        let snapshot = Snapshot(
            overview: OverviewView(
                projects: [
                    project("shop", rows: [row("shop/checkout", "Working")]),
                    project("billing", rows: [row("billing/checkout", "Done")]),
                ],
                needingInput: []),
            sessions: [])

        XCTAssertEqual(snapshot.row("billing/checkout")?.state.label, "Done")
        XCTAssertNil(snapshot.row("billing/missing"))
    }

    func testProjectIsTheOneOfThatName() {
        let snapshot = Snapshot(
            overview: OverviewView(
                projects: [project("shop", url: "https://shop.test"), project("billing", url: "https://billing.test")],
                needingInput: []),
            sessions: [])

        XCTAssertEqual(snapshot.project("billing")?.mainCheckout.url, "https://billing.test")
        XCTAssertNil(snapshot.project("missing"))
    }
}

private func project(_ name: String, url: String? = nil, rows: [SessionRowView] = []) -> ProjectOverviewView {
    ProjectOverviewView(
        name: name, preset: nil, database: nil, processSource: nil,
        mainCheckout: MainCheckoutView(path: "/code/\(name)", branch: "main", problem: nil, url: url, label: "main"),
        sessions: rows)
}

private func row(_ session: String, _ state: String) -> SessionRowView {
    SessionRowView(
        session: session, name: session, mode: "worktree", agent: "Claude Code", detail: "Claude Code", url: nil,
        state: RowStateView(label: state, colour: .grey, guess: false))
}

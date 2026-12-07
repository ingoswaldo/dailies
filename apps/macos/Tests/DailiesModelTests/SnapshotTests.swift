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

    func testArrowKeysMoveFromHomeThroughEachProjectsSessionsAndStopAtTheEnds() {
        let snapshot = Snapshot(
            overview: OverviewView(
                projects: [
                    project("shop", rows: [row("shop/checkout", "Working"), row("shop/cart", "Done")]),
                    project("docs"),
                    project("billing", rows: [row("billing/tax", "Done")]),
                ],
                needingInput: []),
            sessions: [])

        XCTAssertEqual(snapshot.selection(from: .home, by: 1), .session("shop/checkout"))
        XCTAssertEqual(snapshot.selection(from: .session("shop/cart"), by: 1), .session("billing/tax"))
        XCTAssertEqual(snapshot.selection(from: .session("billing/tax"), by: -1), .session("shop/cart"))
        XCTAssertEqual(snapshot.selection(from: .session("shop/checkout"), by: -1), .home)
        XCTAssertEqual(snapshot.selection(from: .home, by: -1), .home)
        XCTAssertEqual(snapshot.selection(from: .session("billing/tax"), by: 1), .session("billing/tax"))
    }

    func testArrowKeysFromAGoneSessionStartAtHome() {
        let snapshot = Snapshot(
            overview: OverviewView(projects: [project("shop", rows: [row("shop/checkout", "Working")])], needingInput: []),
            sessions: [])

        XCTAssertEqual(snapshot.selection(from: .session("shop/gone"), by: 1), .home)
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
        state: RowStateView(label: state, colour: .grey, guess: false), isPullRequestMerged: false)
}

import DailiesBindings
import Foundation
import XCTest

@testable import DailiesModel

/// `HostModel` against a fake core: what it shows, and where the selection goes as sessions
/// come and go.
@MainActor
final class HostModelTests: XCTestCase {
    func testRunShowsWhatTheCoreHas() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()

        try await model.run(core)

        guard case .running(let snapshot) = model.state else { return XCTFail("not running: \(model.state)") }
        XCTAssertEqual(snapshot.sessions.map(\.reference), ["shop/checkout"])
        XCTAssertFalse(model.isStarting)
    }

    func testRefreshGoesBackHomeOnceTheSelectedSessionIsGone() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)
        model.selection = .session("shop/checkout")

        core.sessions = []
        await model.refresh()

        XCTAssertEqual(model.selection, .home)
    }

    func testRefreshKeepsASessionNewerThanTheLastRead() async throws {
        // Just created: the core has recorded it, but the model's last read didn't have it.
        let core = FakeCore(sessions: [])
        let model = HostModel()
        try await model.run(core)
        model.selection = .session("shop/checkout")

        await model.refresh()

        XCTAssertEqual(model.selection, .session("shop/checkout"))
    }

    func testAnAgentThatStartedIsReported() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: []))
        var started: [String] = []
        model.onAgentStarted = { started.append($0) }

        model.handle(.agentStarted(session: "shop/checkout", pid: 42))

        XCTAssertEqual(started, ["shop/checkout"])
    }

    func testOpenNewSessionWaitsForAProject() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: []))

        model.openNewSession()

        XCTAssertNil(model.newSession)
    }
}

private func session(_ project: String, _ slug: String) -> SessionView {
    SessionView(
        project: project, slug: slug, name: slug, mode: .worktree, branch: slug, baseBranch: "main",
        worktree: nil, mainCheckout: nil, status: .running, problem: nil, url: nil, processes: [],
        owned: [], agent: nil)
}

/// A core whose overview has no projects and whose sessions the test sets. Calls a test
/// doesn't make fail it.
private final class FakeCore: DailiesCoreProtocol, @unchecked Sendable {
    var sessions: [SessionView]

    init(sessions: [SessionView]) {
        self.sessions = sessions
    }

    func overview() async throws -> OverviewView { OverviewView(projects: [], needingInput: []) }
    func sessions() async throws -> [SessionView] { sessions }
    func quitStops() async throws -> QuitView { QuitView(sessions: []) }

    func addProject(path: String, choices: ProjectChoices) async throws -> AddedProjectView { unused() }
    func attachTerminal(session: String, listener: TerminalListener) async throws -> TerminalStream { unused() }
    func createSession(project: String, branch: String, choices: SessionChoices) async throws -> SessionView {
        unused()
    }
    func createSessionWithoutWaiting(project: String, branch: String, choices: SessionChoices) async throws
        -> SessionView
    { unused() }
    func createSingleSession(project: String, agent: String, firstPrompt: String?, acknowledgeActive: Bool)
        async throws -> SessionView
    { unused() }
    func previewProject(path: String, choices: ProjectChoices) async throws -> ProjectPreviewView { unused() }
    func previewSession(project: String, mode: String?, branch: String, choices: SessionChoices) async throws
        -> SessionPreviewView
    { unused() }
    func setMainCheckoutUrl(project: String, url: String?) async throws -> ProjectView { unused() }
    func startAgent(session: String) async throws -> SessionView { unused() }
    func stopAgent(session: String) async throws -> SessionView { unused() }
    func subscribe(listener: EventListener) async throws -> Subscription { unused() }

    private func unused(_ function: String = #function) -> Never {
        fatalError("FakeCore.\(function) isn't used by these tests")
    }
}

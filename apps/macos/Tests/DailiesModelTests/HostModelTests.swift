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

    func testArrowKeysMoveTheSelectionThroughTheSidebar() async throws {
        let core = FakeCore(
            sessions: [session("shop", "checkout"), session("shop", "cart")],
            projects: [project("shop", rows: ["shop/checkout", "shop/cart"])])
        let model = HostModel()
        try await model.run(core)

        model.moveSelection(by: 1)
        XCTAssertEqual(model.selection, .session("shop/checkout"))
        model.moveSelection(by: 1)
        XCTAssertEqual(model.selection, .session("shop/cart"))
        model.moveSelection(by: -2)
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

    func testEventsAboutASessionsEnvironmentBumpItsRevision() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: []))

        model.handle(.processStopped(session: "shop/checkout", process: "queue", status: "stopped"))
        model.handle(.setupStepStarted(session: "shop/checkout", position: 0, label: "Creating", detail: ""))
        model.handle(.agentStarted(session: "shop/checkout", pid: 42))
        model.handle(.processStarted(session: "shop/cart", process: "web", pid: 7))

        XCTAssertEqual(model.environmentRevisions, ["shop/checkout": 2, "shop/cart": 1])
    }

    func testKeepOpensOnlyForAWorktreeSession() async throws {
        let model = HostModel()
        var single = session("shop", "on-main")
        single.mode = .single

        model.openKeep(single)
        XCTAssertNil(model.keeping)
        model.openKeep(session("shop", "checkout"))
        XCTAssertEqual(model.keeping?.session, "shop/checkout")
    }

    func testKeepingCallsTheCoreAndTheKeptSessionLeavesTheModel() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)
        model.selection = .session("shop/checkout")

        let outcome = try await model.keep(
            "shop/checkout",
            choices: KeepChoices(
                strategy: "merge", message: nil, commitMessage: nil, leave: ["database"], skipBeforeDelete: false))

        guard case .kept(let kept) = outcome else { return XCTFail("not kept: \(outcome)") }
        XCTAssertEqual(kept.commit, "c3f81d2")
        XCTAssertEqual(core.calls, ["keep shop/checkout merge leave [\"database\"]"])
        XCTAssertEqual(model.selection, .home)
    }

    func testEndingASingleSessionCallsTheCoreAndReadsItAgain() async throws {
        let core = FakeCore(sessions: [session("shop", "on-main")])
        let model = HostModel()
        try await model.run(core)

        try await model.endSession("shop/on-main")

        XCTAssertEqual(core.calls, ["end shop/on-main"])
        guard case .running(let snapshot) = model.state else { return XCTFail("not running") }
        XCTAssertEqual(snapshot.sessions, [])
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
        owned: [], agent: nil, isMerged: false)
}

@MainActor
final class ChangesModelTests: XCTestCase {
    func testAChangesUpdatedEventKeepsTheCountsAndAsksTheTabToReadAgain() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: [session("shop", "checkout")]))

        model.handle(.changesUpdated(session: "shop/checkout", uncommitted: 4, branch: 12))

        XCTAssertEqual(model.changeCounts["shop/checkout"], ChangeCounts(uncommitted: 4, branch: 12))
        XCTAssertEqual(model.changesRevisions["shop/checkout"], 1)
        XCTAssertNil(model.environmentRevisions["shop/checkout"])
    }

    func testAWorktreeSessionStartsOnItsBranchChangesAndKeepsTheViewChosen() async throws {
        let model = HostModel()
        let worktree = session("shop", "checkout")
        var single = session("shop", "on-main")
        single.mode = .single

        XCTAssertEqual(model.changesKind(of: worktree), .branch)
        XCTAssertEqual(model.changesKind(of: single), .uncommitted)
        model.setChangesKind(.uncommitted, of: worktree)
        XCTAssertEqual(model.changesKind(of: worktree), .uncommitted)
    }

    func testTheBadgeCountsTheFilesOfTheViewShown() async throws {
        let model = HostModel()
        let worktree = session("shop", "checkout")
        model.handle(.changesUpdated(session: "shop/checkout", uncommitted: 4, branch: 12))

        XCTAssertEqual(model.changeCount(of: worktree), 12)
        model.setChangesKind(.uncommitted, of: worktree)
        XCTAssertEqual(model.changeCount(of: worktree), 4)
    }

    func testReadingTheChangesKeepsTheirCounts() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        core.changes = changesView(files: ["a.txt"], uncommitted: 1, branch: 3)
        let model = HostModel()
        try await model.run(core)

        _ = try await model.changes(of: "shop/checkout", view: .branch)

        XCTAssertEqual(model.changeCounts["shop/checkout"], ChangeCounts(uncommitted: 1, branch: 3))
    }

    func testStagingCallsTheCoreAndReadsTheChangesAgain() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)

        try await model.stage(in: "shop/checkout", paths: ["a.txt"])
        try await model.unstage(in: "shop/checkout", paths: nil)

        XCTAssertEqual(core.calls, ["stage shop/checkout [\"a.txt\"]", "unstage shop/checkout all"])
        XCTAssertEqual(model.changesRevisions["shop/checkout"], 2)
    }

    func testTheSelectedFileStaysWhileListedAndMovesToTheFirstOnceGone() {
        XCTAssertEqual(ChangesSelection.keeping("b.txt", in: ["a.txt", "b.txt"]), "b.txt")
        XCTAssertEqual(ChangesSelection.keeping("gone.txt", in: ["a.txt", "b.txt"]), "a.txt")
        XCTAssertEqual(ChangesSelection.keeping(nil, in: ["a.txt"]), "a.txt")
        XCTAssertNil(ChangesSelection.keeping("a.txt", in: []))
    }
}

/// A view of changes listing `files`.
private func changesView(files: [String], uncommitted: UInt32, branch: UInt32?) -> ChangesView {
    ChangesView(
        session: "shop/checkout", view: .branch, baseBranch: "main",
        files: files.map {
            ChangedFileView(
                path: $0, oldPath: nil, kind: .modified, letter: "M", added: 1, removed: 0, binary: false,
                staging: nil, discard: nil)
        },
        added: 1, removed: 0, uncommittedCount: uncommitted, branchCount: branch, stagedCount: 0, commits: [],
        live: true, problem: nil)
}

/// A project of the overview with a row for each of `rows`.
private func project(_ name: String, rows: [String]) -> ProjectOverviewView {
    ProjectOverviewView(
        name: name, preset: nil, database: nil, processSource: nil,
        mainCheckout: MainCheckoutView(path: "/code/\(name)", branch: "main", problem: nil, url: nil, label: "main"),
        sessions: rows.map {
            SessionRowView(
                session: $0, name: $0, mode: "worktree", agent: "Claude Code", detail: "Claude Code", url: nil,
                state: RowStateView(label: "Working", colour: .blue, guess: false))
        })
}

/// A core whose overview projects and sessions the test sets, with no projects unless it
/// says. Calls a test doesn't make fail it.
private final class FakeCore: DailiesCoreProtocol, @unchecked Sendable {
    var sessions: [SessionView]
    var projects: [ProjectOverviewView]
    var changes: ChangesView?
    /// The changes actions called, in order.
    var calls: [String] = []

    init(sessions: [SessionView], projects: [ProjectOverviewView] = []) {
        self.sessions = sessions
        self.projects = projects
    }

    func overview() async throws -> OverviewView { OverviewView(projects: projects, needingInput: []) }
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
    func environment(session: String) async throws -> EnvironmentView { unused() }
    func stopEnvironment(session: String, process: String?) async throws -> SessionView { unused() }
    func startEnvironment(session: String, process: String?) async throws -> SessionView { unused() }
    func restart(session: String, process: String?) async throws -> SessionView { unused() }
    func databaseUrl(session: String) async throws -> String { unused() }
    func changes(session: String, view: ChangesKind) async throws -> ChangesView {
        guard let changes else { unused() }
        return changes
    }
    func fileDiff(session: String, view: ChangesKind, path: String) async throws -> DiffView { unused() }
    func stage(session: String, paths: [String]?) async throws {
        calls.append("stage \(session) \(paths.map { "\($0)" } ?? "all")")
    }
    func unstage(session: String, paths: [String]?) async throws {
        calls.append("unstage \(session) \(paths.map { "\($0)" } ?? "all")")
    }
    func discard(session: String, paths: [String]) async throws { unused() }
    func commit(session: String, message: String) async throws -> CommittedView { unused() }
    func attachLogs(session: String, process: String?, listener: LogListener) async throws -> LogStream {
        unused()
    }
    func endSession(session: String) async throws -> EndedView {
        calls.append("end \(session)")
        sessions.removeAll { $0.reference == session }
        return EndedView(session: session, name: session)
    }
    func keepCheck(session: String) async throws -> KeepCheckView { unused() }
    func keepSession(session: String, choices: KeepChoices) async throws -> KeepOutcomeView {
        calls.append("keep \(session) \(choices.strategy ?? "squash") leave \(choices.leave)")
        sessions.removeAll { $0.reference == session }
        return .kept(
            kept: KeptView(
                session: session, branch: "checkout", baseBranch: "main", strategy: choices.strategy ?? "squash",
                commit: "c3f81d2", removed: [], leftBehind: [], failed: [],
                reminder: ReminderView(general: "", commands: [])))
    }
    func askAgentToRebase(session: String) async throws -> RebaseRequestView { unused() }

    private func unused(_ function: String = #function) -> Never {
        fatalError("FakeCore.\(function) isn't used by these tests")
    }
}

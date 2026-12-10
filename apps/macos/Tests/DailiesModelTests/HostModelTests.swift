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

    func testRemoveProjectNamesTheSessionsThatKeepItFromBeingRemoved() async throws {
        let core = FakeCore(
            sessions: [session("shop", "checkout")], projects: [project("shop", rows: ["shop/checkout"])])
        let model = HostModel()
        try await model.run(core)

        model.askToRemoveProject("shop")

        XCTAssertEqual(model.removingProject?.sessions, ["shop/checkout"])
        XCTAssertEqual(model.removingProject?.path, "/code/shop")
    }

    func testRemovingAProjectCallsTheCoreAndDropsIt() async throws {
        let core = FakeCore(sessions: [], projects: [project("shop", rows: [])])
        let model = HostModel()
        try await model.run(core)
        model.askToRemoveProject("shop")

        await model.removeProject("shop")

        XCTAssertEqual(core.calls, ["remove project shop"])
        XCTAssertNil(model.removingProject)
        XCTAssertTrue(model.projects.isEmpty)
        XCTAssertNil(model.removeProblem)
    }

    func testAProjectTheCoreWontRemoveSaysWhy() async throws {
        let core = FakeCore(sessions: [], projects: [project("shop", rows: [])])
        core.failure = CoreError.Api(kind: .conflict, message: "shop still has a session: feat-x")
        let model = HostModel()
        try await model.run(core)

        await model.removeProject("shop")

        XCTAssertEqual(model.removeProblem, "shop still has a session: feat-x")
        XCTAssertEqual(model.projects.map(\.name), ["shop"])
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

    func testChoosingKeepOpensTheKeepDialogAndStopCutOrEndTheirConfirmation() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: [session("shop", "checkout")]))

        model.choose(.keep, for: session("shop", "checkout"))
        XCTAssertEqual(model.keeping?.session, "shop/checkout")
        model.keeping = nil
        for outcome in [SessionOutcome.stop, .cut, .end] {
            model.choose(outcome, for: session("shop", "checkout", offering: [outcome]))
            XCTAssertEqual(model.confirming?.session, "shop/checkout")
            XCTAssertEqual(model.confirming?.outcome, outcome)
            model.confirming = nil
        }
    }

    func testOnlyAnOutcomeTheCoreOffersEnabledCanBeChosen() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: []))
        let creating = session(
            "shop", "checkout",
            outcomes: [
                OfferedOutcome(outcome: .keep, disabled: "still being set up"),
                OfferedOutcome(outcome: .cut, disabled: "still being set up"),
            ])

        model.choose(.cut, for: creating)
        model.choose(.stop, for: creating)

        XCTAssertFalse(model.canChoose(.cut, for: creating))
        XCTAssertNil(model.confirming)
        XCTAssertNil(model.keeping)
    }

    func testNoOutcomeCanBeChosenWhileADialogIsOpen() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: []))
        model.confirming = OutcomeRequest(session: "shop/cart", outcome: .cut)

        XCTAssertFalse(model.canChoose(.stop, for: session("shop", "checkout")))
    }

    func testStoppingCallsTheCoreDisablingTheSessionsOutcomesWhileItRuns() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)
        let running = session("shop", "checkout")
        core.whileCalled = { [weak model] in
            await MainActor.run {
                XCTAssertEqual(model?.runningOutcome(of: "shop/checkout"), .stop)
                XCTAssertFalse(model?.canChoose(.cut, for: running) ?? true)
            }
        }

        try await model.stopSession("shop/checkout")

        XCTAssertEqual(core.calls, ["stop shop/checkout"])
        XCTAssertNil(model.runningOutcome(of: "shop/checkout"))
        XCTAssertEqual(model.session("shop/checkout")?.status, .stopped, "read again")
    }

    func testStartingCallsTheCoreAndKeepsWhyItFailed() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout", status: .stopped)])
        let model = HostModel()
        try await model.run(core)

        await model.startSession("shop/checkout")
        XCTAssertEqual(core.calls, ["start shop/checkout"])
        XCTAssertNil(model.startProblem(of: "shop/checkout"))

        core.failure = CoreError.Api(kind: .invalid, message: "the worktree is gone")
        await model.startSession("shop/checkout")
        XCTAssertEqual(model.startProblem(of: "shop/checkout"), "the worktree is gone")
        XCTAssertNil(model.runningOutcome(of: "shop/checkout"))
    }

    func testCuttingRunsTheHooksOrSkipsThemAndClosesTheConfirmationOnceTheSessionIsGone() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)
        model.selection = .session("shop/checkout")
        model.choose(.cut, for: session("shop", "checkout"))
        core.failure = CoreError.Api(kind: .hookFailed, message: "before_delete failed")

        do {
            _ = try await model.cutSession("shop/checkout", beforeDelete: .run)
            XCTFail("the hook failure wasn't thrown")
        } catch CoreError.Api(.hookFailed, _) {}
        XCTAssertNotNil(model.confirming, "nothing was removed, so the dialog stays")
        core.failure = nil
        let cut = try await model.cutSession("shop/checkout", beforeDelete: .skip)

        XCTAssertEqual(core.calls, ["cut shop/checkout run", "cut shop/checkout skip"])
        XCTAssertEqual(cut.left, [])
        XCTAssertNil(model.confirming)
        XCTAssertEqual(model.selection, .home)
    }

    func testAConfirmationClosesOnceItsSessionIsGoneFromTheCore() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)
        model.choose(.cut, for: session("shop", "checkout"))

        core.sessions = []
        await model.refresh()

        XCTAssertNil(model.confirming)
    }

    func testAConfirmationClosesOnceItsSessionNoLongerOffersItsOutcome() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)
        model.choose(.stop, for: session("shop", "checkout"))

        // Stopped from the CLI: it offers Start now.
        core.sessions = [session("shop", "checkout", status: .stopped, offering: [.keep, .start, .cut])]
        await model.refresh()
        XCTAssertNil(model.confirming)

        model.choose(.cut, for: core.sessions[0])
        // Partly cut: broken, it still offers Cut.
        core.sessions = [session("shop", "checkout", status: .broken, offering: [.keep, .cut])]
        await model.refresh()
        XCTAssertEqual(model.confirming?.outcome, .cut)
    }

    func testTheSelectedSessionIsTheOneShownAndNoneAtHome() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: [session("shop", "checkout")]))

        XCTAssertNil(model.selectedSession)
        model.selection = .session("shop/checkout")
        XCTAssertEqual(model.selectedSession?.reference, "shop/checkout")
    }

    func testAtHomeNoTabCanBeShown() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: [session("shop", "checkout")]))

        XCTAssertFalse(model.canShow(.agent))
        XCTAssertFalse(model.canShow(.changes))
        XCTAssertFalse(model.canShow(.environment))
        model.show(.changes)
        XCTAssertEqual(model.sessionTab, .agent)
    }

    func testAWorktreeSessionShowsEveryTabAndASingleSessionNoEnvironment() async throws {
        var single = session("shop", "main")
        single.mode = .single
        let model = HostModel()
        try await model.run(FakeCore(sessions: [session("shop", "checkout"), single]))

        model.selection = .session("shop/checkout")
        model.show(.environment)
        XCTAssertEqual(model.sessionTab, .environment)
        model.show(.changes)
        XCTAssertEqual(model.sessionTab, .changes)

        model.selection = .session("shop/main")
        XCTAssertTrue(model.canShow(.agent))
        XCTAssertTrue(model.canShow(.changes))
        XCTAssertFalse(model.canShow(.environment))
        model.show(.environment)
        XCTAssertEqual(model.sessionTab, .changes)
    }

    func testNoTabCanBeShownWhileADialogIsOpen() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: [session("shop", "checkout")]))
        model.selection = .session("shop/checkout")

        model.isAddingProject = true
        XCTAssertFalse(model.canShow(.changes))
        model.show(.changes)
        XCTAssertEqual(model.sessionTab, .agent)
    }

    func testKeepingCallsTheCoreAndTheKeptSessionLeavesTheModel() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)
        model.selection = .session("shop/checkout")

        let outcome = try await model.keep(
            "shop/checkout",
            choices: KeepChoices(
                strategy: "merge", message: nil, commitMessage: nil, leave: ["database"], skipBeforeDelete: false,
                mergedConfirmed: false))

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

/// A worktree session `status`, offering `outcomes`: by default what the core offers a
/// running one, Keep, Stop and Cut.
private func session(
    _ project: String, _ slug: String, status: SessionStatus = .running,
    outcomes: [OfferedOutcome] = [.keep, .stop, .cut].map { OfferedOutcome(outcome: $0, disabled: nil) }
) -> SessionView {
    SessionView(
        project: project, slug: slug, name: slug, mode: .worktree, branch: slug, baseBranch: "main",
        worktree: nil, mainCheckout: nil, status: status, problem: nil, url: nil, processes: [],
        owned: [], agent: nil, shell: .notStarted, isMerged: false, outcomes: outcomes, pullRequest: nil)
}

/// `session` with an exited agent, for which the core offers Start new conversation or not.
private func withAgent(_ session: SessionView, offeringNewConversation: Bool) -> SessionView {
    var session = session
    session.agent = SessionAgentView(
        key: "claude-code", name: "Claude Code", run: .exited(code: 1, status: "exit status: 1"), state: nil,
        resumes: true, canStartNewConversation: offeringNewConversation)
    return session
}

/// A worktree session `status` offering only `outcomes`, each enabled.
private func session(
    _ project: String, _ slug: String, status: SessionStatus = .running, offering outcomes: [SessionOutcome]
) -> SessionView {
    session(project, slug, status: status, outcomes: outcomes.map { OfferedOutcome(outcome: $0, disabled: nil) })
}

/// What the core says of `session`'s pull request in a `pull-request` project on GitHub.
private func pullRequestStatus(
    _ session: String, pullRequest: PullRequestView? = nil, proposal: PullRequestProposalView? = nil
) -> PullRequestStatusView {
    PullRequestStatusView(
        session: session, landing: .pullRequest, codeHost: "GitHub", pullRequest: pullRequest, problem: nil,
        proposal: proposal)
}

private let proposal = PullRequestProposalView(
    title: "Add the cart", body: "- Add the cart", baseBranch: "main", refused: nil)

@MainActor
final class PullRequestModelTests: XCTestCase {
    func testReadingAPullRequestKeepsWhatTheCoreSaidAndReadsTheSessionsAgain() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let open = PullRequestView(number: 12, state: .open, url: "https://github.com/acme/shop/pull/12")
        core.pullRequest = pullRequestStatus("shop/checkout", pullRequest: open)
        let model = HostModel()
        try await model.run(core)
        core.sessions[0].pullRequest = open

        await model.readPullRequest(of: "shop/checkout")

        XCTAssertEqual(core.calls, ["pull request shop/checkout"])
        XCTAssertEqual(model.pullRequest(of: "shop/checkout")?.pullRequest, open)
        XCTAssertEqual(model.session("shop/checkout")?.pullRequest, open, "the sidebar and header read it again")
        XCTAssertFalse(model.isReadingPullRequest(of: "shop/checkout"))
    }

    func testAPullRequestThatCantBeReadKeepsWhyUntilItIsReadAgain() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        core.failure = CoreError.Api(kind: .failed, message: "could not read the config")
        let model = HostModel()
        try await model.run(core)

        await model.readPullRequest(of: "shop/checkout")
        let failed = model.pullRequestProblem(of: "shop/checkout")
        core.failure = nil
        core.pullRequest = pullRequestStatus("shop/checkout", proposal: proposal)
        await model.readPullRequest(of: "shop/checkout")

        XCTAssertEqual(failed, "could not read the config")
        XCTAssertNil(model.pullRequestProblem(of: "shop/checkout"))
    }

    func testCreatePullRequestOpensOnlyWhenTheCoreProposesOne() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout"), session("shop", "search")])
        core.pullRequest = pullRequestStatus("shop/checkout", proposal: proposal)
        let model = HostModel()
        try await model.run(core)
        await model.readPullRequest(of: "shop/checkout")

        model.openCreatePullRequest(for: "shop/search")
        let unread = model.creatingPullRequest
        model.openCreatePullRequest(for: "shop/checkout")

        XCTAssertNil(unread, "nothing proposes one for a session whose pull request wasn't read")
        XCTAssertEqual(model.creatingPullRequest?.session, "shop/checkout")
    }

    func testPushingInAPullRequestProjectReadsThePullRequestAgain() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout"), session("shop", "search")])
        core.pullRequest = pullRequestStatus("shop/checkout", proposal: proposal)
        let model = HostModel()
        try await model.run(core)
        await model.readPullRequest(of: "shop/checkout")
        core.calls = []

        _ = try await model.push(in: "shop/checkout")
        _ = try await model.push(in: "shop/search")

        XCTAssertEqual(
            core.calls, ["push shop/checkout", "pull request shop/checkout", "push shop/search"],
            "only a session whose pull request was read is read again")
    }

    func testCreatingAPullRequestKeepsWhatTheCoreSaysOfTheNewOne() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        core.pullRequest = pullRequestStatus("shop/checkout", proposal: proposal)
        let model = HostModel()
        try await model.run(core)

        try await model.createPullRequest(
            in: "shop/checkout", new: NewPullRequest(title: "Add the cart", body: "", draft: true))

        XCTAssertEqual(core.calls, ["create pull request shop/checkout Add the cart draft"])
        XCTAssertEqual(model.pullRequest(of: "shop/checkout")?.pullRequest?.state, .draft)
        XCTAssertNil(model.pullRequest(of: "shop/checkout")?.proposal)
    }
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

    func testPushingCallsTheCoreAndReadsTheChangesAgain() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)

        let pushed = try await model.push(in: "shop/checkout")

        XCTAssertEqual(core.calls, ["push shop/checkout"])
        XCTAssertEqual(pushed.remote, "origin")
        XCTAssertEqual(model.changesRevisions["shop/checkout"], 1)
    }

    func testCommitAndPushCallsTheCoreOnceAndReadsTheChangesAgain() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)

        let committed = try await model.commitAndPush(in: "shop/checkout", message: "add the cart")

        XCTAssertEqual(core.calls, ["commit and push shop/checkout add the cart"])
        XCTAssertEqual(committed.pushed?.remote, "origin")
        XCTAssertEqual(model.changesRevisions["shop/checkout"], 1)
    }

    func testAShellStartedEventAsksTheShellToAttachAgain() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: [session("shop", "checkout")]))
        var started: [String] = []
        model.onShellStarted = { started.append($0) }

        model.handle(.shellStarted(session: "shop/checkout", pid: 4242))
        model.handle(.agentStarted(session: "shop/checkout", pid: 4343))

        XCTAssertEqual(started, ["shop/checkout"])
        XCTAssertNil(model.environmentRevisions["shop/checkout"])
    }

    func testStartingAndRenewingTheShellCallTheCoreAndReadItAgain() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)

        try await model.startShell(of: "shop/checkout")
        try await model.newShell(of: "shop/checkout")

        XCTAssertEqual(core.calls, ["start shell shop/checkout", "new shell shop/checkout"])
        guard case .running(let snapshot) = model.state else { return XCTFail("not running") }
        XCTAssertEqual(snapshot.session("shop/checkout")?.shell, .running(pid: 4242))
    }

    func testStartNewConversationCanBeChosenWhenTheCoreOffersItAndNoDialogIsOpen() async throws {
        let model = HostModel()
        try await model.run(FakeCore(sessions: []))
        let offered = withAgent(session("shop", "a"), offeringNewConversation: true)
        let notOffered = withAgent(session("shop", "b"), offeringNewConversation: false)

        XCTAssertTrue(model.canStartNewConversation(for: offered))
        XCTAssertFalse(model.canStartNewConversation(for: notOffered))
        XCTAssertFalse(model.canStartNewConversation(for: session("shop", "c")))
        model.isAddingProject = true
        XCTAssertFalse(model.canStartNewConversation(for: offered))
    }

    func testStartingANewConversationCallsTheCoreAndKeepsItsRefusalAsTheAgentProblem() async throws {
        let stopped = withAgent(session("shop", "checkout"), offeringNewConversation: true)
        let core = FakeCore(sessions: [stopped])
        let model = HostModel()
        try await model.run(core)
        core.failure = CoreError.Api(kind: .conflict, message: "shop/checkout is stopped")

        await model.startNewConversation(stopped)
        XCTAssertEqual(model.newConversationProblem(of: "shop/checkout"), "shop/checkout is stopped")
        core.failure = nil
        await model.startNewConversation(stopped)

        XCTAssertEqual(core.calls, ["new conversation shop/checkout", "new conversation shop/checkout"])
        XCTAssertNil(model.newConversationProblem(of: "shop/checkout"))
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
        live: true, problem: nil, push: nil)
}

@MainActor
final class AgentSettingsTests: XCTestCase {
    func testLoadingListsTheAgentsTheCoreHasInItsOrder() async throws {
        let core = FakeCore(sessions: [])
        core.agents = [agent("claude-code", builtIn: true), agent("aider")]
        let model = HostModel()
        try await model.run(core)

        await model.loadAgents()

        XCTAssertEqual(model.agents, .loaded([agent("claude-code", builtIn: true), agent("aider")]))
    }

    func testTheAgentsWaitForTheHostToStart() async {
        let model = HostModel()

        await model.loadAgents()

        XCTAssertEqual(model.agents, .loading)
    }

    func testAListThatFailsShowsWhyInstead() async throws {
        let core = FakeCore(sessions: [])
        let model = HostModel()
        try await model.run(core)
        core.failure = CoreError.Api(kind: .failed, message: "could not look for the agents")

        await model.loadAgents()

        XCTAssertEqual(model.agents, .failed("could not look for the agents"))
    }

    func testAddingEditingAndRemovingCallTheCoreAndListTheAgentsAgain() async throws {
        let core = FakeCore(sessions: [])
        core.agents = [agent("claude-code", builtIn: true)]
        let model = HostModel()
        try await model.run(core)
        await model.loadAgents()

        try await model.addAgent(
            NewAgent(
                name: "aider", command: "aider", arguments: ["--no-git"], prompt: .flag(flag: "--message"),
                resume: .latest(arguments: ["--continue"])))
        guard case .loaded(let added) = model.agents else { return XCTFail("not listed: \(model.agents)") }
        XCTAssertEqual(added.map(\.key), ["claude-code", "aider"])
        XCTAssertEqual(added.last?.arguments, ["--no-git"])
        XCTAssertEqual(added.last?.prompt, .flag(flag: "--message"))
        XCTAssertEqual(added.last?.resume, .latest(arguments: ["--continue"]))

        try await model.editAgent(
            "aider",
            edit: AgentEdit(
                name: "Aider", command: "aider", arguments: [], prompt: PromptArgumentView.none, resume: nil))
        guard case .loaded(let edited) = model.agents else { return XCTFail("not listed: \(model.agents)") }
        XCTAssertEqual(edited.last?.name, "Aider")
        XCTAssertEqual(edited.last?.arguments, [])
        XCTAssertEqual(edited.last?.prompt, PromptArgumentView.none)

        try await model.removeAgent("aider")
        XCTAssertEqual(model.agents, .loaded([agent("claude-code", builtIn: true)]))
        XCTAssertEqual(
            core.calls,
            ["add agent aider [\"--no-git\"]", "edit agent aider", "remove agent aider"])
    }

    func testARefusedAgentThrowsTheCoresErrorAndLeavesTheListAsItWas() async throws {
        let core = FakeCore(sessions: [])
        core.agents = [agent("claude-code", builtIn: true)]
        let model = HostModel()
        try await model.run(core)
        await model.loadAgents()
        core.agentFailure = CoreError.Api(kind: .conflict, message: "Claude Code has that name already")

        do {
            try await model.addAgent(
                NewAgent(name: "claude code", command: "claude", arguments: [], prompt: .positional, resume: .none))
            XCTFail("the refusal wasn't thrown")
        } catch {
            XCTAssertEqual(message(of: error), "Claude Code has that name already")
        }
        XCTAssertEqual(model.agents, .loaded([agent("claude-code", builtIn: true)]))
    }
}

/// An agent definition whose name is its key, found on `PATH` unless built in.
private func agent(_ key: String, builtIn: Bool = false) -> AgentView {
    AgentView(
        key: key, name: key, command: key, arguments: [], prompt: .positional, resume: .none, builtIn: builtIn,
        found: builtIn ? nil : "/usr/local/bin/\(key)")
}

/// A project of the overview with a row for each of `rows`.
private func project(_ name: String, rows: [String]) -> ProjectOverviewView {
    ProjectOverviewView(
        name: name, preset: nil, database: nil, processSource: nil,
        mainCheckout: MainCheckoutView(path: "/code/\(name)", branch: "main", problem: nil, url: nil, label: "main"),
        sessions: rows.map {
            SessionRowView(
                session: $0, name: $0, mode: "worktree", agent: "Claude Code", detail: "Claude Code", url: nil,
                state: RowStateView(label: "Working", colour: .blue, guess: false), isPullRequestMerged: false)
        })
}

/// Settings › Domains & HTTPS against a fake core and a fake system: the order of the clean
/// URLs setup and undo, and what is left when a step fails or the prompt is cancelled.
@MainActor
final class DomainsSettingsTests: XCTestCase {
    private func model(_ core: FakeCore, _ system: FakeCleanUrlsSystem) async throws -> HostModel {
        let model = HostModel()
        model.cleanUrlsSystem = system
        try await model.run(core)
        return model
    }

    func testLoadingShowsTheSettingsCleanUrlsAndTheCertificateAuthority() async throws {
        let core = FakeCore(sessions: [])
        let model = try await model(core, FakeCleanUrlsSystem())

        await model.loadDomains()

        guard case .loaded(let domains) = model.domains else { return XCTFail("\(model.domains)") }
        XCTAssertEqual(domains.settings.sessionUrlPort, 7443)
        XCTAssertEqual(domains.cleanUrls.urlPattern, "https://<session>.<project>.localhost:7443")
        XCTAssertEqual(domains.authority.trusted, true)
    }

    func testChangingThePortShowsInTheSettingsAndARefusalIsThrown() async throws {
        let core = FakeCore(sessions: [])
        let model = try await model(core, FakeCleanUrlsSystem())

        try await model.setSessionUrlPort(8443)
        guard case .loaded(let domains) = model.domains else { return XCTFail("\(model.domains)") }
        XCTAssertEqual(domains.settings.sessionUrlPort, 8443)

        do {
            try await model.setSessionUrlPort(443)
            XCTFail("443 was accepted")
        } catch {
            XCTAssertEqual(message(of: error), "the session URL port can't be 443")
        }
    }

    func testSettingUpPreparesRegistersRunsTheAdminCommandThenFinishes() async throws {
        let core = FakeCore(sessions: [])
        let system = FakeCleanUrlsSystem()
        let model = try await model(core, system)

        await model.setUpCleanUrls()

        XCTAssertEqual(core.calls, ["prepare", "finish"])
        XCTAssertEqual(system.calls, ["register", "admin: write the resolver file"])
        XCTAssertNil(model.domainsProblem)
        guard case .loaded(let domains) = model.domains else { return XCTFail("\(model.domains)") }
        XCTAssertTrue(domains.cleanUrls.on)
    }

    func testWhileAnotherProgramHasPort443TheAgentIsntRegisteredButNamesStillResolve() async throws {
        let core = FakeCore(sessions: [])
        core.cleanUrls.takePort443 = false
        let system = FakeCleanUrlsSystem()
        let model = try await model(core, system)

        await model.setUpCleanUrls()

        XCTAssertEqual(system.calls, ["admin: write the resolver file"])
        XCTAssertEqual(core.calls, ["prepare", "finish"])
        XCTAssertNil(model.domainsProblem)
    }

    func testChangingTheResolverPortShowsInTheSettingsAndARefusalIsThrown() async throws {
        let core = FakeCore(sessions: [])
        let model = try await model(core, FakeCleanUrlsSystem())

        try await model.setResolverPort(8053)
        guard case .loaded(let domains) = model.domains else { return XCTFail("\(model.domains)") }
        XCTAssertEqual(domains.settings.resolverPort, 8053)

        core.cleanUrls.on = true
        do {
            try await model.setResolverPort(9053)
            XCTFail("the resolver port changed while clean URLs are on")
        } catch {
            XCTAssertEqual(message(of: error), "turn clean URLs off first")
        }
    }

    func testWhereNamesResolveAlreadyNoAdminCommandRuns() async throws {
        let core = FakeCore(sessions: [])
        core.cleanUrls.resolves = true
        let system = FakeCleanUrlsSystem()
        let model = try await model(core, system)

        await model.setUpCleanUrls()

        XCTAssertEqual(system.calls, ["register"])
        XCTAssertEqual(core.calls, ["prepare", "finish"])
    }

    func testCancellingThePromptUnregistersCancelsAndSaysNothing() async throws {
        let core = FakeCore(sessions: [])
        let system = FakeCleanUrlsSystem()
        system.adminFailure = CleanUrlsCancelled()
        let model = try await model(core, system)

        await model.setUpCleanUrls()

        XCTAssertEqual(system.calls, ["register", "admin: write the resolver file", "unregister"])
        XCTAssertEqual(core.calls, ["prepare", "cancel"])
        XCTAssertEqual(model.domainsProblem, "The admin password prompt was cancelled, so nothing changed.")
        XCTAssertFalse(core.settings.cleanUrls)
    }

    func testAFailingFinishUndoesWhatWasDoneAndShowsWhy() async throws {
        let core = FakeCore(sessions: [])
        core.cleanUrlsFailures["finish"] = CoreError.Api(
            kind: .failed, message: "macOS still doesn't resolve *.localhost names, so clean URLs stay off")
        let system = FakeCleanUrlsSystem()
        let model = try await model(core, system)
        system.onAdmin = { @Sendable command in
            if command == "write the resolver file" { core.cleanUrls.removeCommand = "remove the resolver file" }
        }

        await model.setUpCleanUrls()

        XCTAssertEqual(
            system.calls,
            ["register", "admin: write the resolver file", "admin: remove the resolver file", "unregister"])
        XCTAssertEqual(core.calls, ["prepare", "finish", "cancel"])
        XCTAssertEqual(
            model.domainsProblem, "macOS still doesn't resolve *.localhost names, so clean URLs stay off")
        XCTAssertFalse(model.isChangingDomains)
    }

    func testARefusedPrepareChangesNothingElseAndShowsWhy() async throws {
        let core = FakeCore(sessions: [])
        core.cleanUrlsFailures["prepare"] = CoreError.Api(
            kind: .conflict, message: "another program answers on 127.0.0.1:443")
        let system = FakeCleanUrlsSystem()
        let model = try await model(core, system)

        await model.setUpCleanUrls()

        XCTAssertEqual(system.calls, [])
        XCTAssertEqual(core.calls, ["prepare"])
        XCTAssertEqual(model.domainsProblem, "another program answers on 127.0.0.1:443")
    }

    func testTurningOffRemovesTheFileUnregistersThenTurnsOff() async throws {
        let core = FakeCore(sessions: [])
        core.cleanUrls.on = true
        core.cleanUrls.removeCommand = "remove the resolver file"
        let system = FakeCleanUrlsSystem()
        let model = try await model(core, system)

        await model.turnOffCleanUrls()

        XCTAssertEqual(system.calls, ["admin: remove the resolver file", "unregister"])
        XCTAssertEqual(core.calls, ["turn off"])
        XCTAssertNil(model.domainsProblem)
    }

    func testCancellingTheRemovalLeavesCleanUrlsOn() async throws {
        let core = FakeCore(sessions: [])
        core.cleanUrls.on = true
        core.cleanUrls.removeCommand = "remove the resolver file"
        let system = FakeCleanUrlsSystem()
        system.adminFailure = CleanUrlsCancelled()
        let model = try await model(core, system)

        await model.turnOffCleanUrls()

        XCTAssertEqual(system.calls, ["admin: remove the resolver file"])
        XCTAssertEqual(core.calls, [])
        XCTAssertTrue(core.cleanUrls.on)
        XCTAssertEqual(
            model.domainsProblem,
            "The admin password prompt was cancelled, so clean URLs stay on: /etc/resolver/localhost is still there.")
    }

    func testWithoutTheAppsSystemCleanUrlsCantBeSetUp() async throws {
        let core = FakeCore(sessions: [])
        let model = HostModel()
        try await model.run(core)

        await model.setUpCleanUrls()

        XCTAssertEqual(core.calls, [])
        XCTAssertEqual(model.domainsProblem, "clean URLs are set up only by the Dailies app")
    }

    func testReinstallingTheCertificateUntrustsThenTrusts() async throws {
        let core = FakeCore(sessions: [])
        let model = try await model(core, FakeCleanUrlsSystem())

        await model.reinstallCertificate()

        XCTAssertEqual(core.calls, ["untrust", "trust"])
    }
}

/// Settings › Browser and General, and opening sessions, checkouts and files in the browser
/// and the editor.
@MainActor
final class KnownAppsTests: XCTestCase {
    func testTheBrowserAndEditorPickersOfferWhatIsDetectedAndWhatIsChosen() async throws {
        let core = FakeCore(sessions: [])
        core.browsers = [
            browser("chrome", detected: true), browser("firefox", detected: false),
            browser("safari", detected: true), browser("arc", detected: false, chosen: true),
        ]
        core.editors = [editor("vscode", detected: false), editor("phpstorm", detected: true)]
        let model = HostModel()
        try await model.run(core)

        await model.loadKnownApps()

        guard case .loaded(let apps) = model.knownApps else { return XCTFail("\(model.knownApps)") }
        XCTAssertEqual(apps.browserChoices.map(\.key), ["chrome", "safari", "arc"])
        XCTAssertEqual(apps.editorChoices.map(\.key), ["phpstorm"])
    }

    func testChoosingABrowserSavesItThroughTheCoreAndReadsTheSettingsAgain() async throws {
        let core = FakeCore(sessions: [])
        core.browsers = [browser("chrome", detected: true), browser("firefox", detected: true)]
        let model = HostModel()
        try await model.run(core)
        await model.loadKnownApps()

        try await model.setBrowser("firefox")
        try await model.setEditor(nil)

        XCTAssertEqual(core.calls, ["set browser firefox", "set editor first detected"])
        guard case .loaded(let apps) = model.knownApps else { return XCTFail("\(model.knownApps)") }
        XCTAssertEqual(apps.settings.browser?.key, "firefox")
        XCTAssertEqual(apps.browsers.filter(\.chosen).map(\.key), ["firefox"])
    }

    func testABrowserTheCoreRefusesThrowsItsMessageAndChangesNothing() async throws {
        let core = FakeCore(sessions: [])
        let model = HostModel()
        try await model.run(core)

        do {
            try await model.setBrowser("netscape")
            XCTFail("the core's refusal wasn't thrown")
        } catch {
            XCTAssertEqual(message(of: error), "there is no browser netscape")
        }
        XCTAssertNil(core.settings.browser)
    }

    func testOpeningCallsTheCoreAndLeavesTheSelectionAsItIs() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        let model = HostModel()
        try await model.run(core)
        model.selection = .session("shop/checkout")

        await model.openInBrowser(session: "shop/checkout")
        await model.openMainCheckout(project: "shop")
        await model.openInEditor("shop/checkout")
        await model.openInEditor("shop/checkout", path: "app/Cart.php")

        XCTAssertEqual(
            core.calls,
            [
                "open shop/checkout", "open main checkout shop", "edit shop/checkout",
                "edit shop/checkout app/Cart.php",
            ])
        XCTAssertNil(model.openProblem)
        XCTAssertEqual(model.selection, .session("shop/checkout"))
    }

    func testWhatTheCoreRefusesWhenOpeningIsShownWithItsMessage() async throws {
        let core = FakeCore(sessions: [session("shop", "checkout")])
        core.failure = CoreError.Api(
            kind: .failed, message: "Firefox isn't installed, so it can't open https://checkout.shop.localhost")
        let model = HostModel()
        try await model.run(core)

        await model.openInBrowser(session: "shop/checkout")

        XCTAssertEqual(model.openProblem, "Firefox isn't installed, so it can't open https://checkout.shop.localhost")
    }
}

/// A known browser by `key`, named after it.
private func browser(_ key: String, detected: Bool, chosen: Bool = false) -> BrowserView {
    BrowserView(key: key, name: key.capitalized, detected: detected, chosen: chosen, needsCleanUrls: key == "safari")
}

/// A known editor by `key`, named after it.
private func editor(_ key: String, detected: Bool, chosen: Bool = false) -> EditorView {
    EditorView(key: key, name: key.capitalized, detected: detected, chosen: chosen)
}

/// A clean URLs system that records what it is asked to do.
private final class FakeCleanUrlsSystem: CleanUrlsSystem, @unchecked Sendable {
    var calls: [String] = []
    /// What running an admin command throws, while set.
    var adminFailure: Error?
    /// Called with each admin command that succeeds.
    var onAdmin: (@Sendable (String) -> Void)?

    func registerAgent() async throws { calls.append("register") }
    func unregisterAgent() async throws { calls.append("unregister") }
    func runAsAdmin(_ command: String, why: String) async throws {
        calls.append("admin: \(command)")
        if let adminFailure { throw adminFailure }
        onAdmin?(command)
    }
}

/// A core whose overview projects and sessions the test sets, with no projects unless it
/// says. Calls a test doesn't make fail it.
private final class FakeCore: DailiesCoreProtocol, @unchecked Sendable {
    var sessions: [SessionView]
    var projects: [ProjectOverviewView]
    var changes: ChangesView?
    /// The agent definitions, in the order the core lists them.
    var agents: [AgentView] = []
    /// What adding, editing or removing an agent throws, while set.
    var agentFailure: Error?
    /// The changes actions and session outcomes called, in order.
    var calls: [String] = []
    /// What the session outcome calls throw, while set.
    var failure: Error?
    /// Awaited inside each session outcome call, before it answers.
    var whileCalled: (@Sendable () async -> Void)?

    init(sessions: [SessionView], projects: [ProjectOverviewView] = []) {
        self.sessions = sessions
        self.projects = projects
    }

    func overview() async throws -> OverviewView { OverviewView(projects: projects, needingInput: []) }
    func sessions() async throws -> [SessionView] { sessions }
    func quitStops() async throws -> QuitView { QuitView(sessions: []) }
    func agents() async throws -> [AgentView] {
        if let failure { throw failure }
        return agents
    }
    func addAgent(agent: NewAgent) async throws -> AgentView {
        calls.append("add agent \(agent.name) \(agent.arguments)")
        if let agentFailure { throw agentFailure }
        let added = AgentView(
            key: agent.name, name: agent.name, command: agent.command, arguments: agent.arguments,
            prompt: agent.prompt, resume: agent.resume, builtIn: false, found: "/usr/local/bin/\(agent.command)")
        agents.append(added)
        return added
    }
    func editAgent(key: String, edit: AgentEdit) async throws -> AgentView {
        calls.append("edit agent \(key)")
        if let agentFailure { throw agentFailure }
        guard let index = agents.firstIndex(where: { $0.key == key }) else { unused() }
        if let name = edit.name { agents[index].name = name }
        if let arguments = edit.arguments { agents[index].arguments = arguments }
        if let prompt = edit.prompt { agents[index].prompt = prompt }
        return agents[index]
    }
    func removeAgent(key: String) async throws -> AgentView {
        calls.append("remove agent \(key)")
        if let agentFailure { throw agentFailure }
        guard let index = agents.firstIndex(where: { $0.key == key }) else { unused() }
        return agents.remove(at: index)
    }

    /// The settings Settings › Domains & HTTPS reads, and what it changes.
    var settings = SettingsView(
        browser: nil, editor: nil, firstDetectedEditor: nil, sessionUrlPort: 7443, proxyPort: 7443,
        cleanUrls: false, resolverPort: 7053)
    var cleanUrls = CleanUrlsView(
        on: false, port443: .unchecked, takePort443: true, resolves: false, resolverPort: nil,
        installCommand: nil, removeCommand: nil, problem: nil,
        urlPattern: "https://<session>.<project>.localhost:7443", exampleUrl: "https://feature-x.shop.localhost")
    /// What each clean URLs call, by name, throws, while set.
    var cleanUrlsFailures: [String: Error] = [:]

    func settings() async throws -> SettingsView { settings }
    func setSessionUrlPort(port: UInt16) async throws -> SettingsView {
        calls.append("set port \(port)")
        if port < 1024 { throw CoreError.Api(kind: .invalid, message: "the session URL port can't be \(port)") }
        settings.sessionUrlPort = port
        return settings
    }
    func setResolverPort(port: UInt16) async throws -> SettingsView {
        calls.append("set resolver port \(port)")
        if cleanUrls.on { throw CoreError.Api(kind: .conflict, message: "turn clean URLs off first") }
        settings.resolverPort = port
        return settings
    }
    func cleanUrls() async throws -> CleanUrlsView { cleanUrls }
    func prepareCleanUrls() async throws -> CleanUrlsView {
        try cleanUrlsCall("prepare")
        cleanUrls.resolverPort = 7053
        cleanUrls.installCommand = cleanUrls.resolves ? nil : "write the resolver file"
        return cleanUrls
    }
    func finishCleanUrls() async throws -> CleanUrlsView {
        try cleanUrlsCall("finish")
        cleanUrls.on = true
        cleanUrls.resolves = true
        settings.cleanUrls = true
        return cleanUrls
    }
    func cancelCleanUrls() async throws -> CleanUrlsView {
        try cleanUrlsCall("cancel")
        if !cleanUrls.on { cleanUrls.resolverPort = nil }
        return cleanUrls
    }
    func turnOffCleanUrls() async throws -> CleanUrlsView {
        try cleanUrlsCall("turn off")
        cleanUrls.on = false
        settings.cleanUrls = false
        return cleanUrls
    }
    /// The known browsers and editors, in the order the core lists them.
    var browsers: [BrowserView] = []
    var editors: [EditorView] = []

    func browsers() async throws -> [BrowserView] { browsers }
    func editors() async throws -> [EditorView] { editors }
    func setBrowser(key: String?) async throws -> SettingsView {
        calls.append("set browser \(key ?? "system default")")
        guard let key else {
            settings.browser = nil
            return settings
        }
        guard let index = browsers.firstIndex(where: { $0.key == key }) else {
            throw CoreError.Api(kind: .invalid, message: "there is no browser \(key)")
        }
        for other in browsers.indices { browsers[other].chosen = other == index }
        settings.browser = KnownAppView(key: key, name: browsers[index].name)
        return settings
    }
    func setEditor(key: String?) async throws -> SettingsView {
        calls.append("set editor \(key ?? "first detected")")
        settings.editor = key.map { KnownAppView(key: $0, name: $0.capitalized) }
        return settings
    }
    func openSession(session: String) async throws -> BrowserOpenedView {
        calls.append("open \(session)")
        if let failure { throw failure }
        return BrowserOpenedView(url: "https://\(session).localhost")
    }
    func openMainCheckout(project: String) async throws -> BrowserOpenedView {
        calls.append("open main checkout \(project)")
        if let failure { throw failure }
        return BrowserOpenedView(url: "https://\(project).test")
    }
    func openInEditor(target: String, path: String?) async throws -> EditorOpenedView {
        calls.append(["edit", target, path].compactMap { $0 }.joined(separator: " "))
        if let failure { throw failure }
        return EditorOpenedView(
            editor: KnownAppView(key: "zed", name: "Zed"), checkout: "/code/\(target)",
            opened: "/code/\(target)/\(path ?? "")")
    }

    func certificateAuthority() async throws -> CertificateAuthorityView {
        CertificateAuthorityView(certificate: "/home/.dailies/ca/ca.crt", trusted: true)
    }
    func trust() async throws -> TrustOutcome {
        calls.append("trust")
        return .trusted
    }
    func untrust() async throws -> TrustOutcome {
        calls.append("untrust")
        return .removed
    }

    private func cleanUrlsCall(_ call: String) throws {
        calls.append(call)
        if let failure = cleanUrlsFailures[call] { throw failure }
    }

    func addProject(path: String, choices: ProjectChoices) async throws -> AddedProjectView { unused() }
    func removeProject(project: String) async throws -> ProjectView {
        calls.append("remove project \(project)")
        if let failure { throw failure }
        guard let index = projects.firstIndex(where: { $0.name == project }) else { unused() }
        let removed = projects.remove(at: index)
        return ProjectView(name: removed.name, path: removed.mainCheckout.path, mainCheckoutUrl: nil)
    }
    func attachTerminal(session: String, kind: TerminalKind, listener: TerminalListener) async throws
        -> TerminalStream
    { unused() }
    func startShell(session: String) async throws -> SessionView { try shell("start shell \(session)", of: session) }
    func newShell(session: String) async throws -> SessionView { try shell("new shell \(session)", of: session) }
    func endShell(session: String) async throws -> SessionView { unused() }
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
    func startNewConversation(session: String) async throws -> SessionView {
        calls.append("new conversation \(session)")
        if let failure { throw failure }
        return sessions.first { $0.reference == session }!
    }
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
    func commitAndPush(session: String, message: String) async throws -> CommittedView {
        calls.append("commit and push \(session) \(message)")
        return CommittedView(session: session, commit: "1a2b3c4", pushed: pushed(session), pushFailure: nil)
    }
    func push(session: String) async throws -> PushedView {
        calls.append("push \(session)")
        return pushed(session)
    }
    private func pushed(_ session: String) -> PushedView {
        PushedView(
            session: session, branch: "checkout", remote: "origin", remoteBranch: "checkout", commits: 1,
            setUpstream: false)
    }
    func attachLogs(session: String, process: String?, listener: LogListener) async throws -> LogStream {
        unused()
    }
    func endSession(session: String) async throws -> EndedView {
        calls.append("end \(session)")
        sessions.removeAll { $0.reference == session }
        return EndedView(session: session, name: session)
    }
    /// What reading a session's pull request returns, while set.
    var pullRequest: PullRequestStatusView?
    func pullRequest(session: String) async throws -> PullRequestStatusView {
        calls.append("pull request \(session)")
        if let failure { throw failure }
        guard let pullRequest else { unused() }
        return pullRequest
    }
    func createPullRequest(session: String, new: NewPullRequest) async throws -> PullRequestStatusView {
        calls.append("create pull request \(session) \(new.title)\(new.draft ? " draft" : "")")
        let created = PullRequestView(
            number: 7, state: new.draft ? .draft : .open, url: "https://github.com/acme/shop/pull/7")
        pullRequest = pullRequestStatus(session, pullRequest: created)
        return pullRequest!
    }
    func keepCheck(session: String) async throws -> KeepCheckView { unused() }
    func keepSession(session: String, choices: KeepChoices) async throws -> KeepOutcomeView {
        calls.append("keep \(session) \(choices.strategy ?? "squash") leave \(choices.leave)")
        sessions.removeAll { $0.reference == session }
        return .kept(
            kept: KeptView(
                session: session, branch: "checkout", baseBranch: "main", strategy: choices.strategy ?? "squash",
                commit: "c3f81d2", removed: [], leftBehind: [], failed: [],
                reminder: ReminderView(general: "", commands: []), pullRequest: nil))
    }
    func askAgentToRebase(session: String) async throws -> RebaseRequestView { unused() }
    func stopSession(session: String) async throws -> SessionView {
        try await outcome("stop \(session)")
        return setStatus(.stopped, of: session)
    }
    func startSession(session: String) async throws -> SessionView {
        try await outcome("start \(session)")
        return setStatus(.running, of: session)
    }
    func cutLosses(session: String) async throws -> LossesView { unused() }
    func cutSession(session: String, beforeDelete: BeforeDelete) async throws -> CutView {
        try await outcome("cut \(session) \(beforeDelete == .run ? "run" : "skip")")
        sessions.removeAll { $0.reference == session }
        return CutView(session: session, removed: [], left: [], keptBranch: nil)
    }

    /// Records the shell call `call`, then throws `failure` if set, or says the shell runs.
    private func shell(_ call: String, of reference: String) throws -> SessionView {
        calls.append(call)
        if let failure { throw failure }
        guard let index = sessions.firstIndex(where: { $0.reference == reference }) else { unused() }
        sessions[index].shell = .running(pid: 4242)
        return sessions[index]
    }

    /// Records the call `call`, waits for `whileCalled`, then throws `failure` if set.
    private func outcome(_ call: String) async throws {
        calls.append(call)
        await whileCalled?()
        if let failure { throw failure }
    }

    private func setStatus(_ status: SessionStatus, of reference: String) -> SessionView {
        guard let index = sessions.firstIndex(where: { $0.reference == reference }) else { unused() }
        sessions[index].status = status
        return sessions[index]
    }

    private func unused(_ function: String = #function) -> Never {
        fatalError("FakeCore.\(function) isn't used by these tests")
    }
}

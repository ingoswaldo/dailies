import DailiesBindings
import Foundation
import Observation

/// What the window shows: the sidebar and Home from the overview, a session screen from its
/// session.
public struct Snapshot: Sendable {
    public var overview: OverviewView
    public var sessions: [SessionView]

    public init(overview: OverviewView, sessions: [SessionView]) {
        self.overview = overview
        self.sessions = sessions
    }

    /// The session `reference` (`<project>/<slug>`) names, if it exists.
    public func session(_ reference: String) -> SessionView? {
        sessions.first { $0.reference == reference }
    }

    /// The overview's row of the session `reference` names: its row state, as the core words
    /// and colours it.
    public func row(_ reference: String) -> SessionRowView? {
        overview.projects.lazy.flatMap(\.sessions).first { $0.session == reference }
    }

    /// The project `name` names, with its main checkout.
    public func project(_ name: String) -> ProjectOverviewView? {
        overview.projects.first { $0.name == name }
    }

    /// What the sidebar selects `offset` rows away from `selection` with the arrow keys:
    /// Home, then each project's sessions in order, stopping at either end. From a session
    /// that is gone, Home.
    public func selection(from selection: Selection, by offset: Int) -> Selection {
        let order = [Selection.home] + overview.projects.flatMap(\.sessions).map { .session($0.session) }
        guard let index = order.firstIndex(of: selection) else { return .home }
        return order[min(max(index + offset, 0), order.count - 1)]
    }
}

/// What the window shows: Home, or one session's screen.
public enum Selection: Hashable, Sendable {
    case home
    case session(String)
}

/// Remove Project…, while its alert is up: the project, its main checkout, and the names of
/// the sessions that keep it from being removed (PR-6).
public struct ProjectRemovalRequest: Identifiable, Sendable {
    public var id: String { project }
    public let project: String
    public let path: String
    public let sessions: [String]
}

/// The New session dialog, open for `project` when one was picked to open it from.
public struct NewSessionRequest: Identifiable, Sendable {
    public let id = UUID()
    public var project: String?

    public init(project: String?) {
        self.project = project
    }
}

/// The tabs of a session's screen, in their order on it.
public enum SessionTab: Hashable, Sendable, CaseIterable {
    case agent
    /// The session's changes: every session has them.
    case changes
    /// A worktree session's environment; single sessions have none.
    case environment
}

/// How many files each view of a session's changes lists.
public struct ChangeCounts: Equatable, Sendable {
    public var uncommitted: UInt32
    /// `nil` for a single session, or when its branch changes can't be read.
    public var branch: UInt32?

    public init(uncommitted: UInt32, branch: UInt32?) {
        self.uncommitted = uncommitted
        self.branch = branch
    }
}

/// Which file the Changes tab shows once its files are read again.
public enum ChangesSelection {
    /// `selected` while `paths` still lists it, or else the first of `paths`.
    public static func keeping(_ selected: String?, in paths: [String]) -> String? {
        if let selected, paths.contains(selected) { return selected }
        return paths.first
    }
}

extension SessionView {
    /// `<project>/<slug>`: unique, where a slug is unique only within its project.
    public var reference: String { "\(project)/\(slug)" }

    /// `outcome` as the core offers it now, enabled or not; `nil` when it doesn't.
    public func offered(_ outcome: SessionOutcome) -> OfferedOutcome? {
        outcomes.first { $0.outcome == outcome }
    }
}

/// The host this app runs, and the projects and sessions it reports. Views update only when
/// a property they read changes.
@MainActor
@Observable
public final class HostModel {
    public enum State {
        case starting
        case running(Snapshot)
        case anotherHostRunning(String)
        case failed(String)
    }

    /// How long a refresh waits for more events, so a burst of them (a restore, a crash
    /// loop) reads the core once.
    private static let coalescing: Duration = .milliseconds(150)

    public private(set) var state = State.starting
    /// Stays on its session through refreshes; goes back to Home once the session is gone.
    public var selection: Selection = .home
    /// The tab a session's screen shows.
    public var sessionTab: SessionTab = .agent
    /// Counts, by `<project>/<slug>`, the events that changed a session's environment: its
    /// processes, its status, its setup steps. The Environment tab reads the core again
    /// when its session's count changes, so it updates from events only, never by polling.
    public private(set) var environmentRevisions: [String: Int] = [:]
    /// Counts, by `<project>/<slug>`, the changes-updated events and the actions that
    /// changed a session's changes. The Changes tab reads the core again when its session's
    /// count changes, so it updates from events only, never by polling.
    public private(set) var changesRevisions: [String: Int] = [:]
    /// The latest file counts of each session's changes, by `<project>/<slug>`, for the
    /// Changes tab's badge.
    public private(set) var changeCounts: [String: ChangeCounts] = [:]
    /// The view of its changes each session shows, while the app runs.
    private var changesKinds: [String: ChangesKind] = [:]
    /// The Add project dialog is open.
    public var isAddingProject = false
    /// Remove Project…'s alert, while it is up.
    public var removingProject: ProjectRemovalRequest?
    /// Why removing a project failed, as the core said, until the alert showing it is
    /// dismissed.
    public var removeProblem: String?
    /// The New session dialog, while it is open.
    public var newSession: NewSessionRequest?
    /// The Keep dialog, while it is open.
    public var keeping: KeepRequest?
    /// The Create pull request dialog, while it is open.
    public var creatingPullRequest: PullRequestRequest?
    /// Each worktree session's pull request, by `<project>/<slug>`, as the core last read it
    /// from the code host: when its screen opened, after Create pull request, or on Refresh.
    /// Dailies never polls the code host (RV-5).
    private var pullRequests: [String: PullRequestStatusView] = [:]
    /// Why reading each session's pull request last failed, as the core said.
    private var pullRequestProblems: [String: String] = [:]
    /// The sessions whose pull request is being read now.
    private var readingPullRequests: Set<String> = []
    /// The confirmation of Stop…, Cut… or End…, while it is open. It closes once its session
    /// is gone or no longer offers its outcome.
    public var confirming: OutcomeRequest?
    /// The session outcome each session is running now, by `<project>/<slug>`: the session's
    /// outcomes can't be chosen meanwhile.
    private var runningOutcomes: [String: SessionOutcome] = [:]
    /// Why starting each session last failed, by `<project>/<slug>`, as the core said.
    private var startProblems: [String: String] = [:]
    /// Why starting each session's agent in a new conversation last failed, by
    /// `<project>/<slug>`, as the core said.
    private var newConversationProblems: [String: String] = [:]
    /// The agent definitions Settings › Agents shows, as the core last listed them.
    public internal(set) var agents = AgentList.loading
    /// What Settings › Domains & HTTPS shows, as the core last said.
    public internal(set) var domains = DomainsLoad.loading
    /// Why the last change in Settings › Domains & HTTPS failed, as the core or the system
    /// said; cleared when the next one starts.
    public internal(set) var domainsProblem: String?
    /// A change in Settings › Domains & HTTPS is running, so another can't start.
    public internal(set) var isChangingDomains = false
    /// What Settings › Browser and Settings › General show, as the core last said.
    public internal(set) var knownApps = KnownAppsLoad.loading
    /// Why opening in the browser or the editor failed, as the core said, until the alert
    /// showing it is dismissed.
    public var openProblem: String?
    /// What only the app can do for clean URLs; the app sets it. Without it, setting clean
    /// URLs up or off fails, saying so.
    @ObservationIgnored public var cleanUrlsSystem: (any CleanUrlsSystem)?
    /// Shown once after adding a project whose `.dailies.toml` Dailies wrote: new worktree
    /// sessions won't read it until it is committed.
    public var addedNote: String?
    /// Called with `<project>/<slug>` when that session's agent starts: it has a new
    /// terminal in the core, so a view showing the old one attaches again.
    @ObservationIgnored public var onAgentStarted: ((String) -> Void)?
    /// Called with `<project>/<slug>` when that session's shell starts: it has a new
    /// terminal in the core, so a view showing the old one attaches again.
    @ObservationIgnored public var onShellStarted: ((String) -> Void)?
    @ObservationIgnored private var host: DailiesHost?
    @ObservationIgnored private(set) var core: (any DailiesCoreProtocol)?
    @ObservationIgnored private var subscription: Subscription?
    @ObservationIgnored private var isRefreshing = false
    /// Asked to refresh while it was: read the core once more.
    @ObservationIgnored private var refreshAgain = false
    /// A refresh is waiting out `coalescing`.
    @ObservationIgnored private var refreshScheduled = false

    public init() {}

    /// A model already showing `snapshot`, `agents`, `domains` and `knownApps`, with no host
    /// or core: for previews.
    public init(
        previewing snapshot: Snapshot, agents: AgentList = .loading, domains: DomainsLoad = .loading,
        knownApps: KnownAppsLoad = .loading
    ) {
        state = .running(snapshot)
        self.agents = agents
        self.domains = domains
        self.knownApps = knownApps
    }

    /// Until `start()` returns.
    public var isStarting: Bool {
        if case .starting = state { true } else { false }
    }

    /// Whether this app is the host, until `stop()`.
    public var isHosting: Bool { host != nil }

    /// Becomes the host. The core restores the sessions that were running in the
    /// background; their statuses change as it does, and as the host's events come in.
    public func start() async {
        do {
            let host = try await DailiesHost.start(home: nil, proxyPort: nil, httpPort: nil, loginShell: true)
            self.host = host
            let core = host.core()
            let forwarder = EventForwarder { [weak self] event in
                Task { @MainActor in self?.handle(event) }
            }
            subscription = try await core.subscribe(listener: forwarder)
            try await run(core)
        } catch let HostError.AlreadyRunning(_, message) {
            state = .anotherHostRunning(message)
        } catch {
            state = .failed(String(describing: error))
        }
    }

    /// Reads `core` and shows what it has; `handle` gets its events. Tests call it with a
    /// fake core, as `start()` does with the host's.
    func run(_ core: any DailiesCoreProtocol) async throws {
        self.core = core
        let snapshot = try await read(core)
        NSLog("Dailies: the host lists %d sessions", snapshot.sessions.count)
        state = .running(snapshot)
    }

    /// Reads the core again after any event, once a burst of them is over. A changes event
    /// only asks the session's Changes tab to read again: the overview doesn't change.
    func handle(_ event: EventView) {
        if case .changesUpdated(let session, let uncommitted, let branch) = event {
            changeCounts[session] = ChangeCounts(uncommitted: uncommitted, branch: branch)
            changesRevisions[session, default: 0] += 1
            return
        }
        if case .agentStarted(let session, _) = event { onAgentStarted?(session) }
        if case .shellStarted(let session, _) = event { onShellStarted?(session) }
        if let session = event.changedEnvironment {
            environmentRevisions[session, default: 0] += 1
        }
        scheduleRefresh()
    }

    /// Refreshes once `coalescing` has passed without another call starting one.
    public func scheduleRefresh() {
        if refreshScheduled { return }
        refreshScheduled = true
        Task {
            try? await Task.sleep(for: Self.coalescing)
            refreshScheduled = false
            await refresh()
        }
    }

    /// Selects the row `offset` rows away in the sidebar, as the arrow keys do.
    public func moveSelection(by offset: Int) {
        guard case .running(let snapshot) = state else { return }
        selection = snapshot.selection(from: selection, by: offset)
    }

    /// The session `reference` (`<project>/<slug>`) names, as the core last said.
    public func session(_ reference: String) -> SessionView? {
        if case .running(let snapshot) = state { snapshot.session(reference) } else { nil }
    }

    /// The session the window shows, which the Session menu acts on; `nil` on Home.
    public var selectedSession: SessionView? {
        guard case .session(let reference) = selection else { return nil }
        return session(reference)
    }

    /// Whether `tab` can be shown now, as the Session menu's tab items show it: the selected
    /// session's screen has it (a single session has no Environment tab; Home has no tabs),
    /// and no dialog is open.
    public func canShow(_ tab: SessionTab) -> Bool {
        guard !isShowingDialog, let session = selectedSession else { return false }
        return tab != .environment || session.mode == .worktree
    }

    /// Shows `tab` on the selected session's screen. Does nothing when it has no such tab.
    public func show(_ tab: SessionTab) {
        guard canShow(tab) else { return }
        sessionTab = tab
    }

    /// Whether a dialog covers the window, so nothing else can be chosen until it closes.
    private var isShowingDialog: Bool {
        isAddingProject || newSession != nil || keeping != nil || confirming != nil
            || creatingPullRequest != nil
    }

    /// The session outcome the session `reference` names is running now, if any.
    public func runningOutcome(of reference: String) -> SessionOutcome? {
        runningOutcomes[reference]
    }

    /// Why starting the session `reference` names last failed, until an outcome is chosen
    /// for it again.
    public func startProblem(of reference: String) -> String? {
        startProblems[reference]
    }

    /// Whether `outcome` can be chosen for `session` now: the core offers it enabled, none of
    /// the session's outcomes is running, and no dialog is open. The header's buttons and
    /// the Session menu's items follow it alike.
    public func canChoose(_ outcome: SessionOutcome, for session: SessionView) -> Bool {
        !isShowingDialog && runningOutcomes[session.reference] == nil
            && session.offered(outcome).map { $0.disabled == nil } == true
    }

    /// Chooses `outcome` for `session`, as its header button and Session menu item do: Keep
    /// opens the Keep dialog; Stop, Cut and End open their confirmation; Start starts the
    /// session at once. Does nothing when it can't be chosen now.
    public func choose(_ outcome: SessionOutcome, for session: SessionView) {
        guard canChoose(outcome, for: session) else { return }
        let reference = session.reference
        startProblems[reference] = nil
        switch outcome {
        case .keep: keeping = KeepRequest(session: reference)
        case .start: Task { await startSession(reference) }
        case .stop, .cut, .end: confirming = OutcomeRequest(session: reference, outcome: outcome)
        }
    }

    /// Stops the session `reference` names: its agent, processes and session URL.
    public func stopSession(_ reference: String) async throws {
        _ = try await running(.stop, of: reference) { try await $0.stopSession(session: reference) }
    }

    /// Starts the stopped session `reference` names again, but not its agent. Why it failed
    /// is kept as its start problem.
    func startSession(_ reference: String) async {
        startProblems[reference] = nil
        do {
            _ = try await running(.start, of: reference) { try await $0.startSession(session: reference) }
        } catch {
            startProblems[reference] = message(of: error)
        }
    }

    /// What cutting the session `reference` names loses, read without changing anything.
    public func cutLosses(of reference: String) async throws -> LossesView {
        try await runningCore().cutLosses(session: reference)
    }

    /// Cuts the session `reference` names, running its `before_delete` hooks or not as
    /// `beforeDelete` says. A session cut entirely leaves the snapshot, and its confirmation
    /// closes.
    public func cutSession(_ reference: String, beforeDelete: BeforeDelete) async throws -> CutView {
        try await running(.cut, of: reference) {
            try await $0.cutSession(session: reference, beforeDelete: beforeDelete)
        }
    }

    /// Runs `call` with the core as the session `reference` names' `outcome`, so its outcomes
    /// can't be chosen meanwhile, then reads the core again, whether it failed or not.
    private func running<Result: Sendable>(
        _ outcome: SessionOutcome, of reference: String,
        _ call: (any DailiesCoreProtocol) async throws -> Result
    ) async throws -> Result {
        let core = try runningCore()
        runningOutcomes[reference] = outcome
        defer { runningOutcomes[reference] = nil }
        do {
            let result = try await call(core)
            await refresh()
            return result
        } catch {
            await refresh()
            throw error
        }
    }

    /// The Keep check of the session `reference` names, read without changing anything.
    public func keepCheck(of reference: String) async throws -> KeepCheckView {
        try await runningCore().keepCheck(session: reference)
    }

    /// Keeps the session `reference` names with `choices`, then reads the core again: a
    /// kept session leaves the sidebar, and one whose clean-up couldn't finish shows broken.
    public func keep(_ reference: String, choices: KeepChoices) async throws -> KeepOutcomeView {
        let outcome = try await runningCore().keepSession(session: reference, choices: choices)
        await refresh()
        return outcome
    }

    /// The pull request of the session `reference` names, as the core last read it; `nil`
    /// until it has.
    public func pullRequest(of reference: String) -> PullRequestStatusView? {
        pullRequests[reference]
    }

    /// Why reading the pull request of the session `reference` names last failed.
    public func pullRequestProblem(of reference: String) -> String? {
        pullRequestProblems[reference]
    }

    /// Whether the pull request of the session `reference` names is being read now.
    public func isReadingPullRequest(of reference: String) -> Bool {
        readingPullRequests.contains(reference)
    }

    /// Reads the pull request of the session `reference` names from its code host, through
    /// the core, then the sessions again, as the core records it on the session. Does
    /// nothing while it is being read.
    public func readPullRequest(of reference: String) async {
        guard !readingPullRequests.contains(reference) else { return }
        readingPullRequests.insert(reference)
        defer { readingPullRequests.remove(reference) }
        do {
            pullRequests[reference] = try await runningCore().pullRequest(session: reference)
            pullRequestProblems[reference] = nil
            await refresh()
        } catch {
            pullRequestProblems[reference] = message(of: error)
        }
    }

    /// Opens the Create pull request dialog for the session `reference` names, once the
    /// core proposes one for it and no other dialog is open.
    public func openCreatePullRequest(for reference: String) {
        guard !isShowingDialog, pullRequests[reference]?.proposal != nil else { return }
        creatingPullRequest = PullRequestRequest(session: reference)
    }

    /// Creates the pull request of the session `reference` names as `new` says, and keeps
    /// what the core then reads of it.
    public func createPullRequest(in reference: String, new: NewPullRequest) async throws {
        let status = try await runningCore().createPullRequest(session: reference, new: new)
        pullRequests[reference] = status
        pullRequestProblems[reference] = nil
        readChangesAgain(of: reference)
        await refresh()
    }

    /// Asks the agent of the session `reference` names to rebase and resolve the conflicts
    /// merging it has.
    public func askAgentToRebase(_ reference: String) async throws -> RebaseRequestView {
        try await runningCore().askAgentToRebase(session: reference)
    }

    /// Ends the single session `reference` names; the main checkout stays as its agent left
    /// it.
    public func endSession(_ reference: String) async throws {
        _ = try await running(.end, of: reference) { try await $0.endSession(session: reference) }
    }

    /// Shows the session `reference` names, with its Agent tab.
    public func openTerminal(of reference: String) {
        selection = .session(reference)
        sessionTab = .agent
    }

    /// Attaches `listener` to the terminal `kind` of the session `reference` names, its
    /// agent's or its shell's: it gets what the core kept of its output, then the live output.
    public func attachTerminal(
        of reference: String, kind: TerminalKind, listener: TerminalListener
    ) async throws -> TerminalStream {
        let core = try runningCore()
        return try await core.attachTerminal(session: reference, kind: kind, listener: listener)
    }

    /// Starts the shell of the session `reference` names, unless it runs; its terminal
    /// attaches again when the core says it started.
    public func startShell(of reference: String) async throws {
        _ = try await runningCore().startShell(session: reference)
        await refresh()
    }

    /// Ends the running shell of the session `reference` names, if there is one, and starts
    /// a fresh one.
    public func newShell(of reference: String) async throws {
        _ = try await runningCore().newShell(session: reference)
        await refresh()
    }

    /// Starts the agent of `session`; its terminal attaches again when the core says it
    /// started.
    public func startAgent(_ session: SessionView) async throws {
        guard let core else { return }
        _ = try await core.startAgent(session: session.reference)
        await refresh()
    }

    /// Whether Start new conversation can be chosen for `session` (AG-7): the core offers
    /// it, as its agent has launched before and isn't running, and no dialog is open. The
    /// core refuses whatever else keeps the agent from starting, such as a stopped session.
    public func canStartNewConversation(for session: SessionView) -> Bool {
        !isShowingDialog && session.agent?.canStartNewConversation == true
    }

    /// Starts the agent of `session` in a new conversation, which the next Resume agent
    /// resumes. A refusal is kept as the session's new conversation problem until the next
    /// try.
    public func startNewConversation(_ session: SessionView) async {
        let reference = session.reference
        newConversationProblems[reference] = nil
        guard let core else { return }
        do {
            _ = try await core.startNewConversation(session: reference)
        } catch {
            newConversationProblems[reference] = message(of: error)
        }
        await refresh()
    }

    /// Why starting the agent of the session `reference` names in a new conversation last
    /// failed, if it did.
    public func newConversationProblem(of reference: String) -> String? {
        newConversationProblems[reference]
    }

    /// Stops the agent of `session`, leaving its environment running.
    public func stopAgent(_ session: SessionView) async throws {
        guard let core else { return }
        _ = try await core.stopAgent(session: session.reference)
        await refresh()
    }

    /// Everything the Environment tab shows of the session `reference` names. It can hold
    /// credentials: never log it.
    public func environment(of reference: String) async throws -> EnvironmentView {
        try await runningCore().environment(session: reference)
    }

    /// Stops `process` of the session `reference` names, or its whole environment when
    /// `process` is `nil`. Its agent keeps running.
    public func stopEnvironment(of reference: String, process: String? = nil) async throws {
        _ = try await runningCore().stopEnvironment(session: reference, process: process)
        changedEnvironment(of: reference)
    }

    /// Starts `process` of the session `reference` names, or its whole environment when
    /// `process` is `nil`, but never its agent.
    public func startEnvironment(of reference: String, process: String? = nil) async throws {
        _ = try await runningCore().startEnvironment(session: reference, process: process)
        changedEnvironment(of: reference)
    }

    /// Restarts `process` of the session `reference` names, or every process when
    /// `process` is `nil`, even one stopped by hand.
    public func restart(_ reference: String, process: String? = nil) async throws {
        _ = try await runningCore().restart(session: reference, process: process)
        changedEnvironment(of: reference)
    }

    /// The connection URL of the session database of the session `reference` names. It
    /// holds a password: never log it.
    public func databaseURL(of reference: String) async throws -> String {
        try await runningCore().databaseUrl(session: reference)
    }

    /// Attaches `listener` to the logs of `process` of the session `reference` names: it
    /// gets the lines kept so far, then each line as it comes, until the environment stops.
    public func attachLogs(of reference: String, process: String?, listener: LogListener) async throws
        -> LogStream
    {
        try await runningCore().attachLogs(session: reference, process: process, listener: listener)
    }

    /// The view of its changes `session` shows: its branch changes for a worktree session,
    /// until another is chosen; a single session has only its uncommitted changes.
    public func changesKind(of session: SessionView) -> ChangesKind {
        guard session.mode == .worktree else { return .uncommitted }
        return changesKinds[session.reference] ?? .branch
    }

    /// Shows the `kind` view of the changes of `session` from now on, while the app runs.
    public func setChangesKind(_ kind: ChangesKind, of session: SessionView) {
        changesKinds[session.reference] = kind
    }

    /// How many files the view of its changes `session` shows lists, once known.
    public func changeCount(of session: SessionView) -> Int? {
        guard let counts = changeCounts[session.reference] else { return nil }
        return switch changesKind(of: session) {
        case .uncommitted: Int(counts.uncommitted)
        case .branch: counts.branch.map(Int.init)
        }
    }

    /// Reads the file counts of the changes of the session `reference` names, for the
    /// Changes tab's badge, unless they are known. Its events keep them current after.
    public func loadChangeCounts(of reference: String) async {
        guard changeCounts[reference] == nil else { return }
        _ = try? await changes(of: reference, view: .uncommitted)
    }

    /// The `view` of the changes of the session `reference` names, keeping its counts.
    public func changes(of reference: String, view: ChangesKind) async throws -> ChangesView {
        let changes = try await runningCore().changes(session: reference, view: view)
        if changes.problem == nil || changes.view == .branch {
            changeCounts[reference] = ChangeCounts(
                uncommitted: changes.uncommittedCount, branch: changes.branchCount)
        }
        return changes
    }

    /// The diff of `path`, a file the `view` of the changes of the session `reference`
    /// names lists.
    public func fileDiff(of reference: String, view: ChangesKind, path: String) async throws -> DiffView {
        try await runningCore().fileDiff(session: reference, view: view, path: path)
    }

    /// Stages `paths` of the uncommitted changes of the session `reference` names, or all
    /// of them when `paths` is `nil`.
    public func stage(in reference: String, paths: [String]?) async throws {
        try await runningCore().stage(session: reference, paths: paths)
        readChangesAgain(of: reference)
    }

    /// Takes `paths` of the uncommitted changes of the session `reference` names, or all of
    /// them when `paths` is `nil`, out of the index.
    public func unstage(in reference: String, paths: [String]?) async throws {
        try await runningCore().unstage(session: reference, paths: paths)
        readChangesAgain(of: reference)
    }

    /// Returns `paths` of the uncommitted changes of the session `reference` names to their
    /// last commit, which can't be undone.
    public func discard(in reference: String, paths: [String]) async throws {
        try await runningCore().discard(session: reference, paths: paths)
        readChangesAgain(of: reference)
    }

    /// Commits what is staged in the checkout of the session `reference` names.
    public func commit(in reference: String, message: String) async throws -> CommittedView {
        let committed = try await runningCore().commit(session: reference, message: message)
        readChangesAgain(of: reference)
        return committed
    }

    /// Commits what is staged in the checkout of the session `reference` names, then pushes
    /// its branch. A push that fails after the commit went in is the result's `pushFailure`.
    public func commitAndPush(in reference: String, message: String) async throws -> CommittedView {
        let committed = try await runningCore().commitAndPush(session: reference, message: message)
        readChangesAgain(of: reference)
        if committed.pushed != nil { await readPullRequestAfterPush(of: reference) }
        return committed
    }

    /// Pushes the branch of the session `reference` names (RV-8).
    public func push(in reference: String) async throws -> PushedView {
        let pushed = try await runningCore().push(session: reference)
        readChangesAgain(of: reference)
        await readPullRequestAfterPush(of: reference)
        return pushed
    }

    /// Reads the pull request of the session `reference` names again after Dailies pushed
    /// its branch (RV-5), in a `pull-request` project, as its last read said.
    private func readPullRequestAfterPush(of reference: String) async {
        guard pullRequests[reference]?.landing == .pullRequest else { return }
        await readPullRequest(of: reference)
    }

    /// An action changed the changes of `reference`: read them again now, rather than wait
    /// for the watcher's event.
    private func readChangesAgain(of reference: String) {
        changesRevisions[reference, default: 0] += 1
    }

    /// The core answered a call that changed the environment of `reference`: read it again
    /// now, rather than wait for the events to say so.
    private func changedEnvironment(of reference: String) {
        environmentRevisions[reference, default: 0] += 1
        scheduleRefresh()
    }

    /// The core, or why there is none to call.
    func runningCore() throws -> any DailiesCoreProtocol {
        guard let core else { throw CoreError.Api(kind: .failed, message: "the Dailies host isn't running") }
        return core
    }

    /// The projects, as the sidebar and Home show them; none until the host runs.
    public var projects: [ProjectOverviewView] {
        if case .running(let snapshot) = state { snapshot.overview.projects } else { [] }
    }

    /// Opens the New session dialog with `project` preselected, or the first project. Does
    /// nothing until there is a project.
    public func openNewSession(project: String? = nil) {
        guard !projects.isEmpty else { return }
        newSession = NewSessionRequest(project: project)
    }

    /// A session preview of `project`: what the New session dialog shows for `mode`,
    /// `branch` and `choices`. Creates, stores and writes nothing.
    public func previewSession(
        project: String, mode: String?, branch: String, choices: SessionChoices
    ) async throws -> SessionPreviewView {
        let core = try runningCore()
        return try await core.previewSession(project: project, mode: mode, branch: branch, choices: choices)
    }

    /// Creates a worktree session and selects it once it is recorded, `creating`; its setup
    /// goes on in the core, and how it ends shows on the session.
    public func createSession(project: String, branch: String, choices: SessionChoices) async throws {
        let core = try runningCore()
        let session = try await core.createSessionWithoutWaiting(
            project: project, branch: branch, choices: choices)
        await show(session)
    }

    /// Creates a single session, whose agent starts in the main checkout at once, and selects
    /// it. `acknowledgeActive` says the user knows another single session is active (SE-5).
    public func createSingleSession(
        project: String, agent: String, firstPrompt: String?, acknowledgeActive: Bool
    ) async throws {
        let core = try runningCore()
        let session = try await core.createSingleSession(
            project: project, agent: agent, firstPrompt: firstPrompt,
            acknowledgeActive: acknowledgeActive)
        await show(session)
    }

    /// Reads the core, so the snapshot has `session`, then shows its Agent tab.
    private func show(_ session: SessionView) async {
        await refresh()
        openTerminal(of: session.reference)
    }

    /// A project preview of the folder at `path` with `choices`. Stores and writes nothing.
    public func previewProject(path: String, choices: ProjectChoices) async throws -> ProjectPreviewView {
        let core = try runningCore()
        return try await core.previewProject(path: path, choices: choices)
    }

    /// Adds the project; the sidebar and Home show it when the core says it was added.
    /// Notes once that a `.dailies.toml` Dailies wrote isn't committed.
    public func addProject(path: String, choices: ProjectChoices) async throws {
        let core = try runningCore()
        let added = try await core.addProject(path: path, choices: choices)
        if added.writtenFile != nil, let note = added.note { addedNote = note }
    }

    /// Opens Remove Project…'s alert for `project`: it confirms the removal, or names the
    /// sessions to keep, cut or end first.
    public func askToRemoveProject(_ project: String) {
        guard case .running(let snapshot) = state, let found = snapshot.project(project) else { return }
        removingProject = ProjectRemovalRequest(
            project: project, path: found.mainCheckout.path, sessions: found.sessions.map(\.name))
    }

    /// Removes `project` from Dailies; its main checkout stays on disk. The sidebar and Home
    /// drop it once the core says it was removed.
    public func removeProject(_ project: String) async {
        removingProject = nil
        do {
            _ = try await runningCore().removeProject(project: project)
            await refresh()
        } catch {
            removeProblem = message(of: error)
        }
    }

    /// Reads the overview and the sessions again. Calls that come while it reads make it
    /// read once more.
    public func refresh() async {
        guard let core, case .running = state else { return }
        if isRefreshing {
            refreshAgain = true
            return
        }
        isRefreshing = true
        defer { isRefreshing = false }
        repeat {
            refreshAgain = false
            do {
                let snapshot = try await read(core)
                guard case .running(let previous) = state else { return }
                state = .running(snapshot)
                // Only a session that is gone: one just created may be newer than this read.
                if case .session(let reference) = selection, snapshot.session(reference) == nil,
                    previous.session(reference) != nil
                {
                    selection = .home
                }
                // Stopped from the CLI, or cut: there is nothing left to confirm. A session
                // partly cut still offers Cut, so its result stays.
                if let request = confirming, snapshot.session(request.session)?.offered(request.outcome) == nil {
                    confirming = nil
                }
            } catch {
                NSLog("Dailies: could not read the overview: %@", String(describing: error))
            }
        } while refreshAgain
    }

    private func read(_ core: any DailiesCoreProtocol) async throws -> Snapshot {
        async let overview = core.overview()
        async let sessions = core.sessions()
        return try await Snapshot(overview: overview, sessions: sessions)
    }

    /// What quitting the host stops.
    public func quitStops() async throws -> QuitView {
        guard let core else { return QuitView(sessions: []) }
        return try await core.quitStops()
    }

    /// Stops listening and hands over the host for the caller to shut down. Detach the agent
    /// terminals first.
    public func stop() -> DailiesHost? {
        subscription?.cancel()
        subscription = nil
        core = nil
        defer { host = nil }
        return host
    }
}

extension EventView {
    /// The session whose environment the event changed: one of its processes, its status
    /// or one of its setup steps.
    var changedEnvironment: String? {
        switch self {
        case .sessionCreated(let session), .sessionStatusChanged(let session, _),
            .processStarted(let session, _, _), .processCrashed(let session, _, _, _, _),
            .processGaveUp(let session, _, _), .processStopped(let session, _, _),
            .setupStepStarted(let session, _, _, _), .setupStepFinished(let session, _, _, _, _),
            .setupStepFailed(let session, _, _, _):
            session
        case .projectAdded, .mainCheckoutUrlChanged, .projectRemoved, .sessionCut, .sessionKept, .sessionEnded, .agentStarted,
            .agentExited, .agentStateChanged, .shellStarted, .shellExited, .changesUpdated:
            nil
        }
    }
}

/// Logs the host's events, and calls `handle` with each.
final class EventForwarder: EventListener {
    private let handle: @Sendable (EventView) -> Void

    init(handle: @escaping @Sendable (EventView) -> Void) {
        self.handle = handle
    }

    func onEvent(event: EventView) {
        // A setup step's detail is safe to log, and the event says nothing more.
        NSLog("Dailies event: %@", String(describing: event))
        handle(event)
    }
}

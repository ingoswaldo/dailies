#if DEBUG
import DailiesBindings
import DailiesModel

/// Self-contained data for the `#Preview`s: a project with a running and a waiting session.
/// No host, no core.
enum PreviewData {
    static let running = SessionRowView(
        session: "shop/checkout-v2", name: "checkout-v2", mode: "worktree", agent: "Claude Code",
        detail: "Claude Code", url: "https://checkout-v2.shop.localhost",
        state: RowStateView(label: "Working", colour: .blue, guess: false))

    static let waiting = SessionRowView(
        session: "shop/fix-cart", name: "fix-cart", mode: "worktree", agent: "Codex",
        detail: "Codex", url: "https://fix-cart.shop.localhost",
        state: RowStateView(label: "Needs input", colour: .amber, guess: false))

    static let mainCheckout = MainCheckoutView(
        path: "/Users/me/Code/shop", branch: "main", problem: nil, url: "https://shop.test", label: "main")

    static let project = ProjectOverviewView(
        name: "shop", preset: "laravel", mainCheckout: mainCheckout, sessions: [running, waiting])

    static let overview = OverviewView(
        projects: [project],
        needingInput: [
            NeedsInputView(
                session: "shop/fix-cart", project: "shop", name: "fix-cart", agent: "Codex", guess: false,
                message: "Codex is asking whether to run the migrations")
        ])

    static let session = SessionView(
        project: "shop", slug: "checkout-v2", name: "checkout-v2", mode: .worktree, branch: "checkout-v2",
        baseBranch: "main", worktree: "~/.dailies/worktrees/shop/checkout-v2", mainCheckout: nil,
        status: .running, problem: nil, url: "https://checkout-v2.shop.localhost", processes: [], owned: [],
        agent: SessionAgentView(
            key: "claude", name: "Claude Code", run: .running(pid: 4242),
            state: SourcedStateView(state: .working, source: .hooks)))

    static var failedSession: SessionView {
        var session = session
        session.status = .failed
        session.problem = "composer install exited with code 1"
        session.agent?.run = .notStarted
        return session
    }

    static let snapshot = Snapshot(overview: overview, sessions: [session])

    @MainActor static func model() -> HostModel { HostModel(previewing: snapshot) }
}
#endif

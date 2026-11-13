#if DEBUG
import DailiesBindings
import DailiesModel

/// Self-contained data for the `#Preview`s: a project with a running and a waiting worktree
/// session, and a single session. No host, no core.
enum PreviewData {
    static let running = SessionRowView(
        session: "shop/checkout-v2", name: "checkout-v2", mode: "worktree", agent: "Claude Code",
        detail: "Claude Code", url: "https://checkout-v2.shop.localhost",
        state: RowStateView(label: "Working", colour: .blue, guess: false))

    static let waiting = SessionRowView(
        session: "shop/fix-cart", name: "fix-cart", mode: "worktree", agent: "Codex",
        detail: "Codex", url: "https://fix-cart.shop.localhost",
        state: RowStateView(label: "Needs input", colour: .amber, guess: false))

    static let single = SessionRowView(
        session: "shop/claude-code-on-main", name: "Claude Code on main", mode: "single", agent: "Claude Code",
        detail: "Claude Code · in the main checkout", url: nil,
        state: RowStateView(label: "Done", colour: .green, guess: false))

    static let mainCheckout = MainCheckoutView(
        path: "/Users/me/Code/shop", branch: "main", problem: nil, url: "https://shop.test", label: "shop.test")

    static let project = ProjectOverviewView(
        name: "shop", preset: "laravel", database: "MySQL on Sail", processSource: "php artisan dev",
        mainCheckout: mainCheckout, sessions: [running, waiting, single])

    /// What a project preview of a Laravel 13 folder on Sail finds.
    static let findings = [
        FindingView(label: "Laravel 13", evidence: "artisan · composer.lock → laravel stack preset"),
        FindingView(label: "MySQL on Sail", evidence: ".env DB_HOST=mysql → 127.0.0.1:3306"),
        FindingView(label: "Processes", evidence: "php artisan dev:list --json"),
        FindingView(
            label: "Dependencies", evidence: "composer.lock → vendor · package-lock.json → node_modules"),
    ]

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
        status: .running, problem: nil, url: "https://checkout-v2.shop.localhost",
        processes: [
            ProcessView(name: "server", port: 41231, running: true, pid: 501),
            ProcessView(name: "vite", port: 41232, running: true, pid: 502),
            ProcessView(name: "queue", port: 41233, running: false, pid: nil),
        ],
        owned: [OwnedView(kind: "database", name: "/Users/me/.dailies/databases/shop/checkout-v2.sqlite")],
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

    static let singleSession = SessionView(
        project: "shop", slug: "claude-code-on-main", name: "Claude Code on main", mode: .single, branch: "main",
        baseBranch: nil, worktree: nil, mainCheckout: mainCheckout.path, status: nil, problem: nil, url: nil,
        processes: [], owned: [],
        agent: SessionAgentView(
            key: "claude", name: "Claude Code", run: .running(pid: 4343),
            state: SourcedStateView(state: .done, source: .hooks)))

    static let snapshot = Snapshot(overview: overview, sessions: [session, singleSession])

    @MainActor static func model() -> HostModel { HostModel(previewing: snapshot) }
}
#endif

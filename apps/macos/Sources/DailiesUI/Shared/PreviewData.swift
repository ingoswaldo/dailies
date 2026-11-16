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
            server, vite, queue,
        ],
        owned: [OwnedView(kind: "database", name: "/Users/me/.dailies/databases/shop/checkout-v2.sqlite")],
        agent: SessionAgentView(
            key: "claude", name: "Claude Code", run: .running(pid: 4242),
            state: SourcedStateView(state: .working, source: .hooks)))

    static let server = ProcessView(
        name: "server", port: 41231, command: "php -S 127.0.0.1:41231 -t public vendor/laravel/framework/src/Illuminate/Foundation/resources/server.php",
        state: .running, pid: 501)
    static let vite = ProcessView(
        name: "vite", port: 41232, command: "npm run dev -- --host 127.0.0.1 --port 41232 --strictPort",
        state: .running, pid: 502)
    static let queue = ProcessView(
        name: "queue", port: 41233, command: "php artisan queue:listen --tries=1",
        state: .crashed(
            status: "exit status: 1", crashes: 2, restartInMs: 4_000,
            lastLine: "Connection refused [tcp://127.0.0.1:6379]"),
        pid: nil)

    /// The Environment tab of `session`, as screen 04 shows it.
    static let environment = EnvironmentView(
        session: "shop/checkout-v2", status: .running, problem: nil, preset: "laravel",
        configFiles: [".dailies.toml"], processSource: "php artisan dev", readyInMs: 21_400,
        processes: [server, vite, queue], runningProcesses: 2, canStop: true, canStart: false,
        routedProcess: "server",
        database: DatabaseView(
            engine: .mysql, name: "shop_checkout_v2", server: "127.0.0.1:3306", mode: .clone, source: "shop",
            after: "php artisan migrate --force", isOwned: true, hasConnectionUrl: true),
        env: EnvValuesView(
            file: ".env",
            values: [
                EnvValueView(
                    key: "APP_URL", session: "https://checkout-v2.shop.localhost:7443",
                    mainCheckout: "https://shop.test"),
                EnvValueView(key: "DB_DATABASE", session: "shop_checkout_v2", mainCheckout: "shop"),
                EnvValueView(
                    key: "SESSION_DOMAIN", session: "checkout-v2.shop.localhost", mainCheckout: "shop.test"),
                EnvValueView(key: "SERVER_PORT", session: "41231", mainCheckout: nil),
            ]),
        setupSteps: [
            SetupStepView(
                position: 0, label: "Created worktree and branch",
                detail: "~/.dailies/worktrees/shop/checkout-v2 from main", durationMs: 412, outcome: .done),
            SetupStepView(
                position: 1, label: "Copied and linked files", detail: ".env copied · storage/app/public linked",
                durationMs: 38, outcome: .done),
            SetupStepView(
                position: 2, label: "Reused vendor/ and node_modules/",
                detail: "vendor/ copy-on-write clone, then composer run-script post-autoload-dump · node_modules/ copy-on-write clone",
                durationMs: 3_120, outcome: .done),
            SetupStepView(
                position: 3, label: "Cloned database", detail: "shop → shop_checkout_v2", durationMs: 2_450,
                outcome: .done),
            SetupStepView(
                position: 4, label: "Rewrote .env", detail: "5 keys for this session", durationMs: 4, outcome: .done),
            SetupStepView(
                position: 5, label: "Ran [database] after", detail: "php artisan migrate --force", durationMs: 6_200,
                outcome: .done),
            SetupStepView(
                position: 6, label: "Ran after_create hooks", detail: "php artisan storage:link", durationMs: 610,
                outcome: .done),
            SetupStepView(
                position: 7, label: "Started 3 processes and the session URL",
                detail: "checkout-v2.shop.localhost:7443", durationMs: 8_100, outcome: .done),
        ])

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

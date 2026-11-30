#if DEBUG
import DailiesBindings
import DailiesModel

/// Self-contained data for the `#Preview`s: a project with a running and a waiting worktree
/// session, and a single session. No host, no core.
enum PreviewData {
    static let running = SessionRowView(
        session: "shop/checkout-v2", name: "checkout-v2", mode: "worktree", agent: "Claude Code",
        detail: "Claude Code", url: "https://checkout-v2.shop.localhost",
        state: RowStateView(label: "Working", colour: .blue, guess: false), isPullRequestMerged: false)

    static let waiting = SessionRowView(
        session: "shop/fix-cart", name: "fix-cart", mode: "worktree", agent: "Codex",
        detail: "Codex", url: "https://fix-cart.shop.localhost",
        state: RowStateView(label: "Needs input", colour: .amber, guess: false), isPullRequestMerged: true)

    static let single = SessionRowView(
        session: "shop/claude-code-on-main", name: "Claude Code on main", mode: "single", agent: "Claude Code",
        detail: "Claude Code · in the main checkout", url: nil,
        state: RowStateView(label: "Done", colour: .green, guess: false), isPullRequestMerged: false)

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
            state: SourcedStateView(state: .working, source: .hooks), resumes: true,
            canStartNewConversation: false),
        shell: .running(pid: 4244), isMerged: false, outcomes: offering(.keep, .stop, .cut),
        pullRequest: pullRequest)

    /// `session`'s pull request, which its agent opened.
    static let pullRequest = PullRequestView(
        number: 128, state: .open, url: "https://github.com/acme/shop/pull/128")

    /// Each of `outcomes`, enabled, as the core offers them.
    static func offering(_ outcomes: SessionOutcome...) -> [OfferedOutcome] {
        outcomes.map { OfferedOutcome(outcome: $0, disabled: nil) }
    }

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
        session.outcomes = offering(.cut)
        return session
    }

    static let singleSession = SessionView(
        project: "shop", slug: "claude-code-on-main", name: "Claude Code on main", mode: .single, branch: "main",
        baseBranch: nil, worktree: nil, mainCheckout: mainCheckout.path, status: nil, problem: nil, url: nil,
        processes: [], owned: [],
        agent: SessionAgentView(
            key: "claude", name: "Claude Code", run: .running(pid: 4343),
            state: SourcedStateView(state: .done, source: .hooks), resumes: true,
            canStartNewConversation: false),
        shell: .running(pid: 4344), isMerged: false, outcomes: offering(.end), pullRequest: nil)

    /// A changed file of `session`, as the Changes tab lists it.
    static func changed(
        _ path: String, _ kind: FileKind, _ letter: String, _ added: UInt32, _ removed: UInt32,
        _ staging: StagingState? = nil
    ) -> ChangedFileView {
        ChangedFileView(
            path: path, oldPath: nil, kind: kind, letter: letter, added: added, removed: removed, binary: false,
            staging: staging, discard: staging.map { _ in "\(path) goes back to how it was last committed" })
    }

    /// What pushing `session`'s branch sends: two commits its upstream on `origin` lacks.
    static let push = PushView(branch: "checkout-v2", remote: "origin", commits: 2, hasUpstream: true, refused: nil)

    /// A push Dailies refuses: the repository has no remote.
    static let refusedPush = PushView(
        branch: "checkout-v2", remote: nil, commits: 2, hasUpstream: false,
        refused: "the repository has no remote to push to: add one with `git remote add`")

    /// The branch changes of `session`, as screen 03 shows them.
    static let changes = ChangesView(
        session: "shop/checkout-v2", view: .branch, baseBranch: "main",
        files: [
            changed("app/Http/Controllers/CheckoutController.php", .modified, "M", 42, 8),
            changed("app/Models/Order.php", .modified, "M", 6, 1),
            changed("database/migrations/2026_11_02_add_payment_intent_to_orders.php", .added, "A", 28, 0),
            changed("resources/js/Pages/Checkout.vue", .modified, "M", 96, 41),
            changed("resources/js/Components/PaymentElement.vue", .added, "A", 118, 0),
            changed("routes/web.php", .modified, "M", 3, 0),
            ChangedFileView(
                path: "public/images/stripe.png", oldPath: nil, kind: .untracked, letter: "U", added: nil,
                removed: nil, binary: true, staging: nil, discard: nil),
        ],
        added: 293, removed: 50, uncommittedCount: 4, branchCount: 7, stagedCount: 0,
        commits: [
            BranchCommitView(
                id: "a1c4e9f", subject: "Add payment_intent_id to orders", author: "Claude Code",
                time: 1_794_830_000),
            BranchCommitView(
                id: "7d02b3a", subject: "Create PaymentIntent on checkout behind feature flag",
                author: "Claude Code", time: 1_794_829_600),
        ],
        live: true, problem: nil,
        push: push)

    /// The uncommitted changes of `session`, one staged and one partly.
    static let uncommittedChanges = ChangesView(
        session: "shop/checkout-v2", view: .uncommitted, baseBranch: "main",
        files: [
            changed("app/Http/Controllers/CheckoutController.php", .modified, "M", 12, 3, .partly),
            changed("app/Models/Order.php", .modified, "M", 6, 1, .staged),
            changed("resources/js/Components/PaymentElement.vue", .untracked, "U", 118, 0, .unstaged),
            changed("routes/old.php", .deleted, "D", 0, 14, .unstaged),
        ],
        added: 136, removed: 18, uncommittedCount: 4, branchCount: 7, stagedCount: 2, commits: [], live: true,
        problem: nil,
        push: push)

    private static func line(_ kind: DiffLineKind, _ text: String, _ old: UInt32?, _ new: UInt32?) -> DiffLineView {
        DiffLineView(kind: kind, text: text, old: old, new: new, noNewline: false)
    }

    /// The diff of `CheckoutController.php`, as screen 03 shows it.
    static let diff = DiffView(
        session: "shop/checkout-v2", view: .branch, file: changes.files[0],
        hunks: [
            HunkView(
                header: "@@ -28,6 +28,12 @@ class CheckoutController extends Controller",
                lines: [
                    line(.context, "    public function store(CheckoutRequest $request): RedirectResponse", 28, 28),
                    line(.context, "    {", 29, 29),
                    line(.context, "        $order = $this->orders->createFromCart($request->user()->cart);", 30, 30),
                    line(.removed, "        $charge = $this->legacyGateway->charge($order, $request->card());", 31, nil),
                    line(.removed, "        return redirect()->route('orders.show', $order);", 32, nil),
                    line(.added, "        if (Feature::active('legacy-card-form')) {", nil, 31),
                    line(.added, "            $charge = $this->legacyGateway->charge($order, $request->card());", nil, 32),
                    line(.added, "            return redirect()->route('orders.show', $order);", nil, 33),
                    line(.added, "        }", nil, 34),
                    line(.added, "", nil, 35),
                    line(.added, "        $intent = $this->stripe->paymentIntents->create([", nil, 36),
                    line(.context, "    }", 33, 37),
                ],
                split: [
                    SplitRowView(left: 0, right: 0), SplitRowView(left: 1, right: 1), SplitRowView(left: 2, right: 2),
                    SplitRowView(left: 3, right: 5), SplitRowView(left: 4, right: 6), SplitRowView(left: nil, right: 7),
                    SplitRowView(left: nil, right: 8), SplitRowView(left: nil, right: 9),
                    SplitRowView(left: nil, right: 10), SplitRowView(left: 11, right: 11),
                ])
        ],
        binary: false, truncated: false)

    static let keepCleanup = [
        CleanupItemView(
            kind: "processes", name: "checkout-v2.shop.localhost:7443", isTicked: true, isRequired: true,
            requires: []),
        CleanupItemView(kind: "database", name: "shop_checkout_v2", isTicked: true, isRequired: false, requires: []),
        CleanupItemView(
            kind: "worktree", name: "/Users/me/.dailies/worktrees/shop/checkout-v2", isTicked: true,
            isRequired: false, requires: []),
        CleanupItemView(kind: "branch", name: "checkout-v2", isTicked: true, isRequired: false, requires: ["worktree"]),
    ]

    /// The Keep check of `session` with a clean main checkout on `main`, as screen 09 shows it.
    static let keepCheck = KeepCheckView(
        session: "shop/checkout-v2", branch: "checkout-v2", baseBranch: "main", commits: 3, files: 12, added: 348,
        removed: 91, uncommitted: ["app/Http/Controllers/CheckoutController.php", "routes/web.php", "a.txt", "b.txt"],
        mainCheckout: "/Users/me/Code/shop", place: .mainCheckout,
        preconditions: [
            PreconditionView(
                kind: .onBaseBranch, isPassed: true, instead: nil, isDetached: false, files: [], sessions: []),
            PreconditionView(
                kind: .noUncommittedChanges, isPassed: true, instead: nil, isDetached: false, files: [], sessions: []),
            PreconditionView(
                kind: .noActiveSingleSession, isPassed: true, instead: nil, isDetached: false, files: [],
                sessions: []),
        ],
        blocked: nil, isNothingToMerge: false, isMerged: false, cleanup: keepCleanup,
        squashMessage: "checkout-v2\n\n- Add the Payment Element\n- Wire it to checkout\n- Fix the total",
        mainDatabase: "shop", canKeep: true, landing: .merge, pullRequest: nil, confirmMerged: nil)

    /// The Keep check of `session` in a `pull-request` project, its pull request merged.
    static let landedKeepCheck = KeepCheckView(
        session: "shop/checkout-v2", branch: "checkout-v2", baseBranch: "main", commits: 3, files: 12, added: 348,
        removed: 91, uncommitted: [], mainCheckout: "/Users/me/Code/shop", place: nil, preconditions: [],
        blocked: nil, isNothingToMerge: false, isMerged: false, cleanup: keepCleanup, squashMessage: "checkout-v2",
        mainDatabase: "shop", canKeep: true, landing: .pullRequest,
        pullRequest: PullRequestView(number: 128, state: .merged, url: "https://github.com/acme/shop/pull/128"),
        confirmMerged: nil)

    /// The Keep check of `session` in a `pull-request` project whose code host can't be
    /// asked.
    static let unconfirmedKeepCheck = KeepCheckView(
        session: "shop/checkout-v2", branch: "checkout-v2", baseBranch: "main", commits: 3, files: 12, added: 348,
        removed: 91, uncommitted: [], mainCheckout: "/Users/me/Code/shop", place: nil, preconditions: [],
        blocked: nil, isNothingToMerge: false, isMerged: false, cleanup: keepCleanup, squashMessage: "checkout-v2",
        mainDatabase: "shop", canKeep: true, landing: .pullRequest, pullRequest: nil,
        confirmMerged:
            "neither gh nor glab is logged in to the remote's code host, so Dailies can't see whether the branch was merged"
    )

    /// The Keep check with the main checkout on another branch, dirty, and a single session
    /// active, as screen 10 shows it.
    static let refusedKeepCheck = KeepCheckView(
        session: "shop/checkout-v2", branch: "checkout-v2", baseBranch: "main", commits: 3, files: 12, added: 348,
        removed: 91, uncommitted: [], mainCheckout: "/Users/me/Code/shop", place: .mainCheckout,
        preconditions: [
            PreconditionView(
                kind: .onBaseBranch, isPassed: false, instead: "fix-typo", isDetached: false, files: [],
                sessions: []),
            PreconditionView(
                kind: .noUncommittedChanges, isPassed: false, instead: nil, isDetached: false,
                files: ["routes/web.php", ".env.example"], sessions: []),
            PreconditionView(
                kind: .noActiveSingleSession, isPassed: false, instead: nil, isDetached: false, files: [],
                sessions: [
                    ActiveSingleView(
                        session: "shop/claude-code-on-main", name: "Claude Code on main", agent: "Claude Code",
                        isAgentRunning: true)
                ]),
        ],
        blocked: nil, isNothingToMerge: false, isMerged: false, cleanup: keepCleanup, squashMessage: "checkout-v2",
        mainDatabase: "shop", canKeep: false, landing: .merge, pullRequest: nil, confirmMerged: nil)

    static let keepConflict = KeepConflictView(
        session: "shop/checkout-v2", baseBranch: "main", files: ["app/Models/Order.php"],
        rebaseRequest:
            "Rebase this branch onto `main` and resolve the conflicts in `app/Models/Order.php`. Commit when done.",
        canAskAgent: false)

    /// What keeping `session` did, as screen 11 shows it.
    static let kept = KeptView(
        session: "shop/checkout-v2", branch: "checkout-v2", baseBranch: "main", strategy: "squash",
        commit: "c3f81d2",
        removed: [
            OwnedView(kind: "route", name: "checkout-v2.shop.localhost"),
            OwnedView(kind: "database", name: "mysql://127.0.0.1:3306/shop_checkout_v2"),
            OwnedView(kind: "worktree", name: "/Users/me/.dailies/worktrees/shop/checkout-v2"),
            OwnedView(kind: "branch", name: "checkout-v2"),
        ],
        leftBehind: [], failed: [],
        reminder: ReminderView(
            general:
                "Your main checkout may need a migration or an install. Dailies doesn't run anything there; run these yourself where you run the app.",
            commands: [
                ReminderCommandView(
                    command: "php artisan migrate", reason: "Adds 2026_11_02_140211_add_payment_intent_to_orders"),
                ReminderCommandView(command: "composer install", reason: "composer.lock changed"),
                ReminderCommandView(command: "npm ci", reason: "package-lock.json changed"),
            ]),
        pullRequest: nil)

    /// What cutting `session` loses: its session URL, its MySQL database, its worktree with
    /// an uncommitted file, and its branch with a commit neither `main` nor a remote branch
    /// has; the branch pushed to `origin` stays.
    static let cutLosses = LossesView(
        session: "shop/checkout-v2",
        losses: [
            .sessionUrl(url: "https://checkout-v2.shop.localhost:7443"),
            .database(engine: .mysql, name: "shop_checkout_v2", server: "127.0.0.1:3306"),
            .worktree(
                path: "/Users/me/.dailies/worktrees/shop/checkout-v2",
                uncommitted: .listed(items: ["app/Http/Controllers/CheckoutController.php"])),
            .branch(
                name: "checkout-v2", baseBranch: "main",
                lost: .listed(items: [CommitView(id: "a1b2c3d", subject: "Add the one-page checkout")]),
                pushed: ["origin/checkout-v2"]),
        ],
        keptBranch: nil)

    /// A cut whose worktree folder couldn't be removed.
    static let partlyCut = CutView(
        session: "shop/checkout-v2",
        removed: [
            OwnedView(kind: "route", name: "checkout-v2.shop.localhost"),
            OwnedView(kind: "database", name: "shop_checkout_v2"),
        ],
        left: [
            LeftView(
                resource: OwnedView(kind: "worktree", name: "/Users/me/.dailies/worktrees/shop/checkout-v2"),
                problem: "could not remove the worktree: Permission denied (os error 13)"),
            LeftView(
                resource: OwnedView(kind: "branch", name: "checkout-v2"),
                problem: "the worktree that has it checked out is still there"),
        ],
        keptBranch: nil)

    static let snapshot = Snapshot(overview: overview, sessions: [session, singleSession])

    /// The built-in agents, two found on `PATH`, then a custom one.
    static let agents = [
        AgentView(
            key: "claude-code", name: "Claude Code", command: "claude", arguments: [], prompt: .positional,
            resume: .exact(startFlag: "--session-id", resumeFlag: "--resume"), builtIn: true,
            found: "/Users/me/.local/bin/claude"),
        AgentView(
            key: "codex", name: "Codex", command: "codex", arguments: [], prompt: .positional,
            resume: .reported(resumeFlag: "resume", withoutId: ["resume"]), builtIn: true,
            found: "/opt/homebrew/bin/codex"),
        AgentView(
            key: "gemini-cli", name: "Gemini CLI", command: "gemini", arguments: [], prompt: .flag(flag: "-i"),
            resume: .exact(startFlag: "--session-id", resumeFlag: "--resume"), builtIn: true, found: nil),
        AgentView(
            key: "opencode", name: "OpenCode", command: "opencode", arguments: [], prompt: .flag(flag: "--prompt"),
            resume: .exact(startFlag: "--session", resumeFlag: "--session"), builtIn: true, found: nil),
        aider,
    ]

    /// A custom agent with arguments and a flag prompt argument.
    static let aider = AgentView(
        key: "aider", name: "Aider", command: "aider", arguments: ["--model", "sonnet", "--no-auto-commits"],
        prompt: .flag(flag: "--message"), resume: .latest(arguments: ["--restore-chat-history"]), builtIn: false,
        found: "/opt/homebrew/bin/aider")

    @MainActor static func model(
        agents: AgentList = .loading, domains: DomainsLoad = .loading, knownApps: KnownAppsLoad = .loading
    ) -> HostModel {
        HostModel(previewing: snapshot, agents: agents, domains: domains, knownApps: knownApps)
    }

    /// Settings › Browser and General: Firefox chosen, Arc chosen once but no longer found,
    /// and PhpStorm the editor First detected opens in.
    static let knownApps = KnownApps(
        settings: DailiesBindings.SettingsView(
            browser: KnownAppView(key: "firefox", name: "Firefox"), editor: nil,
            firstDetectedEditor: KnownAppView(key: "phpstorm", name: "PhpStorm"), sessionUrlPort: 7443,
            proxyPort: 7443, cleanUrls: false, resolverPort: 7053),
        browsers: [
            BrowserView(key: "chrome", name: "Google Chrome", detected: true, chosen: false, needsCleanUrls: false),
            BrowserView(key: "firefox", name: "Firefox", detected: true, chosen: true, needsCleanUrls: false),
            BrowserView(key: "safari", name: "Safari", detected: true, chosen: false, needsCleanUrls: true),
            BrowserView(key: "arc", name: "Arc", detected: false, chosen: false, needsCleanUrls: false),
        ],
        editors: [
            EditorView(key: "vscode", name: "VS Code", detected: false, chosen: false),
            EditorView(key: "phpstorm", name: "PhpStorm", detected: true, chosen: false),
            EditorView(key: "zed", name: "Zed", detected: true, chosen: false),
        ])

    /// Settings › Domains & HTTPS on the default port, with clean URLs off, or on while their
    /// background item is turned off.
    static func domains(cleanUrlsOn: Bool) -> Domains {
        Domains(
            settings: DailiesBindings.SettingsView(
                browser: nil, editor: nil, firstDetectedEditor: nil, sessionUrlPort: 7443, proxyPort: 7443,
                cleanUrls: cleanUrlsOn, resolverPort: 7053),
            cleanUrls: CleanUrlsView(
                on: cleanUrlsOn, port443: cleanUrlsOn ? .nothing : .unchecked, takePort443: true,
                resolves: cleanUrlsOn, resolverPort: cleanUrlsOn ? 7053 : nil, installCommand: nil,
                removeCommand: nil,
                problem: cleanUrlsOn
                    ? "Nothing answers on port 443, so session URLs keep port 7443: Dailies' background item "
                        + "is off in System Settings › General › Login Items & Extensions. Set up clean URLs "
                        + "again, or turn them off."
                    : nil,
                urlPattern: "https://<session>.<project>.localhost:7443",
                exampleUrl: "https://feature-x.shop.localhost"),
            authority: CertificateAuthorityView(certificate: "/Users/me/.dailies/ca/ca.crt", trusted: true))
    }
}
#endif

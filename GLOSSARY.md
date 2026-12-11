# Dailies

Dailies turns every coding-agent session into a running copy of a full-stack web app, which you open in your own browser, judge, and keep or cut.

## Language

### The host

**Host**:
The one process that runs Dailies: the Dailies app (macOS or Linux), or `dailies serve` in a terminal. It runs every session's environment, and every other `dailies` command talks to it. Quitting it stops every environment, and fails any setup still running; the app asks first, except when the system logs out, restarts or shuts down. On Linux, closing the app's window quits it. The next host starts the environments again.
_Avoid_: server, daemon, backend

### Projects

**Project**:
A git repository added to Dailies.
_Avoid_: repo, app, site

**Main checkout**:
The project's own working directory, on whatever branch you have checked out. You run its app yourself (Sail, Valet, `composer run dev`); Dailies never starts it or rewrites its files. The one file it may create there is a missing `.dailies.toml`, when adding the project (ADR-0004).
_Avoid_: main environment, main session, root

**Main checkout URL**:
The address the user's own setup serves the main checkout at, such as `https://shop.test`. The user tells Dailies; Dailies only shows it and opens it in the browser, without checking that anything serves it.
_Avoid_: main URL, project URL, site URL

**Project preview**:
What adding a folder as a project would do, shown before anything is stored or written: the folder and name checks, the suggested name and stack preset, what the folder showed (its stack, database, processes and dependencies, each with its evidence), the `.dailies.toml` (the repository's own, or the draft adding would write) and the effective config.
_Avoid_: dry run, add check

**Remove (project)**:
Take a project out of Dailies once it has no sessions left. Its main checkout, including any `.dailies.toml`, stays on disk exactly as it is, and Dailies forgets everything it stored about the project, so adding the folder again starts afresh.
_Avoid_: close, delete, forget

**Shared services**:
The database, cache and mail servers that the main checkout already runs, and that every session of the project uses (for example the Sail MySQL, Redis and Mailpit containers). Dailies uses them but never runs them.
_Avoid_: infrastructure, backing services

**Stack preset**:
Dailies' built-in defaults for one kind of project (for example Laravel): which env values to rewrite, where the database connection comes from, how dependencies are installed, and the process source. A project's config names its preset and only states what differs.
_Avoid_: template, starter, profile

**Landing mode**:
How a project's worktree sessions reach their base branch: **merge**, where Dailies merges the session branch on Keep, or **pull request**, where the session branch is merged on the code host and the session is kept afterwards. Merge unless the project's config says otherwise.
_Avoid_: strategy (Keep's squash, merge commit or rebase), workflow, flow

**Code host**:
The service a project's remote lives on, GitHub or GitLab, on their own sites or self-hosted.
_Avoid_: forge, remote (the git remote itself), provider

**Pull request**:
The code host's request to merge a session branch into its base branch, whoever opened it: Dailies, the agent or the user.
_Avoid_: merge request (GitLab's name for it), PR (in the app's text)

### Sessions

**Session**:
A unit of work on one checkout of a project, tracked by Dailies until it is kept or cut. Every session is either a single session or a worktree session.
_Avoid_: task, job, workspace, run

**Single session**:
A session whose agent works directly in the main checkout, on its current branch. It has no environment of its own and always has an agent. It is named `<agent> on <branch>` when it is created (for example `Claude Code on main`, or the short commit on a detached `HEAD`), and the name doesn't follow later branch switches. It is **active** from creation until it is ended, whether its agent is running or not.
_Avoid_: main session, in-place session

**Active**:
A single session not yet ended, and so working in the main checkout. Starting another single session, or merging in the main checkout, warns about the active ones. Worktree sessions are never active in this sense.
_Avoid_: open, running

**Worktree session**:
A session on its own branch and git worktree, with its own environment. Its agent is optional, so it can also be a running copy of any branch, such as a teammate's.
_Avoid_: branch session, parallel session

**Environment**:
Everything that makes a worktree session's checkout run as a complete app: copied files, dependencies, its session database, its rewritten env file, its processes and its session URL.
_Avoid_: stack, instance, sandbox, workspace

**Session status**:
Where a worktree session is in its life: `creating` while setup runs, `failed` when setup failed, `running` when it is set up and its environment has processes, `crashing` when it is running but one of its processes crashed and hasn't run for 10 seconds since, or was given up on because its command wasn't found, `no processes` when it is set up but its config names no processes (valid, for a project without a stack preset), `stopped` when it is set up but its environment isn't up (you stopped it, or the host hasn't restored it yet), and `broken` when it is set up but its environment can't start, as when its worktree was deleted by hand or a cut couldn't remove everything it owns.
_Avoid_: session state (an agent's is its agent state)

**Session preview**:
What creating a session would do, shown in the New session dialog before anything is created: the default mode, the base branches, the branch check (new, existing local, from a remote, or a problem) with the session URL, the database line, the agents, a single session's main checkout and SE-5 warning, and any config problem.
_Avoid_: dry run, session check

**Session database**:
The database Dailies creates for one worktree session on the project's shared services, as a clone of the main checkout's database or empty.
_Avoid_: branch database, child database

**Session URL**:
The HTTPS address a worktree session's app is served at, of the form `<session>.<project>.localhost`.
_Avoid_: preview URL, site URL

**Clean URLs**:
Session URLs without a port (`https://<session>.<project>.localhost`), which the system itself resolves, after a one-time setup in Settings › Domains & HTTPS. macOS only for now; on Linux, session URLs keep the proxy's port.
_Avoid_: pretty URLs, short URLs

**Owned resource**:
Something Dailies created and recorded (a session database, worktree, branch or session URL), and therefore the only kind of thing it may remove.
_Avoid_: managed resource

**Base branch**:
The branch a worktree session starts from when its branch is new, and the branch it merges into when kept. Chosen per session; by default the config's `base_branch`, or else the main checkout's branch.
_Avoid_: parent branch, target branch

**Process source**:
Where an environment's list of processes comes from: the project's own dev runner (`php artisan dev`, `Procfile.dev`) or the `[processes]` table in `.dailies.toml`.
_Avoid_: process config, Procfile (when meaning the general idea)

**Process state**:
Where one process of an environment is: running, crashed (starts again on its own), gave up, or stopped.
_Avoid_: process status (session status is the session's)

**Setup step**:
One step of setting up a worktree session's environment, such as cloning its session database. Dailies records each with its outcome and how long it took.
_Avoid_: stage, phase

**Lifecycle hook**:
Commands from `[hooks]` that Dailies runs in a worktree session's worktree at a point of its life: `after_create`, `before_start` or `before_delete`.
_Avoid_: agent hook (an agent's own hooks, which report its agent state or its conversation), script

**Uncommitted changes**:
What a session's checkout holds that isn't committed yet: staged, unstaged and untracked files, ignored files left out.
_Avoid_: working changes, dirty files

**Branch changes**:
Everything a worktree session's branch changes against its base branch since they split, uncommitted changes included: what Keep would merge.
_Avoid_: branch diff, PR diff

**Overlap**:
Two open sessions of the same project have changed the same file. A warning, not a git merge conflict.
_Avoid_: conflict (reserved for git merge conflicts)

**Session shell**:
A shell Dailies opens in a session's checkout for you to run commands in. A worktree session's shell has the session's `DAILIES_*` variables.
_Avoid_: terminal (on its own), console, extra terminal

### Session outcomes

**Stop**:
Pause a session: stop its agent, its session shell and its processes, keeping its worktree, branch, session database and session URL so it can start again. Stopping only the environment, from the Environment tab, leaves the agent and the session shell running.
_Avoid_: pause, suspend, end

**Keep**:
Finish a worktree session whose work is in its base branch, then remove the owned resources the user picks. In a merge project Dailies merges the branch first; in a pull-request project its pull request has been merged on the code host, and Dailies merges nothing. Its processes and session URL always go; an owned resource the user leaves stays where it is and is no longer owned. The session then leaves Dailies.
_Avoid_: accept, approve, ship

**Cut**:
Remove a worktree session and all its owned resources, including its branch, without merging. What was pushed stays on the remote.
_Avoid_: delete, discard, end

**End**:
Close a single session: stop its agent and its session shell, and leave the main checkout exactly as it is. The session leaves Dailies, with its agent terminal's and session shell's scrollback.
_Avoid_: cut, stop, close

### Agents

**Agent**:
A coding-agent command-line tool the user has installed and logged in to, such as Claude Code, Codex or Gemini CLI.
_Avoid_: model, assistant, bot

**Agent definition**:
The data that tells Dailies how to launch an agent: name, command, arguments, how to pass it a first prompt, and how to resume its conversation. Each is built in (Claude Code, Codex, Gemini CLI, OpenCode) or custom (added by the user).
_Avoid_: agent config, agent profile

**Detected**:
An agent whose command is found on the host's `PATH`, or, for a bare command name that isn't there, in one of the folders agents' official installers put their programs in (such as `~/.local/bin` or `~/.opencode/bin`); or a known browser or editor that the user's system has an app installed for: by its bundle identifier on macOS, by its desktop-file ID on Linux.
_Avoid_: installed, available

**Conversation**:
An agent's own record of one chat with it, kept by the agent in its own storage; Dailies never copies it. A session's agent has at most one current conversation: the one Dailies last launched it in, or the one it last reported, for an agent that reports its conversation. Dailies resumes it.
_Avoid_: agent session, chat, thread, history

**Resume**:
Start a session's agent again in its current conversation, rather than in a new one.
_Avoid_: continue, restart, reopen

**Agent terminal**:
The terminal a session's agent runs in, showing the agent's own interface.
_Avoid_: agent console, agent view (the Agent tab, which shows the agent terminal until ACP)

**Agent state**:
What a session's agent is doing right now: working, needs input, done, or error. Reported by the agent's own hooks where it has them (Claude Code; Codex once its hooks, which the user trusts in Codex's own review, first report), otherwise guessed from its output and shown as a guess.
_Avoid_: agent status

**Hook token**:
The token Dailies gives one launch of a session's agent, so its hooks can report that session's agent state, or its conversation, to the control endpoint and do nothing else.
_Avoid_: session token, agent token

### Settings

**Settings**:
Choices that apply to all of the user's projects, such as the browser and the editor, kept by Dailies on this computer. Changed in the app's Settings window or with `dailies settings`.
_Avoid_: preferences, global config (config is the per-repo `.dailies.toml`)

**System default**:
The browser setting's default: the command in `$BROWSER` when the host has one, otherwise the system's default browser.
_Avoid_: default browser (the system's own)

**First detected**:
The editor setting's default: the first detected editor in the order Dailies lists them, chosen each time something opens.
_Avoid_: auto, any editor

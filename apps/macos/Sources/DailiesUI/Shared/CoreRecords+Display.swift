import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// How the core's records read on screen.
extension SessionView {
    /// Whether its environment has processes up, crashing or not.
    public var hasEnvironmentUp: Bool { status == .running || status == .crashing }

    /// Whether its agent runs.
    public var hasAgentRunning: Bool {
        if case .running = agent?.run { true } else { false }
    }

    /// Whether its session shell runs.
    public var hasShellRunning: Bool { shell.isRunning }

    /// What quitting stops of it, for the quit confirmation: `<project>/<slug>: <process>,
    /// <process>, agent <name>`, or that its setup stops.
    public var quitLine: String {
        if status == .creating { return "\(reference): its setup" }
        var names = hasEnvironmentUp ? processes.map(\.name) : []
        if hasAgentRunning, let agent { names.append("agent \(agent.name)") }
        return names.isEmpty ? reference : "\(reference): \(names.joined(separator: ", "))"
    }
}

extension SessionOutcome {
    /// Every outcome, in the order a session's screen shows the ones it offers: the Session
    /// menu's items.
    static let all: [SessionOutcome] = [.keep, .stop, .start, .cut, .end]

    /// Its button and menu item. The ellipsis says a dialog follows.
    var title: String {
        switch self {
        case .keep: "Keep…"
        case .stop: "Stop…"
        case .start: "Start"
        case .cut: "Cut…"
        case .end: "End…"
        }
    }

    /// What choosing it does, for its button's tooltip.
    var help: String {
        switch self {
        case .keep: "Merge the branch into its base branch, then clean up"
        case .stop: "Stop the agent and the environment, keeping the worktree, branch and session database"
        case .start: "Start the environment again; the agent starts from its Agent tab"
        case .cut: "Remove the session and everything Dailies created for it, without merging"
        case .end: "Stop the agent and leave the main checkout exactly as it is"
        }
    }

    /// The symbol before its title, if it has one.
    var systemImage: String? {
        switch self {
        case .stop: "stop.fill"
        case .start: "play.fill"
        case .keep, .cut, .end: nil
        }
    }

    /// It removes the session, so its button is styled as destructive.
    var isDestructive: Bool { self == .cut || self == .end }
}

extension OfferedOutcome {
    /// Its tooltip: why it can't be chosen yet, or else what it does.
    var help: String {
        guard let disabled else { return outcome.help }
        return disabled.prefix(1).uppercased() + disabled.dropFirst()
    }
}

extension OwnedView {
    /// As a sentence names it: "the worktree ~/.dailies/…".
    var described: String {
        switch kind {
        case "route": "the session URL \(name)"
        case "database": "the session database \(name)"
        case "worktree": "the worktree \(tilde(name))"
        case "branch": "the branch \(name)"
        default: "\(kind) \(name)"
        }
    }
}

extension SourcedStateView {
    /// `Working`, or `Needs input (guess)` for a guessed state.
    var label: String {
        let name =
            switch state {
            case .working: "Working"
            case .needsInput: "Needs input"
            case .done: "Done"
            case .error: "Error"
            }
        return source == .guess ? "\(name) (guess)" : name
    }
}

extension TerminalRunView {
    /// What the Agent tab says of the program in the terminal `kind`: `Shell exited (code 0)`.
    func notice(of kind: TerminalKind) -> String {
        let program =
            switch kind {
            case .agent: "Agent"
            case .shell: "Shell"
            }
        return "\(program) \(state)"
    }

    /// Where the program is: `running`, `not started`, `exited (code 0)`.
    var state: String {
        switch self {
        case .notStarted: "not started"
        case .running: "running"
        case .exited(let code?, _): "exited (code \(code))"
        case .exited(nil, let status): "exited (\(status))"
        }
    }

    var isRunning: Bool {
        if case .running = self { true } else { false }
    }
}

extension ProcessState {
    /// Whether the process runs.
    var isRunning: Bool { self == .running }

    /// The colour of the process's state dot.
    var colour: ColourFamily {
        switch self {
        case .running: .green
        case .crashed, .gaveUp: .red
        case .stopped: .grey
        }
    }

    /// `Running`, `Crashed`, `Gave up` or `Stopped`.
    var label: String {
        switch self {
        case .running: "Running"
        case .crashed: "Crashed"
        case .gaveUp: "Gave up"
        case .stopped: "Stopped"
        }
    }
}

/// A row state's colours: the core says which family a state belongs to, the palette what
/// the family looks like (ADR-0011).
extension ColourFamily {
    /// The state dot.
    var color: Color { Color(tokens.dot) }
    /// The state's label.
    var textColor: Color { Color(tokens.text) }

    private var tokens: (dot: ColorToken, text: ColorToken) {
        switch self {
        case .blue: (.stateBlueDot, .stateBlueText)
        case .amber: (.stateAmberDot, .stateAmberText)
        case .green: (.stateGreenDot, .stateGreenText)
        case .red: (.stateRedDot, .stateRedText)
        case .grey: (.stateGreyDot, .stateGreyText)
        }
    }
}

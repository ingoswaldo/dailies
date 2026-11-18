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

    /// What quitting stops of it, for the quit confirmation: `<project>/<slug>: <process>,
    /// <process>, agent <name>`, or that its setup stops.
    public var quitLine: String {
        if status == .creating { return "\(reference): its setup" }
        var names = hasEnvironmentUp ? processes.map(\.name) : []
        if hasAgentRunning, let agent { names.append("agent \(agent.name)") }
        return names.isEmpty ? reference : "\(reference): \(names.joined(separator: ", "))"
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

extension AgentRunView {
    /// What the Agent tab says when the agent isn't running.
    var notice: String {
        switch self {
        case .notStarted: "Agent not started"
        case .running: "Agent running"
        case .exited(let code?, _): "Agent exited (code \(code))"
        case .exited(nil, let status): "Agent exited (\(status))"
        }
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

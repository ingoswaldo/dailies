import DailiesBindings

/// The agent definitions Settings › Agents shows.
public enum AgentList: Equatable, Sendable {
    /// Not listed yet.
    case loading
    /// Built in first, then custom, each with whether its command was found.
    case loaded([AgentView])
    /// Why the core couldn't list them.
    case failed(String)
}

extension HostModel {
    /// Lists the agent definitions again, which reruns detection: Settings › Agents does it
    /// when it appears and on Rescan. Waits for the host while it starts, and shows why it
    /// didn't start. A model with no core, a preview's or one stopped to quit, keeps what
    /// it shows.
    public func loadAgents() async {
        switch state {
        case .starting: return
        case .failed(let why), .anotherHostRunning(let why): agents = .failed(why)
        case .running:
            guard let core else { return }
            do {
                agents = .loaded(try await core.agents())
            } catch {
                agents = .failed(message(of: error))
            }
        }
    }

    /// Adds a custom agent as the user described it, then lists the agents again. The core
    /// is the only validator: what it refuses is thrown, with its message, and nothing
    /// changes.
    public func addAgent(_ agent: NewAgent) async throws {
        _ = try await runningCore().addAgent(agent: agent)
        await loadAgents()
    }

    /// Changes the custom agent `key` names, then lists the agents again. What the core
    /// refuses is thrown.
    public func editAgent(_ key: String, edit: AgentEdit) async throws {
        _ = try await runningCore().editAgent(key: key, edit: edit)
        await loadAgents()
    }

    /// Removes the custom agent `key` names, then lists the agents again.
    public func removeAgent(_ key: String) async throws {
        _ = try await runningCore().removeAgent(key: key)
        await loadAgents()
    }
}

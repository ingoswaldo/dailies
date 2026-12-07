import DailiesBindings
import Foundation

/// The Keep dialog, while it is open for a worktree session.
public struct KeepRequest: Identifiable, Equatable, Sendable {
    public let id = UUID()
    /// `<project>/<slug>`.
    public let session: String
}

/// The Create pull request dialog, open for `session`.
public struct PullRequestRequest: Identifiable, Equatable, Sendable {
    public let id = UUID()
    /// `<project>/<slug>`.
    public let session: String
}

/// The clean-up items ticked in the Keep dialog. Which item needs which comes from the core
/// (each item's `requires`); this only follows it: ticking an item ticks what it requires,
/// unticking one unticks what requires it, and a required item never changes.
public struct KeepSelection: Equatable, Sendable {
    public let items: [CleanupItemView]
    public private(set) var ticked: Set<String>

    public init(items: [CleanupItemView]) {
        self.items = items
        ticked = Set(items.filter(\.isTicked).map(\.kind))
    }

    public func isTicked(_ kind: String) -> Bool { ticked.contains(kind) }

    /// Ticks or unticks the item `kind`, and the items its ticking rules tie to it.
    public mutating func toggle(_ kind: String) {
        guard let item = items.first(where: { $0.kind == kind }), !item.isRequired else { return }
        if ticked.contains(kind) { untick(kind) } else { tick(kind) }
    }

    /// The items to leave, for the core.
    public var leave: [String] {
        items.map(\.kind).filter { !ticked.contains($0) }
    }

    private mutating func tick(_ kind: String) {
        guard ticked.insert(kind).inserted, let item = items.first(where: { $0.kind == kind }) else { return }
        item.requires.forEach { tick($0) }
    }

    private mutating func untick(_ kind: String) {
        guard ticked.remove(kind) != nil else { return }
        items.filter { $0.requires.contains(kind) && !$0.isRequired }.forEach { untick($0.kind) }
    }
}

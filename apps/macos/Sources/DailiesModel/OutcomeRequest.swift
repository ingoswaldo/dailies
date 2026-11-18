import DailiesBindings
import Foundation

/// The confirmation of Stop…, Cut… or End… for a session, while it is open.
public struct OutcomeRequest: Identifiable, Equatable, Sendable {
    public let id = UUID()
    /// `<project>/<slug>`.
    public let session: String
    public let outcome: SessionOutcome

    public init(session: String, outcome: SessionOutcome) {
        self.session = session
        self.outcome = outcome
    }
}

import DailiesBindings
import DailiesModel
import SwiftUI

/// The confirmation the model opened: Stop…, Cut… or End… for its session, as the core
/// last said it is.
struct OutcomeConfirmation: View {
    let model: HostModel
    let request: OutcomeRequest
    /// The session as it was when the confirmation opened, a one-time seed: shown while the
    /// sheet closes once the session is gone.
    @State private var opened: SessionView?

    init(model: HostModel, request: OutcomeRequest) {
        self.model = model
        self.request = request
        _opened = State(initialValue: model.session(request.session))
    }

    var body: some View {
        if let session = model.session(request.session) ?? opened {
            switch request.outcome {
            case .stop: StopDialog(model: model, session: session)
            case .cut: CutDialog(model: model, session: session)
            case .end: EndDialog(model: model, session: session)
            // Keep has its own dialog, and Start doesn't ask.
            case .keep, .start: EmptyView()
            }
        }
    }
}

#Preview("Stop confirmation") {
    let model = PreviewData.model()
    OutcomeConfirmation(model: model, request: OutcomeRequest(session: PreviewData.session.reference, outcome: .stop))
}

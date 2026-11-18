import DailiesBindings

/// What the core said went wrong, or the error as Swift describes it.
public func message(of error: Error) -> String {
    if case CoreError.Api(_, let message) = error { message } else { String(describing: error) }
}

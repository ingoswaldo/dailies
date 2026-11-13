import DailiesBindings
import Foundation

/// `1 session`, `2 sessions`, `no sessions`.
public func counted(_ count: Int, _ noun: String) -> String {
    switch count {
    case 0: "no \(noun)s"
    case 1: "1 \(noun)"
    default: "\(count) \(noun)s"
    }
}

/// `path` with `~` for the home folder.
func tilde(_ path: String) -> String {
    (path as NSString).abbreviatingWithTildeInPath
}

/// `checkout-v2.shop.localhost:7443` for `https://checkout-v2.shop.localhost:7443`.
func withoutScheme(_ url: String) -> String {
    url.range(of: "://").map { String(url[$0.upperBound...]) } ?? url
}

/// What the core said went wrong, or the error as Swift describes it.
func message(of error: Error) -> String {
    if case CoreError.Api(_, let message) = error { message } else { String(describing: error) }
}

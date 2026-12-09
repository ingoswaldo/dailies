import AppKit
import DailiesBindings
import SwiftUI
import XCTest

@testable import DailiesUI

/// A session's screen fits the smallest window whatever its setup says. The window's split
/// view measures its detail column at zero width; text that keeps its whole height there
/// wraps a character a line, and a screen taller than the window is centred in it, the
/// header, tabs and sidebar out of sight: a blank window.
@MainActor
final class SessionDetailLayoutTests: XCTestCase {
    /// What a Sail project's setup says when its containers aren't up.
    private let problem =
        "the shared services for shop aren't running (tried 127.0.0.1:3306): error communicating with database: "
        + "Connection refused (os error 61): Connection refused (os error 61)"

    func testASessionSettingUpFitsTheSmallestWindow() {
        var session = PreviewData.session
        session.status = .creating
        XCTAssertLessThanOrEqual(heightAtZeroWidth(session), MainWindow.minSize.height)
    }

    func testASessionWhoseSetupFailedFitsTheSmallestWindow() {
        var session = PreviewData.failedSession
        session.problem = problem
        XCTAssertLessThanOrEqual(heightAtZeroWidth(session), MainWindow.minSize.height)
    }

    private func heightAtZeroWidth(_ session: SessionView) -> CGFloat {
        let model = PreviewData.model()
        let screen = SessionDetailView(model: model, session: session, rowState: nil, mainCheckoutURL: nil)
            .environment(TerminalStore(model: model))
        return NSHostingController(rootView: screen).sizeThatFits(in: .zero).height
    }
}

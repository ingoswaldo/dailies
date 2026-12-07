import DailiesDesign
import SwiftUI

/// What the core or the system said went wrong, in an error box: a Settings section that
/// couldn't be read, or a change it couldn't make.
struct ProblemBox: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.system(size: 13))
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .box(.error)
    }
}

#Preview("Problem box") {
    ProblemBox(text: "the Dailies host isn't running")
        .padding(24)
        .frame(width: 600)
}

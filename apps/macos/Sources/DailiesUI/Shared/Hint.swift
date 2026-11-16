import DailiesDesign
import SwiftUI

/// A line of 12pt muted text under a field, wrapping: the prototype's hints, such as what a
/// database mode does.
struct Hint: View {
    let text: String

    init(_ text: String) {
        self.text = text
    }

    var body: some View {
        Text(text)
            .font(.system(size: 12))
            .foregroundStyle(Color(.textMuted))
            .fixedSize(horizontal: false, vertical: true)
    }
}

#Preview("Hint") {
    Hint("Clones shop into shop_feat_checkout_v2 on Sail's MySQL, then runs php artisan migrate --force.")
        .padding(24)
        .frame(width: 420)
        .background(Color(.surfacePanel))
}

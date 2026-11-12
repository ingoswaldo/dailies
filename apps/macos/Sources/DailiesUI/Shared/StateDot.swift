import DailiesBindings
import SwiftUI

/// A row state's coloured dot.
struct StateDot: View {
    let colour: ColourFamily

    var body: some View {
        Circle().fill(colour.color).frame(width: 8, height: 8)
    }
}

#Preview("State dots") {
    HStack {
        ForEach([ColourFamily.blue, .amber, .green, .red, .grey], id: \.self) { StateDot(colour: $0) }
    }
    .padding()
}

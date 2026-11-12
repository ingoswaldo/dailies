import SwiftUI

/// A labelled form field with its problem, if any, under it.
struct Field<Content: View>: View {
    let label: String
    let problem: String?
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(.callout.weight(.medium))
            content
            if let problem {
                Text(problem)
                    .font(.callout)
                    .foregroundStyle(Color(.signalDanger))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

#Preview("Field") {
    Field(label: "Branch", problem: "A branch named main already exists.") {
        Text("main")
    }
    .padding()
}

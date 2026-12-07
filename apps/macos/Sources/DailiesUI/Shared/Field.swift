import DailiesDesign
import SwiftUI

/// A labelled form field with its problem, if any, under it. The label is 12pt semibold
/// muted text, as the prototype's `.field label`; `detail` follows it in regular weight.
struct Field<Content: View>: View {
    let label: String
    /// What follows the label in regular weight, such as "· new, or a teammate's".
    var detail: String?
    let problem: String?
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            labelText
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(Color(.textMuted))
            content
            if let problem {
                Text(problem)
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.signalDanger))
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var labelText: Text {
        guard let detail else { return Text(label) }
        return Text(label) + Text(" \(detail)").fontWeight(.regular)
    }
}

#Preview("Field") {
    VStack(alignment: .leading, spacing: 16) {
        Field(label: "Branch", detail: "· new, or a teammate's", problem: "A branch named main already exists.") {
            TextField("feat-checkout-v2", text: .constant("main")).textFieldStyle(.field)
        }
        Field(label: "Project name", problem: nil) {
            TextField("shop", text: .constant("")).textFieldStyle(.field)
        }
    }
    .padding(24)
    .frame(width: 420)
    .background(Color(.surfacePanel))
}

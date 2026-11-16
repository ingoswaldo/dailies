import DailiesBindings
import DailiesDesign
import SwiftUI

/// The env values Dailies wrote for the session: each key with the value the worktree's env
/// file holds now, and the main checkout's under it.
struct EnvValuesCard: View {
    let env: EnvValuesView?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(env.map { "\($0.file) — rewritten for this session" } ?? "Env file")
                .font(.system(size: 13, weight: .semibold))
                .padding(.vertical, 14)
                .padding(.horizontal, 16)
                .frame(maxWidth: .infinity, alignment: .leading)
                .bottomBorder()
            if let env, !env.values.isEmpty {
                Grid(alignment: .topLeading, horizontalSpacing: 16, verticalSpacing: 0) {
                    GridRow {
                        Text("Key")
                        Text("This session")
                    }
                    .font(.system(size: 12))
                    .foregroundStyle(Color(.textMuted))
                    .padding(.vertical, 10)
                    ForEach(env.values, id: \.key) { value in
                        Hairline(.lineRow)
                        ValueRow(value: value)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 6)
            } else {
                Text("Dailies wrote no env values for this session.")
                    .font(.system(size: 13))
                    .foregroundStyle(Color(.textMuted))
                    .padding(16)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Environment variables")
    }
}

private struct ValueRow: View {
    let value: EnvValueView

    var body: some View {
        GridRow {
            Text(value.key)
                .font(.system(size: 12.5, design: .monospaced))
                .foregroundStyle(Color(.textHighlight))
                .fixedSize()
            VStack(alignment: .leading, spacing: 2) {
                Text(value.session ?? "—")
                    .font(.system(size: 12.5, design: .monospaced))
                Text("main checkout: \(value.mainCheckout ?? "—")")
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(Color(.textFaint))
            }
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.vertical, 10)
    }
}

#Preview("Env values") {
    VStack(spacing: 16) {
        EnvValuesCard(env: PreviewData.environment.env)
        EnvValuesCard(env: nil)
    }
    .padding(24)
    .frame(width: 460)
    .background(Color(.surfaceApp))
}

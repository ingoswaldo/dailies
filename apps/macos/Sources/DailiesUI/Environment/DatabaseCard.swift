import AppKit
import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The session's database as setup recorded it: its name, server and mode, what becomes of
/// the main checkout's database, and the connection URL to copy when the session has a
/// database of its own. Re-clone and Reset empty come later.
struct DatabaseCard: View {
    let model: HostModel
    /// `<project>/<slug>`.
    let session: String
    let database: DatabaseView?
    @State private var copied = false
    @State private var failure: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Database").font(.system(size: 13, weight: .semibold))
                Spacer()
                if database?.isOwned == true {
                    Text("Created by Dailies")
                        .foregroundStyle(Color(.boxSuccessText))
                        .badge(fill: .boxSuccessBackground, border: .boxSuccessBorder)
                }
            }
            if let database {
                details(database)
                WrappingHStack(spacing: 8, lineSpacing: 8) {
                    if hasOwnDatabase(database) {
                        Button(copied ? "Copied" : "Copy connection URL", action: copyURL)
                    }
                    Button {} label: { HStack(spacing: 8) { Text("Re-clone from main"); LaterTag() } }
                        .disabled(true)
                    Button {} label: { HStack(spacing: 8) { Text("Reset empty"); LaterTag() } }
                        .disabled(true)
                }
                .buttonStyle(.secondary.height(36))
                if let failure {
                    Text(failure)
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.signalDangerText))
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else {
                Text("No database: the config gives this session none.")
                    .font(.system(size: 13))
                    .foregroundStyle(Color(.textMuted))
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Database")
    }

    private func details(_ database: DatabaseView) -> some View {
        Grid(alignment: .topLeading, horizontalSpacing: 12, verticalSpacing: 8) {
            row("Name") {
                Text(shownName(database))
                    .font(.system(size: 12.5, design: .monospaced))
                    .help(database.name.map(tilde) ?? "")
            }
            row("Server") { Text(server(database)) }
            row("Mode") { Text(mode(database)) }
            if let main = mainCheckout(database) {
                row("Main checkout") { Text(main.text).foregroundStyle(Color(main.colour)) }
            }
        }
        .font(.system(size: 13))
    }

    private func row(_ label: String, @ViewBuilder value: () -> some View) -> some View {
        GridRow {
            Text(label)
                .foregroundStyle(Color(.textMuted))
                .gridColumnAlignment(.leading)
            value()
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    /// Whether the session has a database of its own, which a connection URL leads to.
    private func hasOwnDatabase(_ database: DatabaseView) -> Bool {
        database.name != nil && database.mode != .shared
    }

    /// A MySQL database's name, or a SQLite file's name.
    private func shownName(_ database: DatabaseView) -> String {
        guard let name = database.name else { return "—" }
        return database.engine == .sqlite ? (name as NSString).lastPathComponent : name
    }

    private func server(_ database: DatabaseView) -> String {
        switch (database.engine, database.server) {
        case (.mysql, let server?): "MySQL · \(server)"
        case (.mysql, nil): "MySQL"
        case (.sqlite, let file?): "SQLite · \(tilde(file))"
        case (.sqlite, nil): "SQLite"
        case (nil, let server?): server
        case (nil, nil): "—"
        }
    }

    /// `Clone of shop, then php artisan migrate --force`.
    private func mode(_ database: DatabaseView) -> String {
        let then = database.after.map { ", then \($0)" } ?? ""
        switch database.mode {
        case .clone:
            let source = database.source.map { database.engine == .sqlite ? tilde($0) : $0 }
            return "Clone of \(source ?? "the main checkout's")\(then)"
        case .empty: return "Empty\(then)"
        case .shared: return "Shared with the main checkout"
        case nil: return "—"
        }
    }

    /// What becomes of the main checkout's database.
    private func mainCheckout(_ database: DatabaseView) -> (text: String, colour: ColorToken)? {
        switch database.mode {
        case .clone, .empty: ("Its database is never touched", .signalSuccess)
        case .shared: ("This session uses its database: migrations here change it", .stateAmberText)
        case nil: nil
        }
    }

    private func copyURL() {
        Task {
            do {
                let url = try await model.databaseURL(of: session)
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(url, forType: .string)
                failure = nil
                copied = true
                try? await Task.sleep(for: .seconds(2))
                copied = false
            } catch {
                failure = message(of: error)
            }
        }
    }
}

#Preview("Database") {
    VStack(spacing: 16) {
        DatabaseCard(model: PreviewData.model(), session: "shop/checkout-v2", database: PreviewData.environment.database)
        DatabaseCard(
            model: PreviewData.model(), session: "shop/checkout-v2",
            database: DatabaseView(
                engine: .mysql, name: "shop", server: "127.0.0.1:3306", mode: .shared, source: nil, after: nil,
                isOwned: false))
        DatabaseCard(model: PreviewData.model(), session: "shop/checkout-v2", database: nil)
    }
    .padding(24)
    .frame(width: 420)
    .background(Color(.surfaceApp))
}

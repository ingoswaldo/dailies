import DailiesBindings
import SwiftUI

/// The sidebar (prototype screen 01): "Dailies", which shows Home, then each project with its
/// main checkout and its sessions. Only Home and sessions can be selected, so the arrow keys
/// move between them.
struct Sidebar: View {
    @ObservedObject var model: HostModel
    let overview: OverviewView

    var body: some View {
        List(selection: $model.selection) {
            Label("Dailies", systemImage: "film.stack")
                .font(.title3.weight(.semibold))
                .tag(Selection.home)
            Section("Projects") {
                ForEach(overview.projects, id: \.name) { project in
                    ProjectHeader(project: project)
                        .selectionDisabled()
                    MainCheckoutRow(mainCheckout: project.mainCheckout)
                        .selectionDisabled()
                    ForEach(project.sessions, id: \.session) { session in
                        SessionSidebarRow(session: session)
                            .tag(Selection.session(session.session))
                    }
                    Button {
                        model.openNewSession(project: project.name)
                    } label: {
                        Label("New session in \(project.name)", systemImage: "plus")
                            .lineLimit(1)
                    }
                    .buttonStyle(.borderless)
                    .selectionDisabled()
                }
            }
        }
        .listStyle(.sidebar)
        .safeAreaInset(edge: .bottom) {
            Button { model.isAddingProject = true } label: {
                Label("Add project", systemImage: "plus")
            }
            .buttonStyle(.borderless)
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

private struct ProjectHeader: View {
    let project: ProjectOverviewView

    var body: some View {
        HStack {
            Text(project.name).font(.headline)
            Spacer()
            if let preset = project.preset {
                Text(preset).font(.caption).foregroundStyle(.secondary)
            }
        }
        .padding(.top, 6)
    }
}

private struct MainCheckoutRow: View {
    let mainCheckout: MainCheckoutView

    var body: some View {
        HStack {
            Label("Main checkout", systemImage: "house")
                .lineLimit(1)
            Spacer()
            Text(mainCheckout.label)
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .foregroundStyle(.secondary)
    }
}

private struct SessionSidebarRow: View {
    let session: SessionRowView

    var body: some View {
        HStack(spacing: 8) {
            StateDot(colour: session.state.colour)
            Text(session.name).lineLimit(1).truncationMode(.middle)
            Spacer()
            Text(session.mode).font(.caption).foregroundStyle(.secondary)
        }
    }
}

/// A row state's coloured dot.
struct StateDot: View {
    let colour: ColourFamily

    var body: some View {
        Circle().fill(colour.color).frame(width: 8, height: 8)
    }
}

extension ColourFamily {
    var color: Color {
        switch self {
        case .red: .red
        case .amber: .orange
        case .green: .green
        case .blue: .blue
        case .grey: .gray
        }
    }
}

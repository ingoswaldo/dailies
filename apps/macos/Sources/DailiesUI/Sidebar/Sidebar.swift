import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The sidebar (prototype screen 01): "Dailies", which shows Home, then each project with its
/// main checkout and its sessions. Only Home and sessions can be selected, so the arrow keys
/// move between them.
struct Sidebar: View {
    @Bindable var model: HostModel
    let overview: OverviewView

    var body: some View {
        List(selection: $model.selection) {
            Label("Dailies", systemImage: "film.stack")
                .font(.title3.weight(.semibold))
                .tag(Selection.home)
            // One section per project, so each `ForEach` element is one view and every
            // row in it is one row.
            ForEach(overview.projects, id: \.name) { project in
                Section {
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
                    .foregroundStyle(.tint)
                    .selectionDisabled()
                } header: {
                    ProjectHeader(project: project)
                }
            }
        }
        .listStyle(.sidebar)
        .safeAreaInset(edge: .bottom) {
            Button { model.isAddingProject = true } label: {
                Label("Add project", systemImage: "plus")
            }
            .buttonStyle(.borderless)
            .foregroundStyle(.tint)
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
                Text(preset).font(.caption).foregroundStyle(Color(.textMuted))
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
                .foregroundStyle(Color(.textMuted))
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .foregroundStyle(Color(.textMuted))
        .help(mainCheckout.branch.map { "On \($0), run by you" } ?? "Run by you")
    }
}

private struct SessionSidebarRow: View {
    let session: SessionRowView

    var body: some View {
        HStack(spacing: 8) {
            StateDot(colour: session.state.colour)
            Text(session.name).lineLimit(1).truncationMode(.middle)
            Spacer()
            Text(session.mode).font(.caption).foregroundStyle(Color(.textMuted))
        }
        // The dot shows the state only by colour: say it too.
        .accessibilityElement(children: .combine)
        .accessibilityValue(session.state.label)
    }
}

#Preview("Sidebar") {
    Sidebar(model: PreviewData.model(), overview: PreviewData.overview)
        .frame(width: 260, height: 420)
}

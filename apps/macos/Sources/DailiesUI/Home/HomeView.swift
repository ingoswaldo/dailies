import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Home (prototype screen 01): the sessions needing input, then one card per project with
/// its main checkout and its sessions.
struct HomeView: View {
    let model: HostModel
    let overview: OverviewView

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Today's dailies").font(.largeTitle.weight(.bold))
                        Text(
                            "Every worktree session is a running copy of your app. Open it in your browser, judge it, keep it or cut it."
                        )
                        .foregroundStyle(Color(.textMuted))
                    }
                    Spacer()
                    Button("Add project") { model.isAddingProject = true }
                        .buttonStyle(.secondary)
                    Button {
                        model.openNewSession()
                    } label: {
                        Label("New session", systemImage: "plus")
                    }
                    .buttonStyle(.primary)
                    .disabled(overview.projects.isEmpty)
                }
                ForEach(overview.needingInput, id: \.session) { entry in
                    NeedsInputBanner(entry: entry) { model.openTerminal(of: entry.session) }
                }
                if overview.projects.isEmpty {
                    EmptyHome { model.isAddingProject = true }
                } else {
                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 340), spacing: 16, alignment: .top)],
                        alignment: .leading,
                        spacing: 16
                    ) {
                        ForEach(overview.projects, id: \.name) { project in
                            ProjectCard(
                                project: project,
                                select: { model.selection = .session($0) },
                                newSession: { model.openNewSession(project: project.name) })
                        }
                    }
                }
            }
            .padding(24)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// One session whose agent needs input, with the way to its agent terminal.
private struct NeedsInputBanner: View {
    let entry: NeedsInputView
    let openTerminal: () -> Void

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            StateDot(colour: .amber)
            VStack(alignment: .leading, spacing: 2) {
                Text(entry.message).font(.headline)
                Text("Answer it in the session's agent terminal.")
            }
            Spacer()
            Button("Open terminal", action: openTerminal)
                .buttonStyle(.primary)
        }
        .padding(14)
        .box(.warning)
    }
}

/// What Home says with no projects.
private struct EmptyHome: View {
    let addProject: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("No projects yet").font(.headline)
            Text("Add a git repository as a project to start sessions of it.")
                .foregroundStyle(Color(.textMuted))
            Button("Add project", action: addProject)
                .buttonStyle(.primary)
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }
}

private struct ProjectCard: View {
    let project: ProjectOverviewView
    let select: (String) -> Void
    let newSession: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .firstTextBaseline) {
                    Text(project.name).font(.title3.weight(.semibold))
                    Text(tilde(project.mainCheckout.path))
                        .font(.callout.monospaced())
                        .foregroundStyle(Color(.textMuted))
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                let chips = [project.preset.map { "\($0) preset" }, project.database, project.processSource]
                    .compactMap { $0 }
                if !chips.isEmpty {
                    // One row while they fit, as the prototype's wrapping chips row.
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 6) { chipViews(chips) }
                        VStack(alignment: .leading, spacing: 6) { chipViews(chips) }
                    }
                }
            }
            .padding(16)
            Divider()
            MainCheckoutCardRow(mainCheckout: project.mainCheckout)
            ForEach(project.sessions, id: \.session) { session in
                Divider()
                SessionCardRow(session: session) { select(session.session) }
            }
            if project.sessions.isEmpty {
                Divider()
                Text("No sessions yet")
                    .foregroundStyle(Color(.textMuted))
                    .padding(16)
            }
            Divider()
            Button(action: newSession) {
                Label("New session in \(project.name)", systemImage: "plus")
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 12)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(.tint)
        }
        .card()
    }
}

extension ProjectCard {
    private func chipViews(_ chips: [String]) -> some View {
        ForEach(chips, id: \.self) { Text($0).badge() }
    }
}

private struct MainCheckoutCardRow: View {
    let mainCheckout: MainCheckoutView

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "house").foregroundStyle(Color(.textMuted))
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text("Main checkout").font(.headline)
                    if let branch = mainCheckout.branch {
                        Text(branch).font(.callout.monospaced()).foregroundStyle(Color(.textMuted))
                    }
                }
                if let problem = mainCheckout.problem {
                    Text(problem).font(.callout).foregroundStyle(Color(.signalDanger))
                }
                if let url = mainCheckout.url {
                    Text(url).font(.callout).foregroundStyle(Color(.textMuted)).lineLimit(1)
                }
            }
            Spacer()
            Text("Run by you").foregroundStyle(Color(.textMuted))
        }
        .padding(16)
    }
}

private struct SessionCardRow: View {
    let session: SessionRowView
    let select: () -> Void

    var body: some View {
        Button(action: select) {
            HStack(spacing: 12) {
                StateDot(colour: session.state.colour)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(session.name).font(.headline).lineLimit(1)
                        Text(session.mode).font(.caption).foregroundStyle(Color(.textMuted))
                    }
                    Text([session.detail, session.url].compactMap { $0 }.joined(separator: " · "))
                        .font(.callout)
                        .foregroundStyle(Color(.textMuted))
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
                Spacer()
                Text(session.state.label).foregroundStyle(session.state.colour.textColor)
            }
            .padding(16)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

#Preview("Home") {
    HomeView(model: PreviewData.model(), overview: PreviewData.overview)
        .frame(width: 900, height: 600)
}

#Preview("Home, no projects") {
    HomeView(model: PreviewData.model(), overview: OverviewView(projects: [], needingInput: []))
        .frame(width: 900, height: 400)
}

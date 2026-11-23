import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// Home (prototype screen 01): the sessions needing input, then one card per project with
/// its main checkout and its sessions. A row with a session URL or a main checkout URL has
/// the open-in-browser icon.
struct HomeView: View {
    let model: HostModel
    let overview: OverviewView

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                HomeHeader(
                    canStartSession: !overview.projects.isEmpty,
                    addProject: { model.isAddingProject = true },
                    newSession: { model.openNewSession() })
                ForEach(overview.needingInput, id: \.session) { entry in
                    NeedsInputBanner(entry: entry) { model.openTerminal(of: entry.session) }
                }
                if overview.projects.isEmpty {
                    EmptyHome { model.isAddingProject = true }
                } else {
                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 360), spacing: 20, alignment: .top)],
                        alignment: .leading,
                        spacing: 20
                    ) {
                        ForEach(overview.projects, id: \.name) { project in
                            ProjectCard(
                                model: model, project: project,
                                select: { model.selection = .session($0) },
                                newSession: { model.openNewSession(project: project.name) })
                        }
                    }
                }
            }
            .padding(.top, 28)
            .padding(.horizontal, 32)
            .padding(.bottom, 40)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// The title, what Home is for, and its two actions.
private struct HomeHeader: View {
    let canStartSession: Bool
    let addProject: () -> Void
    let newSession: () -> Void

    var body: some View {
        HStack(alignment: .bottom, spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                Text("Today's dailies")
                    .font(.system(size: 26, weight: .bold))
                    .tracking(-0.52)
                    .accessibilityAddTraits(.isHeader)
                Text(
                    "Every worktree session is a running copy of your app. Open it in your browser, judge it, keep it or cut it."
                )
                .font(.system(size: 14))
                .lineSpacing(4)
                .foregroundStyle(Color(.textMuted))
                .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: 640, alignment: .leading)
            Spacer(minLength: 0)
            HStack(spacing: 10) {
                Button("Add project", action: addProject)
                    .buttonStyle(.secondary)
                Button(action: newSession) {
                    Label("New session", systemImage: "plus")
                }
                .buttonStyle(.primary)
                .disabled(!canStartSession)
            }
        }
    }
}

/// One session whose agent needs input, with the way to its agent terminal.
private struct NeedsInputBanner: View {
    let entry: NeedsInputView
    let openTerminal: () -> Void

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            StateDot(colour: .amber)
            // 4pt apart, near the prototype's 1.5 line height.
            VStack(alignment: .leading, spacing: 4) {
                Text(entry.message)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Color(.textPrimary))
                Text("Answer it in the session's agent terminal.")
                    .font(.system(size: 13))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Button("Open terminal", action: openTerminal)
                .buttonStyle(.primary.height(36))
        }
        .padding(.vertical, 14)
        .padding(.horizontal, 18)
        .box(.warning)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Needs your attention")
    }
}

/// What Home says with no projects.
private struct EmptyHome: View {
    let addProject: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("No projects yet").font(.system(size: 16, weight: .semibold))
            Text("Add a git repository as a project to start sessions of it.")
                .font(.system(size: 13))
                .foregroundStyle(Color(.textMuted))
            Button("Add project", action: addProject)
                .buttonStyle(.primary)
                .padding(.top, 4)
        }
        .padding(.vertical, 16)
        .padding(.horizontal, 18)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }
}

/// A project's card. While the pointer is over it, Remove Project…'s ✕ shows in its top
/// right corner.
private struct ProjectCard: View {
    let model: HostModel
    let project: ProjectOverviewView
    let select: (String) -> Void
    let newSession: () -> Void
    @State private var isHovering = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ProjectCardHeader(name: project.name, path: project.mainCheckout.path)
            ProjectChips(project: project)
            Hairline()
            MainCheckoutCardRow(mainCheckout: project.mainCheckout) {
                await model.openMainCheckout(project: project.name)
            }
            Hairline(.lineRow)
            ForEach(project.sessions, id: \.session) { session in
                SessionCardRow(session: session) {
                    select(session.session)
                } open: {
                    await model.openInBrowser(session: session.session)
                }
                Hairline(.lineRow)
            }
            if project.sessions.isEmpty {
                Text("No sessions yet")
                    .font(.system(size: 13))
                    .foregroundStyle(Color(.textMuted))
                    .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
                    .cardRowPadding()
                Hairline(.lineRow)
            }
            Button(action: newSession) {
                Text("+ New session in \(project.name)")
                    .font(.system(size: 13, weight: .medium))
                    .lineLimit(1)
                    .padding(.horizontal, 18)
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            }
            .buttonStyle(.accentLink)
        }
        .card()
        .overlay(alignment: .topTrailing) {
            RemoveProjectButton(project: project.name, isShown: isHovering) {
                model.askToRemoveProject(project.name)
            }
            .padding(8)
        }
        .onHover { isHovering = $0 }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(project.name)
        .accessibilityAction(named: "Remove Project…") { model.askToRemoveProject(project.name) }
    }
}

/// Remove Project…'s ✕ on a project's card. Hidden, it can't be clicked; VoiceOver, which
/// can't hover, reaches Remove Project… through the card's action instead.
private struct RemoveProjectButton: View {
    let project: String
    let isShown: Bool
    let remove: () -> Void

    var body: some View {
        Button(action: remove) {
            Label("Remove \(project)…", systemImage: "xmark")
                .font(.system(size: 12, weight: .semibold))
        }
        .buttonStyle(.close)
        .help("Remove \(project) from Dailies; its folder stays on disk")
        .opacity(isShown ? 1 : 0)
        .allowsHitTesting(isShown)
    }
}

/// The project's name and where it is.
private struct ProjectCardHeader: View {
    let name: String
    let path: String

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text(name)
                .font(.system(size: 16, weight: .semibold))
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            Text(tilde(path))
                .font(.system(size: 12).monospaced())
                .foregroundStyle(Color(.textMuted))
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .padding(.top, 16)
        .padding(.leading, 18)
        // Room for Remove Project…'s ✕ over the card's corner: 36pt and its 8pt margin.
        .padding(.trailing, 44)
        .padding(.bottom, 10)
    }
}

/// What Dailies knows of the project: its preset, database and process source, wrapping
/// onto more lines as the card narrows.
private struct ProjectChips: View {
    let project: ProjectOverviewView

    var body: some View {
        let chips = [project.preset.map { "\($0) preset" }, project.database, project.processSource]
            .compactMap { $0 }
        if !chips.isEmpty {
            WrappingHStack(spacing: 6, lineSpacing: 6) {
                ForEach(chips, id: \.self) { Text($0).badge() }
            }
            .padding(.horizontal, 18)
            .padding(.bottom, 14)
        }
    }
}

extension View {
    /// A card row's padding: 10pt above and below, 18pt before, 12pt after the open button.
    fileprivate func cardRowPadding() -> some View {
        padding(.top, 10).padding(.bottom, 10).padding(.leading, 18).padding(.trailing, 12)
    }
}

/// Not selectable: Dailies doesn't run the main checkout. Opens its main checkout URL, when
/// the project has one.
private struct MainCheckoutCardRow: View {
    let mainCheckout: MainCheckoutView
    let open: () async -> Void

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "house").foregroundStyle(Color(.textMuted))
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 4) {
                    Text("Main checkout").font(.system(size: 13, weight: .semibold))
                    if let branch = mainCheckout.branch {
                        Text(branch)
                            .font(.system(size: 12).monospaced())
                            .foregroundStyle(Color(.textFaint))
                            .lineLimit(1)
                    }
                }
                if let problem = mainCheckout.problem {
                    Text(problem)
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.signalDanger))
                        .lineLimit(1)
                }
                if let url = mainCheckout.url {
                    Text(url)
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.textMuted))
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Text("Run by you")
                .font(.system(size: 12))
                .foregroundStyle(Color(.textFaint))
                .fixedSize()
            if let url = mainCheckout.url {
                OpenInBrowserButton(url: url, open: open)
            }
        }
        .frame(minHeight: 36)
        .cardRowPadding()
        .background(Color(.surfaceRowPinned))
        .accessibilityElement(children: .contain)
    }
}

/// A session's row, with its open-in-browser icon when it has a session URL.
private struct SessionCardRow: View {
    let session: SessionRowView
    let select: () -> Void
    let open: () async -> Void

    var body: some View {
        HStack(spacing: 12) {
            row
            if let url = session.url {
                OpenInBrowserButton(url: url, open: open)
            }
        }
        .cardRowPadding()
    }

    private var row: some View {
        Button(action: select) {
            HStack(spacing: 12) {
                StateDot(colour: session.state.colour)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(alignment: .firstTextBaseline, spacing: 4) {
                        Text(session.name)
                            .font(.system(size: 13, weight: .semibold))
                            .lineLimit(1)
                            .truncationMode(.middle)
                        Text(session.mode)
                            .font(.system(size: 11))
                            .foregroundStyle(Color(.textFaint))
                    }
                    Text([session.detail, session.url.map(withoutScheme)].compactMap { $0 }.joined(separator: " · "))
                        .font(.system(size: 12))
                        .foregroundStyle(Color(.textMuted))
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Text(session.state.label)
                    .font(.system(size: 12))
                    .foregroundStyle(session.state.colour.textColor)
                    .fixedSize()
            }
            .frame(minHeight: 36)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
    }
}

#Preview("Home") {
    HomeView(model: PreviewData.model(), overview: PreviewData.overview)
        .frame(width: 900, height: 600)
        .background(Color(.surfaceApp))
}

#Preview("Remove project button") {
    HStack(spacing: 16) {
        RemoveProjectButton(project: "shop", isShown: true) {}
    }
    .padding(24)
    .background(Color(.surfacePanel))
}

#Preview("Home, no projects") {
    HomeView(model: PreviewData.model(), overview: OverviewView(projects: [], needingInput: []))
        .frame(width: 900, height: 400)
        .background(Color(.surfaceApp))
}

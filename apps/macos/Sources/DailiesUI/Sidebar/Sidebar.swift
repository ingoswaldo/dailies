import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The sidebar (prototype screen 01): "Dailies", which shows Home, then each project with its
/// main checkout and its sessions, and Add project and Settings at the bottom. Only Home and
/// sessions can be selected; the up and down arrow keys move between them while the sidebar
/// has focus.
struct Sidebar: View {
    let model: HostModel
    let overview: OverviewView
    @FocusState private var isFocused: Bool

    var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: 2) {
                        BrandRow(isSelected: model.selection == .home) { select(.home) }
                            .id(Selection.home)
                        ProjectsCaption()
                        ForEach(overview.projects, id: \.name) { project in
                            SidebarProject(model: model, project: project, selection: model.selection, select: select)
                        }
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 16)
                }
                .onChange(of: model.selection) { _, selection in
                    proxy.scrollTo(selection)
                }
            }
            SidebarFooter { model.isAddingProject = true }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(Color(.surfaceSidebar))
        .edgeBorder(.trailing)
        .focusable()
        .focused($isFocused)
        .focusEffectDisabled()
        .onMoveCommand { direction in
            switch direction {
            case .up: model.moveSelection(by: -1)
            case .down: model.moveSelection(by: 1)
            default: break
            }
        }
    }

    /// Selects `selection` and takes the arrow keys, as clicking a list row does: the rows
    /// are buttons, which don't pass focus on to the sidebar by themselves.
    private func select(_ selection: Selection) {
        model.selection = selection
        isFocused = true
    }
}

/// "Dailies" with the Branch D mark; it shows Home. It highlights like a session row on hover
/// and while Home is open, and then shows a Home pill, so it reads as the way Home.
private struct BrandRow: View {
    let isSelected: Bool
    let select: () -> Void

    var body: some View {
        Button(action: select) {
            HStack(spacing: 10) {
                LogoMark().frame(width: 22, height: 22)
                Text("Dailies").font(.system(size: 16, weight: .bold))
            }
        }
        .buttonStyle(BrandRowStyle(isSelected: isSelected))
        .padding(.bottom, 12)
        .accessibilityLabel("Dailies, Home")
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
}

/// The brand row's highlight and Home pill, which show on hover and while Home is open.
private struct BrandRowStyle: ButtonStyle {
    let isSelected: Bool

    func makeBody(configuration: Configuration) -> some View {
        BrandRowBody(isSelected: isSelected, configuration: configuration)
    }
}

private struct BrandRowBody: View {
    let isSelected: Bool
    let configuration: ButtonStyleConfiguration
    @State private var isHovered = false

    var body: some View {
        let isHighlighted = isHovered || configuration.isPressed
        HStack(spacing: 8) {
            configuration.label
                .frame(maxWidth: .infinity, alignment: .leading)
            if isSelected || isHighlighted {
                HomePill()
            }
        }
        .foregroundStyle(Color(isSelected ? .textSelected : .textPrimary))
        .padding(.horizontal, 8)
        .frame(minHeight: 40)
        .sidebarRowBackground(isSelected: isSelected, isHighlighted: isHighlighted)
        .onHover { isHovered = $0 }
    }
}

/// "⌂ Home" in amber on a translucent amber capsule. Decorative: the row's label says Home.
private struct HomePill: View {
    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: "house")
                .font(.system(size: 9, weight: .semibold))
            Text("Home")
                .font(.system(size: 11, weight: .semibold))
        }
        .foregroundStyle(Color(.accentText))
        .padding(.leading, 6)
        .padding(.trailing, 8)
        .padding(.vertical, 2)
        .background(Color(.accentWash), in: Capsule())
        .accessibilityHidden(true)
    }
}

private struct ProjectsCaption: View {
    var body: some View {
        Text("Projects")
            .font(.system(size: 11))
            .tracking(0.88)
            .textCase(.uppercase)
            .foregroundStyle(Color(.textFaint))
            .padding(.horizontal, 8)
            .padding(.top, 4)
            .padding(.bottom, 6)
            .accessibilityAddTraits(.isHeader)
    }
}

/// One project: its header, its main checkout and its sessions, 10pt above the next.
private struct SidebarProject: View {
    let model: HostModel
    let project: ProjectOverviewView
    let selection: Selection
    let select: (Selection) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ProjectHeader(project: project)
                .contextMenu {
                    Button("Remove Project…") { model.askToRemoveProject(project.name) }
                }
            MainCheckoutRow(mainCheckout: project.mainCheckout) {
                await model.openMainCheckout(project: project.name)
            }
            ForEach(project.sessions, id: \.session) { session in
                let row = Selection.session(session.session)
                SessionSidebarRow(session: session, isSelected: selection == row) {
                    select(row)
                } open: {
                    await model.openInBrowser(session: session.session)
                }
                .id(row)
            }
        }
        .padding(.bottom, 10)
    }
}

/// Add project, then Settings, pinned to the bottom while the projects scroll. Settings opens
/// the Settings window (⌘,).
private struct SidebarFooter: View {
    let addProject: () -> Void

    var body: some View {
        VStack(spacing: 2) {
            Button(action: addProject) {
                Label("Add project", systemImage: "plus")
            }
            SettingsLink {
                Label("Settings", systemImage: "gearshape")
            }
        }
        .labelStyle(SidebarFooterLabelStyle())
        .buttonStyle(.sidebarRow())
        .padding(.top, 10)
        .edgeBorder(.top)
        .padding(.horizontal, 12)
        .padding(.bottom, 16)
    }
}

private struct ProjectHeader: View {
    let project: ProjectOverviewView

    var body: some View {
        HStack {
            Text(project.name)
                .font(.system(size: 13, weight: .semibold))
                .lineLimit(1)
            Spacer()
            if let preset = project.preset {
                // The stack, as the prototype names it: "Laravel".
                Text(preset.capitalized)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(Color(.textFaint))
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// Not selectable: Dailies doesn't run the main checkout. Opens its main checkout URL, when
/// the project has one.
private struct MainCheckoutRow: View {
    let mainCheckout: MainCheckoutView
    let open: () async -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "house")
            Text("Main checkout")
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            // Its URL keeps its room: "Main checkout" gives way first, as in the prototype.
            Text(mainCheckout.label)
                .font(.system(size: 11))
                .foregroundStyle(Color(.textFaint))
                .lineLimit(1)
                .truncationMode(.middle)
                .layoutPriority(1)
            if let url = mainCheckout.url {
                OpenInBrowserButton(url: url, isCompact: true, open: open)
            }
        }
        .font(.system(size: 13))
        .foregroundStyle(Color(.textMuted))
        .padding(.leading, 14)
        .padding(.trailing, 8)
        .frame(minHeight: 34)
        .contentShape(Rectangle())
        .help(mainCheckout.branch.map { "On \($0), run by you" } ?? "Run by you")
        .accessibilityElement(children: .combine)
    }
}

/// A session's row, with its open-in-browser icon when it has a session URL.
private struct SessionSidebarRow: View {
    let session: SessionRowView
    let isSelected: Bool
    let select: () -> Void
    let open: () async -> Void

    var body: some View {
        Button(action: select) {
            HStack(spacing: 8) {
                StateDot(colour: session.state.colour)
                VStack(alignment: .leading, spacing: 2) {
                    Text(session.name)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    // The row state in words, in its dot's colour, as on Linux. The row's
                    // accessibility value says it, so VoiceOver reads it once.
                    Text(session.state.label)
                        .font(.system(size: 11))
                        .foregroundStyle(session.state.colour.textColor)
                        .lineLimit(1)
                        .accessibilityHidden(true)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if session.isPullRequestMerged {
                    Image(systemName: "arrow.triangle.merge")
                        .font(.system(size: 11))
                        .foregroundStyle(Color(.stateBlueDot))
                        .help("Its pull request is merged: ready to Keep")
                        .accessibilityLabel("Pull request merged, ready to Keep")
                }
                Text(session.mode)
                    .font(.system(size: 11))
                    .foregroundStyle(Color(.textFaint))
                    .fixedSize()
            }
            .padding(.leading, 14)
            // Room for the icon (20pt and its 8pt margin), which sits over the row so the
            // row keeps its highlight.
            .padding(.trailing, session.url == nil ? 8 : 32)
            .padding(.vertical, 6)
            .frame(minHeight: 34)
        }
        .buttonStyle(.sidebarRow(isSelected: isSelected))
        // The state, as the row's value rather than part of its label.
        .accessibilityElement(children: .combine)
        .accessibilityValue(session.state.label)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .overlay(alignment: .trailing) {
            if let url = session.url {
                OpenInBrowserButton(url: url, isCompact: true, open: open)
                    .padding(.trailing, 8)
            }
        }
    }
}

/// The prototype's `.sidefoot a`: icon and title 10pt apart, 36pt tall.
private struct SidebarFooterLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 10) {
            configuration.icon.frame(width: 16)
            configuration.title
        }
        .padding(.horizontal, 8)
        .frame(minHeight: 36)
    }
}

#Preview("Sidebar") {
    Sidebar(model: PreviewData.model(), overview: PreviewData.overview)
        .frame(width: 260, height: 520)
}

#Preview("Brand row") {
    VStack(alignment: .leading, spacing: 0) {
        BrandRow(isSelected: false) {}
        BrandRow(isSelected: true) {}
    }
    .padding(12)
    .frame(width: 260)
    .background(Color(.surfaceSidebar))
}

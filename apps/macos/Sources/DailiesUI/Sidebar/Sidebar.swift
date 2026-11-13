import DailiesBindings
import DailiesDesign
import DailiesModel
import SwiftUI

/// The sidebar (prototype screen 01): "Dailies", which shows Home, then each project with its
/// main checkout and its sessions, and Add project at the bottom. Only Home and sessions can
/// be selected; the up and down arrow keys move between them while the sidebar has focus.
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
                            SidebarProject(project: project, selection: model.selection, select: select)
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

/// "Dailies" with its amber film strip; it shows Home.
private struct BrandRow: View {
    let isSelected: Bool
    let select: () -> Void

    var body: some View {
        Button(action: select) {
            HStack(spacing: 10) {
                Image(systemName: "film")
                    .font(.system(size: 17))
                    .foregroundStyle(Color(.accentLogo))
                Text("Dailies").font(.system(size: 16, weight: .bold))
            }
            .padding(.horizontal, 8)
            .padding(.top, 4)
            .padding(.bottom, 16)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Dailies, Home")
        .accessibilityAddTraits(isSelected ? .isSelected : [])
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
    let project: ProjectOverviewView
    let selection: Selection
    let select: (Selection) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ProjectHeader(project: project)
            MainCheckoutRow(mainCheckout: project.mainCheckout)
            ForEach(project.sessions, id: \.session) { session in
                let row = Selection.session(session.session)
                SessionSidebarRow(session: session, isSelected: selection == row) { select(row) }
                    .id(row)
            }
        }
        .padding(.bottom, 10)
    }
}

/// Pinned to the bottom. Settings joins Add project with #65.
private struct SidebarFooter: View {
    let addProject: () -> Void

    var body: some View {
        VStack(spacing: 2) {
            Button(action: addProject) {
                Label("Add project", systemImage: "plus")
                    .labelStyle(SidebarFooterLabelStyle())
            }
            .buttonStyle(.sidebarRow())
        }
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

/// Not selectable: Dailies doesn't run the main checkout.
private struct MainCheckoutRow: View {
    let mainCheckout: MainCheckoutView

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

private struct SessionSidebarRow: View {
    let session: SessionRowView
    let isSelected: Bool
    let select: () -> Void

    var body: some View {
        Button(action: select) {
            HStack(spacing: 8) {
                StateDot(colour: session.state.colour)
                Text(session.name)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(session.mode)
                    .font(.system(size: 11))
                    .foregroundStyle(Color(.textFaint))
                    .fixedSize()
            }
            .padding(.leading, 14)
            .padding(.trailing, 8)
            .frame(minHeight: 34)
        }
        .buttonStyle(.sidebarRow(isSelected: isSelected))
        // The dot shows the state only by colour: say it too.
        .accessibilityElement(children: .combine)
        .accessibilityValue(session.state.label)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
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

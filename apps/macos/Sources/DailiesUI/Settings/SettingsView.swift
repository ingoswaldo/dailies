import DailiesDesign
import DailiesModel
import SwiftUI

/// The sections of the Settings window, in the order its list shows them. A new section is
/// a new case and its view in `SettingsView.detail`.
enum SettingsSection: String, CaseIterable, Identifiable {
    case agents
    case browser
    case domains
    case general

    var id: Self { self }

    var title: String {
        switch self {
        case .agents: "Agents"
        case .browser: "Browser"
        case .domains: "Domains & HTTPS"
        case .general: "General"
        }
    }
}

/// The Settings window (prototype screen 12): the list of sections, and the one picked.
public struct SettingsView: View {
    let model: HostModel
    @State private var section = SettingsSection.agents

    public init(model: HostModel) {
        self.model = model
    }

    public var body: some View {
        HStack(spacing: 0) {
            SettingsSidebar(selection: $section)
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    detail
                }
                .padding(.horizontal, 32)
                .padding(.vertical, 28)
                .frame(maxWidth: 980, alignment: .leading)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Color(.surfaceApp))
        }
        .frame(minWidth: 960, idealWidth: 1040, minHeight: 460, idealHeight: 580)
    }

    @ViewBuilder private var detail: some View {
        switch section {
        case .agents: AgentsSection(model: model)
        case .browser: BrowserSection(model: model)
        case .domains: DomainsSection(model: model)
        case .general: GeneralSection(model: model)
        }
    }
}

/// The list of sections down the window's side, as the main window's sidebar looks.
private struct SettingsSidebar: View {
    @Binding var selection: SettingsSection

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("SETTINGS")
                .font(.system(size: 11, weight: .semibold))
                .kerning(0.6)
                .foregroundStyle(Color(.textFaint))
                .padding(.horizontal, 10)
                .padding(.bottom, 6)
                .accessibilityAddTraits(.isHeader)
            ForEach(SettingsSection.allCases) { section in
                Button { selection = section } label: {
                    Text(section.title)
                        .padding(.horizontal, 10)
                        .frame(height: 34)
                }
                .buttonStyle(.sidebarRow(isSelected: selection == section))
                .accessibilityAddTraits(selection == section ? .isSelected : [])
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 20)
        .frame(width: 200)
        .frame(maxHeight: .infinity, alignment: .top)
        .background(Color(.surfaceSidebar))
        .edgeBorder(.trailing)
    }
}

#Preview("Settings") {
    SettingsView(model: PreviewData.model(agents: .loaded(PreviewData.agents)))
}

import DailiesBindings
import DailiesModel
import SwiftUI

/// File › Remove Project: one item per project, each opening Remove Project…'s alert. The
/// sidebar selects only Home and sessions, so the menu names the project.
public struct RemoveProjectMenu: View {
    let model: HostModel

    public init(model: HostModel) {
        self.model = model
    }

    public var body: some View {
        Menu("Remove Project") {
            ForEach(model.projects, id: \.name) { project in
                Button("\(project.name)…") { model.askToRemoveProject(project.name) }
            }
        }
        .disabled(model.projects.isEmpty)
    }
}

#Preview("Remove project menu") {
    VStack(alignment: .leading) {
        RemoveProjectMenu(model: PreviewData.model())
    }
    .padding()
}

import DailiesBindings
import DailiesModel
import SwiftUI

/// Remove Project… (PR-6): confirms removing a project from Dailies, whose folder stays on
/// disk, or names the sessions to keep, cut or end first. Then says why the core refused,
/// if it did.
struct RemoveProjectAlert: ViewModifier {
    @Bindable var model: HostModel

    func body(content: Content) -> some View {
        content
            .alert(
                Text(title),
                isPresented: Binding(
                    get: { model.removingProject != nil },
                    set: { if !$0 { model.removingProject = nil } }),
                presenting: model.removingProject
            ) { request in
                if request.sessions.isEmpty {
                    Button("Remove", role: .destructive) {
                        Task { await model.removeProject(request.project) }
                    }
                    Button("Cancel", role: .cancel) {}
                } else {
                    Button("OK") {}
                }
            } message: { request in
                Text(message(request))
            }
            .alert(
                "Couldn't remove the project",
                isPresented: Binding(
                    get: { model.removeProblem != nil },
                    set: { if !$0 { model.removeProblem = nil } })
            ) {
                Button("OK") { model.removeProblem = nil }
            } message: {
                Text(model.removeProblem ?? "")
            }
    }

    private var title: String {
        guard let request = model.removingProject else { return "" }
        return request.sessions.isEmpty
            ? "Remove “\(request.project)” from Dailies?"
            : "“\(request.project)” still has sessions"
    }

    private func message(_ request: ProjectRemovalRequest) -> String {
        if request.sessions.isEmpty {
            return "Dailies forgets the project. Its folder stays on disk as it is:\n\(request.path)"
        }
        let them = request.sessions.count == 1 ? "it" : "them"
        return "Keep, cut or end \(them) before removing the project: "
            + request.sessions.formatted(.list(type: .and)) + "."
    }
}

extension View {
    /// Shows Remove Project…'s alerts for `model`.
    func removeProjectAlert(model: HostModel) -> some View {
        modifier(RemoveProjectAlert(model: model))
    }
}

#Preview("Remove project") {
    let model = PreviewData.model()
    model.askToRemoveProject(PreviewData.project.name)
    return Color.clear
        .frame(width: 480, height: 320)
        .removeProjectAlert(model: model)
}

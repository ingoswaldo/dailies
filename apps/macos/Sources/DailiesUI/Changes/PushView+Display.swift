import DailiesBindings

extension PushView {
    /// "Push 3 commits to origin", "Push to origin" for a branch the remote has all of but
    /// that has no upstream yet, or "Push" when Dailies refuses.
    var label: String {
        guard let remote else { return "Push" }
        return commits > 0 ? "Push \(counted(Int(commits), "commit")) to \(remote)" : "Push to \(remote)"
    }

    /// What Push does, or why it can't.
    var help: String {
        refused ?? (hasUpstream ? "Push \(branch) to its upstream" : "Push \(branch) and set its upstream")
    }
}

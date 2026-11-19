# In pull-request projects, Keep never merges

A project's landing mode is `merge` or `pull-request`. In a `pull-request` project the session branch reaches its base branch only through a pull request on the code host, reviewed and merged there. Keep in such a project merges nothing: it is enabled once the code host, asked through `gh` or `glab`, reports the session's pull request merged, and it then only removes the owned resources the user picks. A reader might expect Keep to always merge, since it does in `merge` projects; we chose not to because a team that reviews through pull requests must not have Dailies land work behind the review, and the session has to stay open during review so its agent can answer the comments in a running environment.

## Considered Options

- **Keep opens the pull request and removes the session.** Rejected: review comments would land on a session that no longer runs, and the agent that wrote the change would be gone.
- **Keep merges locally after the pull request is approved.** Rejected: it races the code host's own merge and bypasses its checks.
- **No landing mode; Cut after the merge.** Rejected: Cut compares with the local base branch, which Dailies never fetches, so it would report merged work as lost.

## Consequences

- Keep refuses while the session has uncommitted changes or unpushed commits, as they are in no pull request. When `gh` or `glab` is missing or the code host can't be reached, Keep asks the user to confirm the merge instead of refusing.
- Dailies never deletes the remote branch, in either landing mode: it is not an owned resource.
- The pull request's state is read when the session is opened, after Dailies' own push or pull request, and when the user refreshes; Dailies does not poll the code host.

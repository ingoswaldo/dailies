//! Whether a new worktree session would run commands from a config the user hasn't seen.
//! Setup reads `.dailies.toml` from the worktree, so an existing branch, such as a
//! teammate's, brings its own hooks and processes. Adding the project trusted the main
//! checkout's file, not that one, so a branch whose file differs needs the user's consent.
//! Creating a session and previewing one both ask here.

use dailies_domain::config::FILE;

use super::session_branch::{Checkout, git_failed};
use super::show_config::config_failed;
use crate::api::ApiError;
use crate::app::Core;
use crate::store::ProjectRow;
use crate::{config, git};

/// What the user should know before a session of `project` on `branch`, from `base`, which
/// `checkout` gives its branch, runs the branch's `.dailies.toml`. `None` when that is the
/// main checkout's file, as it is now or as last committed there, or there is none to run.
pub(crate) async fn warning(
    core: &Core,
    project: &ProjectRow,
    branch: &str,
    base: &str,
    checkout: &Checkout,
) -> Result<Option<String>, ApiError> {
    let repo = &project.path;
    let committed = async |revision: &str| {
        git::file_at(&core.host_env, repo, revision, FILE)
            .await
            .map_err(|error| git_failed(&error))
    };
    let revision = checkout.revision(branch, base);
    let Some(theirs) = committed(&revision).await? else {
        return Ok(None);
    };
    let now = config::read_text(&repo.join(FILE))
        .await
        .map_err(|error| config_failed(&error))?;
    if now.is_some_and(|now| now.trim() == theirs)
        || committed("HEAD").await?.is_some_and(|head| head == theirs)
    {
        return Ok(None);
    }
    Ok(Some(format!(
        "{} has its own {FILE}, different from the main checkout's. The commands in it run \
         on this computer as you. Read it first: `git show {}`.",
        checkout.committed_to(branch, base),
        shell_quoted(&format!("{revision}:{FILE}"))
    )))
}

/// `text` as one word for a shell. Git allows `;`, `$` and more in a branch's name, and the
/// user may paste the command that has it.
fn shell_quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_name_stays_one_word_in_the_command_shown() {
        assert_eq!(shell_quoted("a;$(id):f"), "'a;$(id):f'");
        assert_eq!(shell_quoted("a';id;':f"), r"'a'\'';id;'\'':f'");
    }
}

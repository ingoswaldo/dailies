//! Destructive actions (NF-6): Dailies removes only owned resources, says exactly what
//! removing them loses, and never drops the main checkout's database.

use std::error::Error;
use std::fmt;
use std::path::PathBuf;

use crate::database::DbRef;
use crate::session::{OwnedResource, ResourceKind};
use crate::session_url::https_url;

/// The order a cut removes a session's owned resources in: newest first, the reverse of
/// the order setup created them, so nothing is removed while something made after it
/// still needs it.
pub fn removal_order(owned: &[OwnedResource]) -> impl Iterator<Item = &OwnedResource> {
    owned.iter().rev()
}

/// A commit on a session's branch that a cut loses: neither its base branch nor any remote
/// branch has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// The commit's abbreviated hash.
    pub id: String,
    pub subject: String,
}

/// What git could list about part of a session's work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listing<T> {
    Listed(Vec<T>),
    /// Git couldn't say, for this reason. The cut loses whatever is there all the same.
    Unknown(String),
}

impl<T> Default for Listing<T> {
    /// Nothing listed, as for a branch or worktree that is already gone.
    fn default() -> Self {
        Self::Listed(Vec::new())
    }
}

/// What git says about a session's work, as of now.
#[derive(Debug, Clone, Copy)]
pub struct SessionWork<'a> {
    pub base_branch: &'a str,
    /// The branch's commits that neither the base branch nor any remote branch has, as the
    /// last fetch left them, newest first.
    pub lost: &'a Listing<Commit>,
    /// The remote branches the session's branch was pushed to, such as `origin/feat-x`: a
    /// cut leaves them, and any pull request, on the remote.
    pub pushed: &'a [String],
    /// The worktree's files with changes that aren't committed, untracked ones included and
    /// ignored ones left out, relative to the worktree.
    pub uncommitted: &'a Listing<String>,
}

/// One thing cutting a session loses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loss {
    /// The session URL stops answering.
    SessionUrl(String),
    /// The session database is deleted or dropped.
    Database(DbRef),
    /// The worktree is removed, with the changes in it that aren't committed.
    Worktree {
        path: PathBuf,
        uncommitted: Listing<String>,
    },
    /// The branch is deleted, with the commits on it that neither its base branch nor any
    /// remote branch has. The remote branches it was pushed to stay.
    Branch {
        name: String,
        base_branch: String,
        lost: Listing<Commit>,
        pushed: Vec<String>,
    },
    /// An ownership record Dailies can't read; the cut tries to remove it all the same.
    Unreadable(OwnedResource),
}

/// The exact list of what cutting a session loses (NF-6): one entry for each of its
/// `owned` resources and nothing else, in [`removal_order`], with the commits and changes
/// in `work` that go with its branch and worktree. Its session URL is served on
/// `proxy_port`.
pub fn losses(owned: &[OwnedResource], work: &SessionWork<'_>, proxy_port: u16) -> Vec<Loss> {
    removal_order(owned)
        .map(|resource| match resource.kind {
            ResourceKind::Route => Loss::SessionUrl(https_url(&resource.name, proxy_port)),
            ResourceKind::Database => resource
                .name
                .parse()
                .map_or_else(|_| Loss::Unreadable(resource.clone()), Loss::Database),
            ResourceKind::Worktree => Loss::Worktree {
                path: PathBuf::from(&resource.name),
                uncommitted: work.uncommitted.clone(),
            },
            ResourceKind::Branch => Loss::Branch {
                name: resource.name.clone(),
                base_branch: work.base_branch.to_owned(),
                lost: work.lost.clone(),
                pushed: work.pushed.to_vec(),
            },
        })
        .collect()
}

/// The databases a MySQL server keeps for itself.
const SYSTEM_DATABASES: [&str; 4] = ["mysql", "sys", "information_schema", "performance_schema"];

/// Whether Dailies may drop `owned`, a session database that an ownership record names, on
/// the server where `main` is the main checkout's database. The ownership record is what
/// allows it; this double-checks that the record can't name main's database, or one of the
/// server's own, whatever went wrong. Names are compared ignoring letter case, as servers
/// on macOS do.
pub fn may_drop_database(owned: &str, main: &str) -> Result<(), DropRefused> {
    if owned.eq_ignore_ascii_case(main) {
        return Err(DropRefused::MainDatabase(owned.to_owned()));
    }
    if SYSTEM_DATABASES
        .iter()
        .any(|system| owned.eq_ignore_ascii_case(system))
    {
        return Err(DropRefused::SystemDatabase(owned.to_owned()));
    }
    Ok(())
}

/// Why Dailies won't drop a database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropRefused {
    /// It is the main checkout's database.
    MainDatabase(String),
    /// It is one the server keeps for itself.
    SystemDatabase(String),
}

impl fmt::Display for DropRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MainDatabase(name) => write!(
                f,
                "the database {name} is the main checkout's, so Dailies doesn't drop it"
            ),
            Self::SystemDatabase(name) => write!(
                f,
                "the database {name} is the server's own, so Dailies doesn't drop it"
            ),
        }
    }
}

impl Error for DropRefused {}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(kind: ResourceKind, name: &str) -> OwnedResource {
        OwnedResource {
            kind,
            name: name.to_owned(),
        }
    }

    const WORKTREE: &str = "/home/me/.dailies/worktrees/shop/feat-x";

    #[test]
    fn the_loss_list_names_each_owned_resource_newest_first_as_the_cut_removes_them() {
        let records = [
            owned(ResourceKind::Branch, "feat-x"),
            owned(ResourceKind::Worktree, WORKTREE),
            owned(
                ResourceKind::Database,
                &format!("{WORKTREE}/database/database.sqlite"),
            ),
            owned(ResourceKind::Route, "feat-x.shop.localhost"),
        ];
        let work = SessionWork {
            base_branch: "main",
            lost: &Listing::default(),
            pushed: &[],
            uncommitted: &Listing::default(),
        };

        let losses = losses(&records, &work, 7443);

        assert_eq!(
            losses,
            [
                Loss::SessionUrl("https://feat-x.shop.localhost:7443".to_owned()),
                Loss::Database(DbRef::SqliteFile(PathBuf::from(format!(
                    "{WORKTREE}/database/database.sqlite"
                )))),
                Loss::Worktree {
                    path: PathBuf::from(WORKTREE),
                    uncommitted: Listing::default(),
                },
                Loss::Branch {
                    name: "feat-x".to_owned(),
                    base_branch: "main".to_owned(),
                    lost: Listing::default(),
                    pushed: Vec::new(),
                },
            ]
        );
    }

    #[test]
    fn the_branch_loses_its_unpushed_commits_and_the_worktree_its_uncommitted_files_known_or_not() {
        let records = [
            owned(ResourceKind::Branch, "feat-x"),
            owned(ResourceKind::Worktree, WORKTREE),
        ];
        let lost = Listing::Listed(vec![Commit {
            id: "1a2b3c4".to_owned(),
            subject: "add the cart".to_owned(),
        }]);
        let uncommitted = Listing::Unknown("its .git file is missing".to_owned());
        let pushed = vec!["origin/feat-x".to_owned()];
        let work = SessionWork {
            base_branch: "develop",
            lost: &lost,
            pushed: &pushed,
            uncommitted: &uncommitted,
        };

        let losses = losses(&records, &work, 443);

        assert_eq!(
            losses,
            [
                Loss::Worktree {
                    path: PathBuf::from(WORKTREE),
                    uncommitted: uncommitted.clone(),
                },
                Loss::Branch {
                    name: "feat-x".to_owned(),
                    base_branch: "develop".to_owned(),
                    lost: lost.clone(),
                    pushed: pushed.clone(),
                },
            ]
        );
    }

    #[test]
    fn only_owned_resources_are_listed_so_a_half_created_session_lists_what_it_made() {
        let records = [owned(ResourceKind::Branch, "feat-x")];
        let uncommitted = Listing::Listed(vec!["notes.txt".to_owned()]);
        let work = SessionWork {
            base_branch: "main",
            lost: &Listing::default(),
            pushed: &[],
            uncommitted: &uncommitted,
        };

        let losses = losses(&records, &work, 7443);

        assert_eq!(
            losses,
            [Loss::Branch {
                name: "feat-x".to_owned(),
                base_branch: "main".to_owned(),
                lost: Listing::default(),
                pushed: Vec::new(),
            }]
        );
        assert_eq!(super::losses(&[], &work, 7443), []);
    }

    #[test]
    fn a_mysql_session_database_is_listed_by_its_server_and_name() {
        let records = [
            owned(ResourceKind::Database, "mysql://127.0.0.1:3306/shop_feat_x"),
            owned(ResourceKind::Database, "mysql://no-port/shop_feat_x"),
        ];
        let work = SessionWork {
            base_branch: "main",
            lost: &Listing::default(),
            pushed: &[],
            uncommitted: &Listing::default(),
        };

        let losses = losses(&records, &work, 7443);

        assert_eq!(
            losses,
            [
                Loss::Unreadable(records[1].clone()),
                Loss::Database(DbRef::Mysql {
                    server: crate::database::Server {
                        host: "127.0.0.1".to_owned(),
                        port: 3306,
                    },
                    name: "shop_feat_x".to_owned(),
                }),
            ]
        );
    }

    #[test]
    fn a_session_database_whose_name_differs_from_mains_may_be_dropped() {
        assert_eq!(may_drop_database("vensure_feat_x", "vensure"), Ok(()));
    }

    #[test]
    fn the_main_checkouts_database_is_never_dropped_whatever_its_letter_case() {
        for owned in ["vensure", "VENSURE", "Vensure"] {
            assert_eq!(
                may_drop_database(owned, "vensure"),
                Err(DropRefused::MainDatabase(owned.to_owned())),
                "{owned}"
            );
        }
    }

    #[test]
    fn the_servers_own_databases_are_never_dropped() {
        for owned in ["mysql", "sys", "information_schema", "PERFORMANCE_SCHEMA"] {
            assert_eq!(
                may_drop_database(owned, "vensure"),
                Err(DropRefused::SystemDatabase(owned.to_owned())),
                "{owned}"
            );
        }
    }

    #[test]
    fn a_refusal_says_what_was_kept() {
        assert_eq!(
            may_drop_database("vensure", "vensure")
                .unwrap_err()
                .to_string(),
            "the database vensure is the main checkout's, so Dailies doesn't drop it"
        );
    }
}

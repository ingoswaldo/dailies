//! Agent definitions (AG-3) and their detection (AG-1) through the core's API.

#![allow(
    clippy::unwrap_used,
    reason = "test helpers panic like tests do; clippy counts only #[test] code"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use dailies_core::api::{AgentEdit, ErrorKind, NewAgent};
use dailies_core::view_models::{AgentView, PromptArgumentView, ResumeArgumentView};
use support::TestHost;

/// An executable script at `<dir>/<name>`, standing in for an agent's command.
fn program(dir: &Path, name: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let file = dir.join(name);
    fs::write(&file, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    file
}

fn new_agent(name: &str, command: &str) -> NewAgent {
    NewAgent {
        name: name.to_owned(),
        command: command.to_owned(),
        arguments: vec!["--model".to_owned(), "sonnet".to_owned()],
        prompt: PromptArgumentView::Flag {
            flag: "--message".to_owned(),
        },
        resume: ResumeArgumentView::None,
    }
}

fn keys(agents: &[AgentView]) -> Vec<&str> {
    agents.iter().map(|agent| agent.key.as_str()).collect()
}

#[tokio::test]
async fn the_four_built_ins_are_listed_first_with_their_prompt_arguments() {
    let host = TestHost::start().await;

    let agents = host.core().agents().await.unwrap();

    assert_eq!(
        keys(&agents),
        ["claude-code", "codex", "gemini-cli", "opencode"]
    );
    assert!(agents.iter().all(|agent| agent.built_in));
    let gemini = &agents[2];
    assert_eq!(gemini.name, "Gemini CLI");
    assert_eq!(gemini.command, "gemini");
    assert_eq!(gemini.arguments, Vec::<String>::new());
    assert_eq!(
        gemini.prompt,
        PromptArgumentView::Flag {
            flag: "-i".to_owned()
        }
    );
    assert_eq!(agents[0].prompt, PromptArgumentView::Positional);
}

#[tokio::test]
async fn a_custom_agent_is_listed_after_the_built_ins_with_where_its_command_was_found() {
    let host = TestHost::start().await;
    let command = program(&host.dir.path().join("bin"), "my-aider");

    let added = host
        .core()
        .add_agent(new_agent("My Aider", command.to_str().unwrap()))
        .await
        .unwrap();
    let agents = host.core().agents().await.unwrap();

    assert_eq!(added.key, "my-aider");
    assert!(!added.built_in);
    assert_eq!(added.found, Some(command.clone()));
    assert_eq!(keys(&agents)[4..], ["my-aider"]);
    assert_eq!(agents[4], added);
    assert_eq!(added.arguments, ["--model", "sonnet"]);
}

#[tokio::test]
async fn a_custom_agent_whose_command_is_missing_is_saved_and_listed_as_not_detected() {
    let host = TestHost::start().await;
    let missing = host.dir.path().join("bin/not-installed-yet");

    let added = host
        .core()
        .add_agent(new_agent("Later", missing.to_str().unwrap()))
        .await
        .unwrap();

    assert_eq!(added.found, None);
    assert_eq!(host.core().agents().await.unwrap()[4].found, None);
}

#[tokio::test]
async fn detection_runs_again_on_every_list() {
    let host = TestHost::start().await;
    let bin = host.dir.path().join("bin");
    let command = bin.join("later");
    host.core()
        .add_agent(new_agent("Later", command.to_str().unwrap()))
        .await
        .unwrap();

    program(&bin, "later");

    assert_eq!(host.core().agents().await.unwrap()[4].found, Some(command));
}

#[tokio::test]
async fn a_custom_agent_can_be_edited_and_keeps_its_key() {
    let host = TestHost::start().await;
    host.core()
        .add_agent(new_agent("Aider", "aider"))
        .await
        .unwrap();

    let edited = host
        .core()
        .edit_agent(
            "aider",
            AgentEdit {
                name: Some("Aider Pro".to_owned()),
                command: Some("aider-pro".to_owned()),
                arguments: Some(vec!["--yes".to_owned()]),
                prompt: Some(PromptArgumentView::None),
                resume: Some(ResumeArgumentView::Latest {
                    arguments: vec!["--restore-chat-history".to_owned()],
                }),
            },
        )
        .await
        .unwrap();

    assert_eq!(edited.key, "aider");
    assert_eq!(edited.name, "Aider Pro");
    assert_eq!(edited.command, "aider-pro");
    assert_eq!(edited.arguments, ["--yes"]);
    assert_eq!(edited.prompt, PromptArgumentView::None);
    assert_eq!(
        edited.resume,
        ResumeArgumentView::Latest {
            arguments: vec!["--restore-chat-history".to_owned()]
        }
    );
    assert_eq!(host.core().agents().await.unwrap()[4], edited);
}

#[tokio::test]
async fn a_custom_agent_keeps_a_resume_argument_by_id_and_can_drop_it() {
    let host = TestHost::start().await;
    let exact = ResumeArgumentView::Exact {
        start_flag: "--session".to_owned(),
        resume_flag: "--resume".to_owned(),
    };
    host.core()
        .add_agent(NewAgent {
            resume: exact.clone(),
            ..new_agent("Aider", "aider")
        })
        .await
        .unwrap();
    let added = host.core().agents().await.unwrap().remove(4);

    let dropped = host
        .core()
        .edit_agent(
            "aider",
            AgentEdit {
                resume: Some(ResumeArgumentView::None),
                ..AgentEdit::default()
            },
        )
        .await
        .unwrap();
    let empty = host
        .core()
        .edit_agent(
            "aider",
            AgentEdit {
                resume: Some(ResumeArgumentView::Latest {
                    arguments: Vec::new(),
                }),
                ..AgentEdit::default()
            },
        )
        .await
        .unwrap_err();

    assert_eq!(added.resume, exact);
    assert_eq!(dropped.resume, ResumeArgumentView::None);
    assert_eq!(empty.kind, ErrorKind::Invalid, "{empty:?}");
}

#[tokio::test]
async fn the_built_ins_resume_their_conversation() {
    let host = TestHost::start().await;

    let agents = host.core().agents().await.unwrap();

    let latest = |arguments: &[&str]| ResumeArgumentView::Latest {
        arguments: arguments
            .iter()
            .map(|&argument| argument.to_owned())
            .collect(),
    };
    let resumes: Vec<&ResumeArgumentView> = agents.iter().map(|agent| &agent.resume).collect();
    assert_eq!(
        resumes,
        [
            &ResumeArgumentView::Exact {
                start_flag: "--session-id".to_owned(),
                resume_flag: "--resume".to_owned(),
            },
            &ResumeArgumentView::Reported {
                resume_flag: "resume".to_owned(),
                without_id: vec!["resume".to_owned()],
            },
            &latest(&["--resume", "latest"]),
            &latest(&["--continue"]),
        ]
    );
}

#[tokio::test]
async fn an_edit_changes_only_what_it_names() {
    let host = TestHost::start().await;
    let added = host
        .core()
        .add_agent(new_agent("Aider", "aider"))
        .await
        .unwrap();

    let edited = host
        .core()
        .edit_agent(
            "aider",
            AgentEdit {
                name: Some("Aider 2".to_owned()),
                ..AgentEdit::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(
        edited,
        AgentView {
            name: "Aider 2".to_owned(),
            ..added
        }
    );
}

#[tokio::test]
async fn a_custom_agent_can_be_removed() {
    let host = TestHost::start().await;
    let command = program(&host.dir.path().join("bin"), "aider");
    host.core()
        .add_agent(new_agent("Aider", command.to_str().unwrap()))
        .await
        .unwrap();

    let removed = host.core().remove_agent("aider").await.unwrap();

    assert_eq!(removed.key, "aider");
    assert_eq!(removed.found, Some(command));
    assert_eq!(keys(&host.core().agents().await.unwrap()).len(), 4);
}

#[tokio::test]
async fn an_edit_that_changes_nothing_is_refused() {
    let host = TestHost::start().await;
    host.core()
        .add_agent(new_agent("Aider", "aider"))
        .await
        .unwrap();

    let error = host
        .core()
        .edit_agent("aider", AgentEdit::default())
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Invalid);
    assert!(error.message.contains("nothing to change"), "{error}");
}

#[tokio::test]
async fn custom_agents_survive_reopening_the_store() {
    let host = TestHost::start().await;
    host.core()
        .add_agent(new_agent("Aider", "aider"))
        .await
        .unwrap();
    let before = host.core().agents().await.unwrap();

    let host = host.restart().await;

    assert_eq!(host.core().agents().await.unwrap(), before);
}

#[tokio::test]
async fn a_name_is_trimmed_and_cannot_be_empty() {
    let host = TestHost::start().await;

    let added = host
        .core()
        .add_agent(new_agent("  Aider  ", "aider"))
        .await
        .unwrap();
    let empty = host
        .core()
        .add_agent(new_agent("   ", "aider"))
        .await
        .unwrap_err();
    let emptied = host
        .core()
        .edit_agent(
            "aider",
            AgentEdit {
                name: Some(String::new()),
                ..AgentEdit::default()
            },
        )
        .await
        .unwrap_err();

    assert_eq!(added.name, "Aider");
    assert_eq!(empty.kind, ErrorKind::Invalid);
    assert!(empty.message.contains("name can't be empty"), "{empty}");
    assert_eq!(emptied.kind, ErrorKind::Invalid);
}

#[tokio::test]
async fn a_name_another_agent_has_is_refused_ignoring_case() {
    let host = TestHost::start().await;
    host.core()
        .add_agent(new_agent("Aider", "aider"))
        .await
        .unwrap();
    host.core()
        .add_agent(new_agent("Goose", "goose"))
        .await
        .unwrap();

    for name in ["aider", "CLAUDE CODE"] {
        let error = host
            .core()
            .add_agent(new_agent(name, "other"))
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Conflict, "{name}");
        assert!(error.message.contains("already an agent named"), "{error}");
    }
    let renamed = host
        .core()
        .edit_agent(
            "goose",
            AgentEdit {
                name: Some("AIDER".to_owned()),
                ..AgentEdit::default()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(renamed.kind, ErrorKind::Conflict);
    // Renaming an agent to its own name in another case is not a clash.
    host.core()
        .edit_agent(
            "goose",
            AgentEdit {
                name: Some("GOOSE".to_owned()),
                ..AgentEdit::default()
            },
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn a_name_whose_key_another_agent_has_is_refused() {
    let host = TestHost::start().await;
    host.core()
        .add_agent(new_agent("My Aider", "aider"))
        .await
        .unwrap();

    let custom = host
        .core()
        .add_agent(new_agent("my-aider", "aider"))
        .await
        .unwrap_err();
    let built_in = host
        .core()
        .add_agent(new_agent("Claude-Code", "claude"))
        .await
        .unwrap_err();

    for error in [custom, built_in] {
        assert_eq!(error.kind, ErrorKind::Conflict);
        assert!(error.message.contains("key"), "{error}");
    }
}

#[tokio::test]
async fn a_renamed_agents_old_key_stays_taken() {
    let host = TestHost::start().await;
    host.core()
        .add_agent(new_agent("Aider", "aider"))
        .await
        .unwrap();
    host.core()
        .edit_agent(
            "aider",
            AgentEdit {
                name: Some("Aider Pro".to_owned()),
                ..AgentEdit::default()
            },
        )
        .await
        .unwrap();

    let error = host
        .core()
        .add_agent(new_agent("Aider", "aider"))
        .await
        .unwrap_err();

    assert_eq!(error.kind, ErrorKind::Conflict);
}

#[tokio::test]
async fn a_built_in_cannot_be_edited_or_removed() {
    let host = TestHost::start().await;

    let edited = host
        .core()
        .edit_agent(
            "claude-code",
            AgentEdit {
                arguments: Some(vec!["--verbose".to_owned()]),
                ..AgentEdit::default()
            },
        )
        .await
        .unwrap_err();
    let removed = host.core().remove_agent("claude-code").await.unwrap_err();

    for error in [edited, removed] {
        assert_eq!(error.kind, ErrorKind::Invalid);
        assert!(error.message.contains("built in"), "{error}");
        assert!(error.message.contains("add a custom agent"), "{error}");
    }
}

#[tokio::test]
async fn an_unknown_agent_is_not_found() {
    let host = TestHost::start().await;

    let edited = host
        .core()
        .edit_agent("nope", AgentEdit::default())
        .await
        .unwrap_err();
    let removed = host.core().remove_agent("nope").await.unwrap_err();

    assert_eq!(edited.kind, ErrorKind::NotFound);
    assert_eq!(removed.kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn a_command_must_be_a_bare_name_or_an_absolute_path() {
    let host = TestHost::start().await;

    for command in ["", "bin/aider", "./aider"] {
        let error = host
            .core()
            .add_agent(new_agent("Aider", command))
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Invalid, "{command:?}");
    }
    // Never split on spaces: a path with a space is one program.
    host.core()
        .add_agent(new_agent("Aider", "/Applications/My Agent/aider"))
        .await
        .unwrap();
}
